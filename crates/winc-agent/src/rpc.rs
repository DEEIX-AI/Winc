//! 到 agent 的连接：按行定界的 JSON-RPC，进程、管道与线程由 [`winc_lsp`] 的对端管理。
//!
//! [`Link`] 是引擎看到的连接；[`PeerLink`] 由子进程实现。

use std::io;
use std::process::Command;

use winc_config::Json;
use winc_lsp::{Body, Ended, Framing, Incoming, Launch, Peer};

use crate::json::string;

/// 单条消息的字节数上限（32 MiB）。工具调用的输出和差异可能很大。
const MAX_MESSAGE: u64 = 32 << 20;

/// JSON-RPC 的错误对象。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    /// 错误码。
    pub code: i64,
    /// 说明。
    pub message: String,
}

/// agent 发来的一条消息。
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// 对客户端请求的应答。
    Response {
        /// 所应答的请求编号，原样带回。
        id: Json,
        /// 结果；出错时为 `null`。
        result: Json,
        /// 错误，成功时为 `None`。
        error: Option<RpcError>,
    },
    /// agent 发来的请求，需要应答。
    Request {
        /// 请求编号，应答时原样带回。
        id: Json,
        /// 方法名。
        method: String,
        /// 参数。
        params: Json,
    },
    /// agent 发来的通知。
    Notice {
        /// 方法名。
        method: String,
        /// 参数。
        params: Json,
    },
}

/// 解析一条消息的正文；既不是请求、通知，也不是应答时为 `None`。
pub fn parse(body: &str) -> Option<Message> {
    let value = Json::parse(body)?;
    let method = value.get("method").and_then(Json::as_str);
    let id = value.get("id").filter(|id| **id != Json::Null);
    let params = || value.get("params").cloned().unwrap_or(Json::Null);
    match (method, id) {
        (Some(method), Some(id)) => Some(Message::Request {
            id: id.clone(),
            method: method.to_owned(),
            params: params(),
        }),
        (Some(method), None) => Some(Message::Notice {
            method: method.to_owned(),
            params: params(),
        }),
        (None, Some(id)) => Some(Message::Response {
            id: id.clone(),
            result: value.get("result").cloned().unwrap_or(Json::Null),
            error: value.get("error").and_then(|error| {
                Some(RpcError {
                    code: error.get("code")?.as_number()? as i64,
                    message: error.get("message").and_then(Json::as_str)?.to_owned(),
                })
            }),
        }),
        (None, None) => None,
    }
}

/// 连接上取到的一项。
#[derive(Debug, Clone, PartialEq)]
pub enum Arrival {
    /// 一条消息。
    Message(Message),
    /// 一条消息因为过长被丢弃，值为它的字节数。
    Skipped(u64),
    /// 进程已退出或输出已结束。
    Exited(Ended),
}

/// 到 agent 的一条连接。引擎通过它发出请求、取回消息，实现负责进程与管道。
pub trait Link: Send {
    /// 发出请求并返回它的编号；连接已断开时为 `None`。
    fn request(&mut self, method: &str, params: &Json) -> Option<u64>;
    /// 发出通知，返回是否发出。
    fn notify(&mut self, method: &str, params: &Json) -> bool;
    /// 应答 agent 的请求 `id`，结果为 `result`，返回是否发出。
    fn respond(&mut self, id: &Json, result: &Json) -> bool;
    /// 以错误 `code` 拒绝 agent 的请求 `id`，返回是否发出。
    fn reject(&mut self, id: &Json, code: i64, message: &str) -> bool;
    /// 取走已到达的各项，追加到 `out` 的末尾。
    fn drain(&mut self, out: &mut Vec<Arrival>);
    /// 进程是否已退出或输出已结束。
    fn ended(&self) -> bool;
    /// 终止进程及其派生的进程。
    fn terminate(&self);
    /// 最近的标准错误末尾，用于说明启动失败的原因。
    fn stderr_tail(&self) -> String;
}

/// 收件箱中的一条消息；无效的正文保留字节数，不计为消息。
struct Frame {
    message: Option<Message>,
    bytes: usize,
}

impl Body for Frame {
    fn bytes(&self) -> usize {
        self.bytes
    }
}

/// 由子进程实现的连接。
pub struct PeerLink {
    peer: Peer<Frame>,
    next: u64,
    ended: bool,
}

impl PeerLink {
    /// 启动 `command`。`wake` 在有消息到达或进程退出时从后台线程调用。
    ///
    /// # Errors
    ///
    /// 进程无法启动时返回错误。
    pub fn spawn(command: Command, wake: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        let peer = Peer::start_framed_with(
            Launch::Command(command),
            Framing::Lines,
            MAX_MESSAGE,
            |body| Frame {
                message: parse(&body),
                bytes: body.len(),
            },
            wake,
        )?;
        Ok(Self {
            peer,
            next: 0,
            ended: false,
        })
    }

    /// 写出一条消息，返回是否排入。
    fn send(&mut self, value: &Json) -> bool {
        let sent = self.peer.send(value.compact());
        self.ended |= !sent;
        sent
    }
}

impl Link for PeerLink {
    fn request(&mut self, method: &str, params: &Json) -> Option<u64> {
        self.next = self.next.wrapping_add(1).max(1);
        let id = self.next;
        self.send(&Json::object([
            ("jsonrpc", string("2.0")),
            ("id", Json::Number(id as f64)),
            ("method", string(method)),
            ("params", params.clone()),
        ]))
        .then_some(id)
    }

    fn notify(&mut self, method: &str, params: &Json) -> bool {
        self.send(&Json::object([
            ("jsonrpc", string("2.0")),
            ("method", string(method)),
            ("params", params.clone()),
        ]))
    }

    fn respond(&mut self, id: &Json, result: &Json) -> bool {
        self.send(&Json::object([
            ("jsonrpc", string("2.0")),
            ("id", id.clone()),
            ("result", result.clone()),
        ]))
    }

    fn reject(&mut self, id: &Json, code: i64, message: &str) -> bool {
        self.send(&Json::object([
            ("jsonrpc", string("2.0")),
            ("id", id.clone()),
            (
                "error",
                Json::object([
                    ("code", Json::Number(code as f64)),
                    ("message", string(message)),
                ]),
            ),
        ]))
    }

    fn drain(&mut self, out: &mut Vec<Arrival>) {
        loop {
            let (item, more) = self.peer.try_recv();
            match item {
                Some(Incoming::Message(frame)) => {
                    out.extend(frame.message.map(Arrival::Message));
                }
                Some(Incoming::Skipped(length)) => out.push(Arrival::Skipped(length)),
                Some(Incoming::Stderr(_)) => {}
                Some(Incoming::Exited(ended)) => {
                    self.ended = true;
                    out.push(Arrival::Exited(ended));
                }
                None => {}
            }
            if !more || self.ended {
                return;
            }
        }
    }

    fn ended(&self) -> bool {
        self.ended || self.peer.ended()
    }

    fn terminate(&self) {
        self.peer.terminate();
    }

    fn stderr_tail(&self) -> String {
        self.peer.stderr_tail()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 请求、通知与应答各按 JSON-RPC 的写法分类，`id` 原样保留。
    #[test]
    fn messages_are_classified_by_their_fields() {
        let request = parse(r#"{"jsonrpc":"2.0","id":"req-7","method":"session/request_permission","params":{"a":1}}"#).unwrap();
        let Message::Request { id, method, params } = request else {
            panic!("应当是请求：{request:?}");
        };
        assert_eq!(id, Json::String("req-7".to_owned()));
        assert_eq!(method, "session/request_permission");
        assert_eq!(params.get("a").unwrap(), &Json::Number(1.0));

        let notice = parse(r#"{"jsonrpc":"2.0","method":"session/update"}"#).unwrap();
        assert!(matches!(
            notice,
            Message::Notice { ref method, .. } if method == "session/update"
        ));

        let response =
            parse(r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32000,"message":"sign in"}}"#)
                .unwrap();
        let Message::Response { id, error, result } = response else {
            panic!("应当是应答：{response:?}");
        };
        assert_eq!(id, Json::Number(3.0));
        assert_eq!(result, Json::Null);
        assert_eq!(
            error,
            Some(RpcError {
                code: -32000,
                message: "sign in".to_owned(),
            })
        );
        assert!(parse("not json").is_none());
        assert!(parse(r#"{"jsonrpc":"2.0"}"#).is_none());
    }
}
