//! 读取服务器输出，区分请求、通知与响应，并解码为客户端事件。

use std::io::{self, BufReader, Read};

use crate::json::Value;
use crate::{protocol, transport};

use super::*;

/// 指向消息正文的 JSON-RPC 字段，重复字段保留首次出现的值。
#[derive(Default)]
struct Message<'a> {
    /// 协议版本。
    jsonrpc: Option<Value<'a>>,
    /// 请求或响应的标识。
    id: Option<Value<'a>>,
    /// 请求或通知的方法名。
    method: Option<Value<'a>>,
    /// 请求或通知的参数。
    params: Option<Value<'a>>,
    /// 成功响应的结果。
    result: Option<Value<'a>>,
    /// 失败响应的错误。
    error: Option<Value<'a>>,
}

impl<'a> Message<'a> {
    /// 在校验正文的同时取得协议字段，避免为每个字段重新扫描正文。
    fn parse(input: &'a str) -> Option<Self> {
        let mut message = Self::default();
        Value::parse_fields(input, |name, value| {
            let Some(name) = name.string() else { return };
            let slot = match name.as_ref() {
                "jsonrpc" => &mut message.jsonrpc,
                "id" => &mut message.id,
                "method" => &mut message.method,
                "params" => &mut message.params,
                "result" => &mut message.result,
                "error" => &mut message.error,
                _ => return,
            };
            slot.get_or_insert(value);
        })?;
        Some(message)
    }
}

/// 逐帧处理服务器的标准输出。应答经通道交给写入线程，通知和文档请求的结果交给应用。
///
/// # Errors
///
/// 读取失败或消息帧不完整、报头无效时返回错误。帧完整但正文超过上限或不是 UTF-8 JSON 时，
/// 记入日志后跳过该条消息，不结束连接。
pub(super) fn run(stdout: impl Read, send: &Sender<Input>, shared: &Arc<Shared>) -> io::Result<()> {
    let mut stdout = BufReader::new(stdout);
    let mut body = Vec::new();
    loop {
        match transport::read(&mut stdout, &mut body)? {
            transport::Frame::Message => {}
            transport::Frame::Skipped(length) => {
                warn(
                    shared,
                    &format!("Ignored a language server message of {length} bytes"),
                );
                continue;
            }
            transport::Frame::End => return Ok(()),
        }
        // 帧按长度定界，一条无效的正文不影响之后的帧，因此只跳过该条消息。
        let Some(message) = std::str::from_utf8(&body).ok().and_then(Message::parse) else {
            warn(
                shared,
                "Ignored a language server message that is not valid JSON",
            );
            continue;
        };
        if message.jsonrpc.and_then(Value::string).as_deref() != Some("2.0") {
            continue;
        }
        let id = message.id;
        if let Some(method) = message.method.and_then(Value::string) {
            let params = message.params.unwrap_or(Value("null"));
            if let Some(id) = id {
                if id.0.starts_with('"') || id.number::<i32>().is_some() {
                    if method == "workspace/applyEdit" {
                        let id = crate::ServerRequestId(id.0.to_owned());
                        if let Some(edit) = params.field("edit").and_then(protocol::workspace_edit)
                        {
                            shared.push(Event::ApplyEdit { id, edit });
                        } else {
                            let _ = send.send(Input::EditReply(
                                id,
                                Err("Invalid workspace edit".to_owned()),
                            ));
                        }
                    } else {
                        let reply = answer(id, &method, params);
                        match method.as_ref() {
                            "client/registerCapability" | "client/unregisterCapability" => {
                                let _ = send.send(Input::WatchRegistration {
                                    params: params.0.to_owned(),
                                    reply,
                                    added: method == "client/registerCapability",
                                });
                            }
                            "workspace/workspaceFolders" => {
                                let _ = send.send(Input::FoldersReply(id.0.to_owned()));
                            }
                            "workspace/semanticTokens/refresh" => {
                                shared.push(Event::SemanticRefresh);
                                let _ = send.send(Input::Reply(reply));
                            }
                            _ => {
                                let _ = send.send(Input::Reply(reply));
                            }
                        }
                    }
                }
            } else {
                let event = match method.as_ref() {
                    "textDocument/publishDiagnostics" => {
                        protocol::diagnostics(params).map(Event::Diagnostics)
                    }
                    "$/progress" => protocol::progress(params).map(Event::Progress),
                    "window/logMessage" => protocol::log(params, false).map(Event::Log),
                    "window/showMessage" => protocol::log(params, true).map(Event::Log),
                    _ => None,
                };
                if let Some(event) = event {
                    shared.push(event);
                }
            }
        } else if let Some(id) = id.and_then(Value::number::<RequestId>) {
            let result = message.result;
            let error = message.error.and_then(protocol::error);
            match id {
                0 => {
                    let result = match error {
                        Some(error) => Err(error.message),
                        None => result
                            .and_then(protocol::capabilities)
                            .ok_or_else(|| "Invalid language server capabilities".to_owned()),
                    };
                    let _ = send.send(Input::Initialized(result));
                }
                1 => {
                    let result = if let Some(error) = error {
                        Err(error.message)
                    } else if result.is_some_and(Value::is_null) {
                        Ok(())
                    } else {
                        Err("Invalid language server shutdown response".to_owned())
                    };
                    let _ = send.send(Input::ShutdownReply(result));
                }
                _ => {
                    let (kind, resolve, deadline) = {
                        let state = lock(&shared.state);
                        let Some(pending) = state.pending.get(&id).filter(|pending| pending.sent)
                        else {
                            continue;
                        };
                        (pending.kind, state.resolve, pending.deadline)
                    };
                    let result = if deadline <= Instant::now() {
                        Err(RequestError::Timeout)
                    } else if let Some(error) = error {
                        Err(RequestError::Server(error))
                    } else {
                        result
                            .and_then(|value| decode(value, kind, resolve))
                            .ok_or(RequestError::InvalidResponse)
                    };
                    let (pending, empty) = {
                        let mut state = lock(&shared.state);
                        (state.pending.remove(&id), state.pending.is_empty())
                    };
                    if let Some(pending) = pending {
                        if empty {
                            shared.notify.notify_one();
                        }
                        shared.push(pending.response(id, result));
                    }
                }
            }
        }
    }
}

/// 把客户端发现的问题作为警告级别的日志交给应用，不请求显示。
pub(super) fn warn(shared: &Shared, message: &str) {
    /// 协议日志级别 `MessageType.Warning` 的取值，依据 LSP 规范。
    const WARNING: u32 = 2;
    shared.push(Event::Log(LogMessage {
        kind: WARNING,
        message: message.to_owned(),
        show: false,
    }));
}

/// 按原请求类型解码响应。服务器支持获取补全详情时，共享补全列表的原始 JSON。
fn decode(value: Value<'_>, kind: ResponseKind, resolve: bool) -> Option<Response> {
    Some(match kind {
        ResponseKind::Hover if value.is_null() => Response::Hover(None),
        ResponseKind::Hover => Response::Hover(Some(protocol::hover(value)?)),
        ResponseKind::Definition => Response::Definition(protocol::locations(value)?),
        ResponseKind::References => Response::References(protocol::locations(value)?),
        ResponseKind::Completion if value.is_null() => Response::Completion(None),
        ResponseKind::Completion if resolve => {
            let original: Arc<str> = Arc::from(value.0);
            Response::Completion(Some(protocol::completion(
                Value(&original),
                Some(&original),
            )?))
        }
        ResponseKind::Completion => Response::Completion(Some(protocol::completion(value, None)?)),
        ResponseKind::Interactive(kind) => {
            Response::Interactive(protocol::interactive_response(value, kind)?)
        }
        ResponseKind::Resolved => {
            Response::Resolved(Box::new(protocol::completion_item(value, None)?))
        }
    })
}

/// 以原始请求标识构造响应。配置查询的每一项返回 `null`，未知方法返回方法不存在错误。
fn answer(id: Value<'_>, method: &str, params: Value<'_>) -> String {
    let mut reply = format!(r#"{{"jsonrpc":"2.0","id":{},"#, id.0);
    match method {
        "workspace/configuration" => {
            if let Some(items) = params.field("items").and_then(Value::array) {
                reply.push_str(r#""result":["#);
                for (index, _) in items.enumerate() {
                    if index > 0 {
                        reply.push(',');
                    }
                    reply.push_str("null");
                }
                reply.push_str("]}");
            } else {
                reply.push_str(r#""error":{"code":-32602,"message":"Invalid params"}}"#);
            }
        }
        "window/workDoneProgress/create"
        | "workspace/semanticTokens/refresh"
        | "client/registerCapability"
        | "client/unregisterCapability" => {
            reply.push_str(r#""result":null}"#);
        }
        _ => reply.push_str(r#""error":{"code":-32601,"message":"Method not found"}}"#),
    }
    reply
}
