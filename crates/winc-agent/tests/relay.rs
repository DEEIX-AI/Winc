//! 用一个最小的 WebSocket 客户端走一遍握手、MCP 初始化和选区通知。

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use winc_agent::{Selection, Server};
use winc_config::Json;

#[test]
fn sends_selection_after_initialize() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("winc-agent-test-{unique}"));
    let server = Server::start_in(&dir, vec![PathBuf::from(r"F:\Projects\Winc")]).unwrap();
    let port = server.port();
    let lock_path = dir.join("ide").join(format!("{port}.lock"));
    let lock = Json::parse(&std::fs::read_to_string(&lock_path).unwrap()).unwrap();
    let token = lock.get("authToken").unwrap().as_str().unwrap();
    assert_eq!(lock.get("transport").unwrap().as_str(), Some("ws"));
    assert_eq!(
        lock.get("workspaceFolders").unwrap().as_array().unwrap()[0].as_str(),
        Some(r"F:\Projects\Winc")
    );

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "GET / HTTP/1.1\r\n\
         Host: 127.0.0.1\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Protocol: mcp\r\n\
         x-claude-code-ide-authorization: {token}\r\n\r\n"
    )
    .unwrap();
    let response = read_http(&mut stream);
    assert!(response.starts_with("HTTP/1.1 101"));
    assert!(response.contains("Sec-WebSocket-Protocol: mcp"));

    send_text(
        &mut stream,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
    );
    assert!(read_text(&mut stream).contains("\"result\""));
    send_text(
        &mut stream,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );

    server.set_selection(Selection {
        text: "fn main() {}".into(),
        file_path: r"F:\Projects\Winc\a.rs".into(),
        file_url: "file:///F:/Projects/Winc/a.rs".into(),
        start: (9, 4),
        end: (14, 0),
        is_empty: false,
    });
    let notification = Json::parse(&read_text(&mut stream)).unwrap();
    assert_eq!(
        notification.get("method").unwrap().as_str(),
        Some("selection_changed")
    );
    let params = notification.get("params").unwrap();
    assert_eq!(params.get("text").unwrap().as_str(), Some("fn main() {}"));
    assert_eq!(
        params.get("filePath").unwrap().as_str(),
        Some(r"F:\Projects\Winc\a.rs")
    );
    let selection = params.get("selection").unwrap();
    assert_eq!(
        selection
            .get("start")
            .unwrap()
            .get("line")
            .unwrap()
            .as_number(),
        Some(9.0)
    );

    drop(server);
    assert!(!lock_path.exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// 读到 HTTP 响应头结束。
fn read_http(stream: &mut TcpStream) -> String {
    let mut response = Vec::new();
    let mut byte = [0u8; 1];
    while !response.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).unwrap();
        response.push(byte[0]);
    }
    String::from_utf8(response).unwrap()
}

/// 发一条带掩码的文本帧。
fn send_text(stream: &mut TcpStream, text: &str) {
    let payload = text.as_bytes();
    assert!(payload.len() < 126);
    let mask = [1u8, 2, 3, 4];
    let mut frame = vec![0x81, 0x80 | payload.len() as u8];
    frame.extend_from_slice(&mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index & 3]),
    );
    stream.write_all(&frame).unwrap();
}

/// 读一条服务端发出的文本帧。
fn read_text(stream: &mut TcpStream) -> String {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).unwrap();
    assert_eq!(head[0] & 0x0f, 1);
    let length = match head[1] & 0x7f {
        126 => {
            let mut bytes = [0u8; 2];
            stream.read_exact(&mut bytes).unwrap();
            usize::from(u16::from_be_bytes(bytes))
        }
        127 => {
            let mut bytes = [0u8; 8];
            stream.read_exact(&mut bytes).unwrap();
            usize::try_from(u64::from_be_bytes(bytes)).unwrap()
        }
        length => usize::from(length),
    };
    let mut payload = vec![0u8; length];
    stream.read_exact(&mut payload).unwrap();
    String::from_utf8(payload).unwrap()
}
