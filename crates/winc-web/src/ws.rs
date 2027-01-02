//! WebSocket 端点：`/ws`（搜索、监视、主机状态）、`/ws/terminal/{id}`、`/ws/lsp/{host}/{language}`。

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use crate::error::ApiError;
use crate::lsp::MAX_LSP_MESSAGE;
use crate::protocol::{IdMessage, SearchStartMessage, WatchStartMessage, WsServerMessage};
use crate::search::{SearchHandle, spawn_search};
use crate::state::AppState;
use crate::watch::{WatchEvent, Watcher};

/// `/ws` 单条消息大小上限。
const MAX_WS_MESSAGE: usize = 8 * 1024 * 1024;
/// `/ws` 心跳间隔。
const HEARTBEAT: Duration = Duration::from_secs(30);
/// `/ws` 空闲超时（客户端不回应 Pong）。
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
/// `/ws` 会话发往浏览器的有界队列长度。
const OUT_QUEUE: usize = 128;

/// 一个活跃的监视订阅。
struct WatchSubscription {
    watcher: Arc<Watcher>,
    task: tokio::task::JoinHandle<()>,
}

async fn send_json(socket: &mut WebSocket, message: &WsServerMessage) -> bool {
    let Ok(text) = serde_json::to_string(message) else {
        return false;
    };
    socket.send(Message::Text(text.into())).await.is_ok()
}

async fn send_queued(out: &mpsc::Sender<Message>, message: &WsServerMessage) -> bool {
    let Ok(text) = serde_json::to_string(message) else {
        return false;
    };
    out.send(Message::Text(text.into())).await.is_ok()
}

/// `GET /ws`：升级为搜索/监视/状态 WebSocket。
///
/// # Errors
///
/// 认证或 Origin 校验失败时返回 401/403。
pub async fn ws_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    crate::http::check_ws_auth(&state, &headers)?;
    let upgrade = ws
        .max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
        .on_upgrade(move |socket| session(state, socket));
    Ok(upgrade.into_response())
}

async fn session(state: Arc<AppState>, mut socket: WebSocket) {
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(OUT_QUEUE);
    let mut host_rx = state.hosts.subscribe_events();
    let mut searches: HashMap<String, Arc<SearchHandle>> = HashMap::new();
    let mut watches: HashMap<String, WatchSubscription> = HashMap::new();
    let mut ping = tokio::time::interval(HEARTBEAT);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping.tick().await;
    let mut last_activity = Instant::now();

    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let Some(incoming) = incoming else { break; };
                let Ok(message) = incoming else { break; };
                match message {
                    Message::Text(text) => {
                        last_activity = Instant::now();
                        if text.len() > MAX_WS_MESSAGE {
                            let _ = send_json(&mut socket, &WsServerMessage::Error { message: "消息过大".to_owned() }).await;
                            break;
                        }
                        handle_text(&state, &mut socket, &out_tx, &mut searches, &mut watches, &text).await;
                    }
                    Message::Binary(_) => {
                        last_activity = Instant::now();
                        let _ = send_json(&mut socket, &WsServerMessage::Error { message: "/ws 只接受 JSON 文本消息".to_owned() }).await;
                    }
                    Message::Ping(_) | Message::Pong(_) => {
                        last_activity = Instant::now();
                    }
                    Message::Close(_) => break,
                }
            }
            out = out_rx.recv() => {
                let Some(message) = out else { break; };
                if socket.send(message).await.is_err() {
                    break;
                }
            }
            event = host_rx.recv() => {
                match event {
                    Ok(event) => {
                        let message = WsServerMessage::HostState {
                            host: event.host,
                            state: event.state,
                            stalled: event.stalled,
                        };
                        if !send_json(&mut socket, &message).await {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(_)) | Err(RecvError::Closed) => {}
                }
            }
            _ = ping.tick() => {
                if last_activity.elapsed() > IDLE_TIMEOUT {
                    break;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }

    // 会话结束：取消搜索、停止监视、关闭队列。
    for (_, handle) in searches.drain() {
        handle.cancel();
    }
    for (_, subscription) in watches.drain() {
        subscription.task.abort();
        state.watches.unsubscribe(&subscription.watcher);
    }
    drop(out_tx);
}

async fn handle_text(
    state: &Arc<AppState>,
    socket: &mut WebSocket,
    out_tx: &mpsc::Sender<Message>,
    searches: &mut HashMap<String, Arc<SearchHandle>>,
    watches: &mut HashMap<String, WatchSubscription>,
    text: &str,
) {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            let _ = send_json(
                socket,
                &WsServerMessage::Error {
                    message: format!("JSON 解析失败：{error}"),
                },
            )
            .await;
            return;
        }
    };
    match value.get("type").and_then(|v| v.as_str()).unwrap_or("") {
        "search.start" => {
            let message: SearchStartMessage = match serde_json::from_value(value) {
                Ok(message) => message,
                Err(error) => {
                    send_protocol_error(socket, format!("search.start 参数无效：{error}")).await;
                    return;
                }
            };
            // 同一连接同时只允许一个活动搜索：取消旧的。
            for (_, handle) in searches.drain() {
                handle.cancel();
            }
            if message.id.is_empty() || message.id.len() > 128 {
                send_protocol_error(socket, "搜索 id 无效".to_owned()).await;
                return;
            }
            if let Err(error) = state.hosts.connection_info(&message.host) {
                let _ = send_json(
                    socket,
                    &WsServerMessage::SearchError {
                        id: message.id,
                        code: error.code,
                        message: error.message,
                        retryable: error.retryable,
                    },
                )
                .await;
                return;
            }
            let Some(permit) = state.searches.try_acquire(&message.host) else {
                let _ = send_json(
                    socket,
                    &WsServerMessage::SearchError {
                        id: message.id,
                        code: "rateLimited",
                        message: "该主机的并发搜索数已达上限".to_owned(),
                        retryable: true,
                    },
                )
                .await;
                return;
            };
            let handle = Arc::new(SearchHandle {
                stop: Arc::new(AtomicBool::new(false)),
                stopper: Arc::new(Mutex::new(None)),
            });
            searches.insert(message.id.clone(), Arc::clone(&handle));
            spawn_search(Arc::clone(state), message, out_tx.clone(), handle, permit);
        }
        "search.cancel" => match serde_json::from_value::<IdMessage>(value) {
            Ok(message) => {
                if let Some(handle) = searches.remove(&message.id) {
                    handle.cancel();
                }
            }
            Err(error) => {
                send_protocol_error(socket, format!("search.cancel 参数无效：{error}")).await;
            }
        },
        "watch.start" => {
            let message: WatchStartMessage = match serde_json::from_value(value) {
                Ok(message) => message,
                Err(error) => {
                    send_protocol_error(socket, format!("watch.start 参数无效：{error}")).await;
                    return;
                }
            };
            if message.id.is_empty() || message.id.len() > 128 {
                send_protocol_error(socket, "监视 id 无效".to_owned()).await;
                return;
            }
            if !message.root.is_empty() {
                let _ = send_json(
                    socket,
                    &WsServerMessage::WatchError {
                        id: message.id,
                        code: "invalidRequest",
                        message: "v1 只支持监视工作区根目录（root 必须为空字符串）".to_owned(),
                        retryable: false,
                    },
                )
                .await;
                return;
            }
            let info = match state.hosts.connection_info(&message.host) {
                Ok(info) => info,
                Err(error) => {
                    let _ = send_json(
                        socket,
                        &WsServerMessage::WatchError {
                            id: message.id,
                            code: error.code,
                            message: error.message,
                            retryable: error.retryable,
                        },
                    )
                    .await;
                    return;
                }
            };
            if state
                .hosts
                .host_config(&message.host)
                .map(|cfg| cfg.watch == Some(false))
                .unwrap_or(false)
            {
                let _ = send_json(
                    socket,
                    &WsServerMessage::WatchError {
                        id: message.id,
                        code: "forbidden",
                        message: "该主机的目录监视已在配置中关闭".to_owned(),
                        retryable: false,
                    },
                )
                .await;
                return;
            }
            if let Some(old) = watches.remove(&message.id) {
                old.task.abort();
                state.watches.unsubscribe(&old.watcher);
            }
            let (watcher, mut rx) = match state.watches.subscribe(
                &message.host,
                &info.root_real,
                &info.root_real_virtual,
                message.recursive,
                info.is_local(),
            ) {
                Ok(value) => value,
                Err(error) => {
                    let _ = send_json(
                        socket,
                        &WsServerMessage::WatchError {
                            id: message.id,
                            code: error.code,
                            message: error.message,
                            retryable: error.retryable,
                        },
                    )
                    .await;
                    return;
                }
            };
            let out = out_tx.clone();
            let subscription_id = message.id.clone();
            let task = tokio::spawn(async move {
                loop {
                    let message = match rx.recv().await {
                        Ok(WatchEvent::Change { paths, arrived }) => WsServerMessage::WatchChange {
                            id: subscription_id.clone(),
                            paths,
                            arrived,
                        },
                        Ok(WatchEvent::Rescan) => WsServerMessage::WatchRescan {
                            id: subscription_id.clone(),
                        },
                        Ok(WatchEvent::Warning { code, message }) => {
                            WsServerMessage::WatchWarning {
                                id: subscription_id.clone(),
                                code,
                                message,
                            }
                        }
                        Ok(WatchEvent::Error {
                            code,
                            message,
                            retryable,
                        }) => {
                            let _ = send_queued(
                                &out,
                                &WsServerMessage::WatchError {
                                    id: subscription_id.clone(),
                                    code,
                                    message,
                                    retryable,
                                },
                            )
                            .await;
                            break;
                        }
                        Err(RecvError::Lagged(_)) => WsServerMessage::WatchRescan {
                            id: subscription_id.clone(),
                        },
                        Err(RecvError::Closed) => break,
                    };
                    if !send_queued(&out, &message).await {
                        break;
                    }
                }
            });
            watches.insert(message.id, WatchSubscription { watcher, task });
        }
        "watch.stop" => match serde_json::from_value::<IdMessage>(value) {
            Ok(message) => {
                if let Some(subscription) = watches.remove(&message.id) {
                    subscription.task.abort();
                    state.watches.unsubscribe(&subscription.watcher);
                }
            }
            Err(error) => {
                send_protocol_error(socket, format!("watch.stop 参数无效：{error}")).await;
            }
        },
        other => {
            send_protocol_error(socket, format!("未知消息类型：{other}")).await;
        }
    }
}

async fn send_protocol_error(socket: &mut WebSocket, message: String) {
    let _ = send_json(socket, &WsServerMessage::Error { message }).await;
}

/// `GET /ws/terminal/{id}`：升级并桥接终端（会话 id 由 `POST /api/terminal` 签发）。
///
/// # Errors
///
/// 认证失败、会话 id 不存在/过期或主机未连接时返回错误。
pub async fn terminal_ws(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    crate::http::check_ws_auth(&state, &headers)?;
    if !state.terminals.peek(&id) {
        return Err(ApiError::not_found("终端会话不存在或已过期"));
    }
    let upgrade = ws
        .max_message_size(1024 * 1024)
        .max_frame_size(1024 * 1024)
        .on_upgrade(move |socket| crate::terminal::handle_terminal(socket, state, id));
    Ok(upgrade.into_response())
}

/// `GET /ws/lsp/{host}/{language}`：升级并做原始 LSP 代理。
///
/// # Errors
///
/// 认证失败、主机不存在/未连接、语言不在白名单或并发达到上限时返回错误。
pub async fn lsp_ws(
    State(state): State<Arc<AppState>>,
    Path((host, language)): Path<(String, String)>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    crate::http::check_ws_auth(&state, &headers)?;
    let _ = state.hosts.host_config(&host)?;
    if state.hosts.lsp_command(&host, &language)?.is_none() {
        return Err(ApiError::forbidden(format!(
            "语言 {language} 未在主机 {host} 的 LSP 白名单中配置"
        )));
    }
    state.hosts.connection_info(&host)?;
    let Some(permit) = state.lsp.try_acquire(&host) else {
        return Err(ApiError::rate_limited(5));
    };
    let upgrade = ws
        .max_message_size(MAX_LSP_MESSAGE)
        .max_frame_size(MAX_LSP_MESSAGE)
        .on_upgrade(move |socket| crate::lsp::handle_lsp(socket, state, host, language, permit));
    Ok(upgrade.into_response())
}
