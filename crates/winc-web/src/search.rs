//! 远端搜索（阶段 2）：构造 `winc_search::host::Request`，经 `winc-server search` 流式返回结果。

use std::io::BufReader;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::ws::Message;
use tokio::sync::mpsc::Sender;
use winc_backend::Location;
use winc_backend::remote::{Exec, Stopper};
use winc_search::host::{self, Exclusion, Mode, Record, Request};
use winc_search::{LineMatch as SearchLineMatch, Query};

use crate::error::ApiError;
use crate::limit::Permit;
use crate::protocol::{SearchMatchDto, SearchQuery, SearchStartMessage, WsServerMessage};
use crate::state::AppState;

/// 一次活动搜索的取消句柄（保存在 `/ws` 会话中）。
pub struct SearchHandle {
    /// 停止标志。
    pub stop: Arc<AtomicBool>,
    /// 远端命令的 stopper（在搜索线程启动后填入）。
    pub stopper: Arc<Mutex<Option<Stopper>>>,
}

impl SearchHandle {
    /// 请求取消：置停止标志并通知远端结束 `winc-server search`。
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(stopper) = self
            .stopper
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            stopper.stop();
        }
    }
}

/// 在独立线程上执行一次搜索，把结果通过 `out` 发回 `/ws` 会话。
///
/// `permit` 在线程结束时释放。
pub fn spawn_search(
    state: Arc<AppState>,
    message: SearchStartMessage,
    out: Sender<Message>,
    handle: Arc<SearchHandle>,
    permit: Permit,
) {
    std::thread::spawn(move || {
        let _permit = permit;
        if let Err(error) = run_search(&state, &message, &out, &handle) {
            let _ = send_message(
                &out,
                &WsServerMessage::SearchError {
                    id: message.id.clone(),
                    code: error.code,
                    message: error.message,
                    retryable: error.retryable,
                },
            );
        }
    });
}

fn send_message(out: &Sender<Message>, message: &WsServerMessage) -> bool {
    let Ok(text) = serde_json::to_string(message) else {
        return false;
    };
    out.blocking_send(Message::Text(text.into())).is_ok()
}

fn validate_query(query: &SearchQuery) -> Result<Query, ApiError> {
    if query.text.is_empty() {
        return Err(ApiError::invalid("搜索文本不能为空"));
    }
    if query.text.len() > 4096 {
        return Err(ApiError::invalid("搜索文本过长"));
    }
    if query.include.len() > 4096 || query.exclude.len() > 4096 || query.required.len() > 4096 {
        return Err(ApiError::invalid("搜索过滤条件过长"));
    }
    Ok(Query {
        text: query.text.clone(),
        case_sensitive: query.case_sensitive,
        whole_word: query.whole_word,
        regex: query.regex,
        include: query.include.clone(),
        include_ignored: query.include_ignored,
        exclude: query.exclude.clone(),
        required: query.required.clone(),
    })
}

/// 把远端 wire 路径转换为相对根目录的 UTF-8 路径；根外或无法解码时返回 `None`。
fn relative_path(
    info: &crate::remote::ConnectionInfo,
    path: &[u8],
    root_location: &Location,
) -> Option<String> {
    let target = info.target.as_ref()?;
    let at = winc_backend::locate(&winc_backend::virtual_path(target, path))?;
    let relative = at.relative_to(root_location)?;
    let relative = std::str::from_utf8(relative).ok()?;
    if relative.is_empty() {
        return None;
    }
    Some(relative.to_owned())
}

fn run_search(
    state: &AppState,
    message: &SearchStartMessage,
    out: &Sender<Message>,
    handle: &SearchHandle,
) -> Result<(), ApiError> {
    let query = validate_query(&message.query)?;
    let info = state.hosts.connection_info(&message.host)?;
    let hard_limit = state.config.limits.max_search_matches;
    let limit = message.limit.unwrap_or(hard_limit).clamp(1, hard_limit);
    if info.is_local() {
        return run_search_local(&info, message, query, limit, out, handle);
    }
    let target = info
        .target
        .as_ref()
        .ok_or_else(|| ApiError::not_connected("远端连接已断开"))?;
    let session = winc_backend::remote::Session::capture(target)
        .ok_or_else(|| ApiError::not_connected("远端连接已断开"))?;
    let root_location = winc_backend::locate(&info.root_real_virtual)
        .ok_or_else(|| ApiError::internal("根路径无效"))?;
    let request = Request {
        query,
        region: winc_search::text::region().map(str::to_owned),
        limit,
        mode: Mode::Tree {
            ignored: message.query.include_ignored,
        },
        root: info.root_real.clone(),
        paths: vec![info.root_real.clone()],
        skip: Vec::new(),
        exclude: Exclusion::of(&info.root_real_virtual),
    };
    let exec = Exec::this_server()
        .arg(host::SEARCH)
        .stdin(request.encode());
    let running = session
        .spawn_at_root(exec, &|| handle.stop.load(Ordering::Relaxed))
        .map_err(|error| ApiError::from_io(&error))?;
    *handle.stopper.lock().unwrap_or_else(|e| e.into_inner()) = Some(running.stopper());

    let end_cancelled = |out: &Sender<Message>| {
        let _ = send_message(
            out,
            &WsServerMessage::SearchEnd {
                id: message.id.clone(),
                truncated: false,
                gave_up: false,
                cancelled: true,
            },
        );
    };
    let mut reader = BufReader::new(running.cancellable(&handle.stop));
    loop {
        if handle.stop.load(Ordering::Relaxed) {
            end_cancelled(out);
            return Ok(());
        }
        let record = match host::read_record(&mut reader) {
            Ok(record) => record,
            Err(error) => {
                if handle.stop.load(Ordering::Relaxed) {
                    end_cancelled(out);
                    return Ok(());
                }
                return Err(ApiError::from_io(&error));
            }
        };
        match record {
            None => {
                if handle.stop.load(Ordering::Relaxed) {
                    end_cancelled(out);
                    return Ok(());
                }
                return Err(ApiError::from_io(&std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "搜索进程未发送结束记录",
                )));
            }
            Some(Record::End { truncated, gave_up }) => {
                let cancelled = handle.stop.load(Ordering::Relaxed);
                let _ = send_message(
                    out,
                    &WsServerMessage::SearchEnd {
                        id: message.id.clone(),
                        truncated,
                        gave_up,
                        cancelled,
                    },
                );
                return Ok(());
            }
            Some(Record::File {
                path,
                matches,
                lossy,
            }) => {
                let Some(file) = relative_path(&info, &path, &root_location) else {
                    continue;
                };
                let matches = matches
                    .into_iter()
                    .map(
                        |SearchLineMatch {
                             line,
                             cols,
                             preview,
                             highlight,
                         }| SearchMatchDto {
                            line,
                            cols: [cols.start, cols.end],
                            preview,
                            highlight: [highlight.start, highlight.end],
                        },
                    )
                    .collect();
                if !send_message(
                    out,
                    &WsServerMessage::SearchResult {
                        id: message.id.clone(),
                        file,
                        matches,
                        lossy,
                    },
                ) {
                    handle.cancel();
                    return Ok(());
                }
            }
            Some(Record::Skipped(_)) => {}
        }
    }
}

/// 本机主机搜索：直接使用 `winc-search` 的本地并行引擎。
fn run_search_local(
    info: &crate::remote::ConnectionInfo,
    message: &SearchStartMessage,
    query: Query,
    limit: usize,
    out: &Sender<Message>,
    handle: &SearchHandle,
) -> Result<(), ApiError> {
    let matcher = winc_search::Matcher::requiring(&query.text, query.options(), &query.required)
        .map_err(ApiError::invalid)?;
    let root_path = crate::paths::wire_to_local(&info.root_real);
    let filter = winc_search::Filter::new(&root_path, &query.include, &query.exclude)
        .map_err(|error| ApiError::invalid(error.to_string()))?;
    let scope = winc_search::Scope::Tree {
        dirs: vec![root_path.clone()],
        filter,
        ignored: query.include_ignored,
    };
    let budget = winc_search::Budget::new(limit);
    winc_search::search_parallel(
        scope.paths(budget.stop_flag()),
        &matcher,
        &budget,
        |searcher, file: &Path| {
            if handle.stop.load(Ordering::Relaxed) {
                budget.stop();
                return ControlFlow::Break(());
            }
            let Some((mut matches, lossy)) = searcher.file(file) else {
                return ControlFlow::Continue(());
            };
            let flow = budget.take(&mut matches);
            if !matches.is_empty() {
                let relative = file
                    .strip_prefix(&root_path)
                    .ok()
                    .and_then(|path| path.to_str())
                    .filter(|path| !path.is_empty())
                    .map(str::to_owned);
                if let Some(file) = relative {
                    let matches = matches
                        .into_iter()
                        .map(
                            |SearchLineMatch {
                                 line,
                                 cols,
                                 preview,
                                 highlight,
                             }| SearchMatchDto {
                                line,
                                cols: [cols.start, cols.end],
                                preview,
                                highlight: [highlight.start, highlight.end],
                            },
                        )
                        .collect();
                    if !send_message(
                        out,
                        &WsServerMessage::SearchResult {
                            id: message.id.clone(),
                            file,
                            matches,
                            lossy,
                        },
                    ) {
                        handle.stop.store(true, Ordering::SeqCst);
                        budget.stop();
                        return ControlFlow::Break(());
                    }
                }
            }
            if handle.stop.load(Ordering::Relaxed) {
                budget.stop();
                ControlFlow::Break(())
            } else {
                flow
            }
        },
    );
    let cancelled = handle.stop.load(Ordering::Relaxed);
    let _ = send_message(
        out,
        &WsServerMessage::SearchEnd {
            id: message.id.clone(),
            truncated: budget.truncated() || budget.skipped(),
            gave_up: matcher.gave_up(),
            cancelled,
        },
    );
    Ok(())
}
