//! 最小的 WebSocket 服务端（RFC 6455）：握手、读取客户端发来的掩码帧、写出文本帧。
//!
//! Claude Code CLI 只用文本帧发送 MCP 消息；这里不支持扩展、压缩和子协议。

use std::io::{self, Read, Write};
use std::net::TcpStream;

use base64::Engine as _;
use sha1::{Digest as _, Sha1};

/// 计算 `Sec-WebSocket-Accept` 时拼接的固定字符串（RFC 6455 §1.3）。
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// 一条消息最多的字节数（1 MiB）：MCP 请求很小，超出视为异常。
const MAX_MESSAGE: usize = 1 << 20;
/// 握手请求最多的字节数。
const MAX_HANDSHAKE: usize = 16 << 10;

/// 校验握手并切换到 WebSocket 协议；`token` 是 lock 文件中的鉴权值。
///
/// # Errors
///
/// 请求不完整、不是合法的 HTTP 升级请求、鉴权不符或写响应失败时返回错误。
pub fn handshake(stream: &mut TcpStream, token: &str) -> io::Result<()> {
    let request = read_request(stream)?;
    let mut key = None;
    let mut protocol = None;
    let mut authorized = false;
    for line in request.split("\r\n").skip(1) {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "sec-websocket-key" => key = Some(value.to_owned()),
            // MCP 客户端要求服务端在 101 中回它请求的子协议，否则会直接断开。
            "sec-websocket-protocol" => {
                protocol = value
                    .split(',')
                    .map(str::trim)
                    .find(|part| !part.is_empty())
                    .map(str::to_owned);
            }
            "x-claude-code-ide-authorization" => authorized = value == token,
            _ => {}
        }
    }
    if !authorized {
        let _ = stream.write_all(
            b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return Err(invalid("unauthorized"));
    }
    let key = key.ok_or_else(|| invalid("missing Sec-WebSocket-Key"))?;
    let accept = accept_key(&key);
    let protocol = protocol.map_or_else(String::new, |protocol| {
        format!("Sec-WebSocket-Protocol: {protocol}\r\n")
    });
    write!(
        stream,
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\
         {protocol}\r\n"
    )?;
    stream.flush()
}

/// 返回一条完整的文本消息；连接关闭时返回 `None`。
///
/// # Errors
///
/// 帧格式错误、消息超过上限或内容不是 UTF-8 时返回错误。
pub fn read_text(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut message = Vec::new();
    loop {
        match read_frame(stream)? {
            None => return Ok(None),
            Some(Frame::Close) => {
                let _ = write_frame(stream, 0x8, &[]);
                return Ok(None);
            }
            Some(Frame::Ping(payload)) => write_frame(stream, 0xa, &payload)?,
            Some(Frame::Pong) => {}
            Some(Frame::Data {
                fin,
                opcode,
                payload,
            }) => {
                if !matches!(opcode, 0..=2) {
                    return Err(invalid("unsupported opcode"));
                }
                if message.len() + payload.len() > MAX_MESSAGE {
                    return Err(invalid("message too large"));
                }
                message.extend_from_slice(&payload);
                if fin {
                    return String::from_utf8(message)
                        .map(Some)
                        .map_err(|_| invalid("message is not UTF-8"));
                }
            }
        }
    }
}

/// 写出一条文本消息。
///
/// # Errors
///
/// 写入失败时返回错误。
pub fn write_text(stream: &mut TcpStream, text: &str) -> io::Result<()> {
    write_frame(stream, 0x1, text.as_bytes())
}

/// 由握手请求中的 `Sec-WebSocket-Key` 算出响应的 `Sec-WebSocket-Accept`。
fn accept_key(key: &str) -> String {
    let digest = Sha1::digest(format!("{key}{GUID}").as_bytes());
    base64::engine::general_purpose::STANDARD.encode(digest)
}

/// 读到 HTTP 请求头结束（`\r\n\r\n`）为止。
fn read_request(stream: &mut TcpStream) -> io::Result<String> {
    let mut request = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Err(invalid("handshake ended early"));
        }
        request.extend_from_slice(&chunk[..read]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if request.len() > MAX_HANDSHAKE {
            return Err(invalid("handshake too large"));
        }
    }
    String::from_utf8(request).map_err(|_| invalid("handshake is not UTF-8"))
}

/// 一帧的内容。
enum Frame {
    /// 关闭。
    Close,
    /// ping，需要回同样内容的 pong。
    Ping(Vec<u8>),
    /// pong。
    Pong,
    /// 文本、二进制或续帧。
    Data {
        /// 是否是消息的最后一帧。
        fin: bool,
        /// 操作码：0 续帧，1 文本，2 二进制。
        opcode: u8,
        /// 去掉掩码后的内容。
        payload: Vec<u8>,
    },
}

/// 读取一帧；对端正常关闭时返回 `None`。
fn read_frame(stream: &mut TcpStream) -> io::Result<Option<Frame>> {
    let mut head = [0u8; 2];
    match stream.read_exact(&mut head) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let fin = head[0] & 0x80 != 0;
    let opcode = head[0] & 0x0f;
    let masked = head[1] & 0x80 != 0;
    let length = match head[1] & 0x7f {
        126 => {
            let mut bytes = [0u8; 2];
            stream.read_exact(&mut bytes)?;
            usize::from(u16::from_be_bytes(bytes))
        }
        127 => {
            let mut bytes = [0u8; 8];
            stream.read_exact(&mut bytes)?;
            usize::try_from(u64::from_be_bytes(bytes)).map_err(|_| invalid("frame too large"))?
        }
        length => usize::from(length),
    };
    if length > MAX_MESSAGE {
        return Err(invalid("frame too large"));
    }
    if !masked {
        return Err(invalid("client frame is not masked"));
    }
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask)?;
    let mut payload = vec![0u8; length];
    stream.read_exact(&mut payload)?;
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index & 3];
    }
    Ok(Some(match opcode {
        0x8 => Frame::Close,
        0x9 => Frame::Ping(payload),
        0xa => Frame::Pong,
        opcode => Frame::Data {
            fin,
            opcode,
            payload,
        },
    }))
}

/// 写出一帧；服务端发出的帧不加掩码。
fn write_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(payload.len() + 10);
    frame.push(0x80 | opcode);
    match payload.len() {
        length @ 0..=125 => frame.push(length as u8),
        length @ 126..=65535 => {
            frame.push(126);
            frame.extend_from_slice(&(length as u16).to_be_bytes());
        }
        length => {
            frame.push(127);
            frame.extend_from_slice(&(length as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame)?;
    stream.flush()
}

/// 帧或握手格式错误。
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::accept_key;

    #[test]
    fn accept_key_matches_rfc() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }
}
