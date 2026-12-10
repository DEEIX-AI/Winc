//! 序列解析辅助函数的测试：base64 解码、`file://` 地址取路径、256 色表的颜色值。

use super::*;

// 编码串带 `=` 填充，解码结果应与原字节一致；出现表外字符 `*` 时返回 `None`。
#[test]
fn base64_decodes_and_rejects_junk() {
    assert_eq!(base64(b"aGVsbG8=").unwrap(), b"hello");
    assert_eq!(base64(b"5Lit5paH").unwrap(), "中文".as_bytes());
    assert!(base64(b"a*b").is_none());
}

#[test]
fn signed_open_requests_decode_the_remote_path_and_position() {
    let mut terminal = crate::Terminal::new(80, 24, 0);
    terminal.set_nonce("secret".into());
    for (request, path, directory, line, col) in [
        ("file;0;0;/a.rs", "/a.rs", false, 0, 0),
        ("dir;0;0;/src", "/src", true, 0, 0),
        (
            "file;42;5;/%E4%B8%AD%E6%96%87%3B%25.rs",
            "/中文;%.rs",
            false,
            42,
            5,
        ),
    ] {
        terminal.feed(format!("\x1b]777;winc-open;nonce=secret;{request}\x07").as_bytes());
        assert_eq!(
            terminal.take_events(),
            [Event::Open {
                path: path.as_bytes().to_vec(),
                directory,
                line,
                col,
            }]
        );
    }
}

#[test]
fn malformed_or_unsigned_open_requests_are_ignored() {
    let mut terminal = crate::Terminal::new(80, 24, 0);
    let send = |terminal: &mut crate::Terminal, request: &str| {
        terminal.feed(format!("\x1b]777;winc-open;{request}\x07").as_bytes());
        assert!(terminal.take_events().is_empty(), "{request}");
    };
    send(&mut terminal, "nonce=secret;file;0;0;/a.rs");
    terminal.set_nonce(String::new());
    send(&mut terminal, "nonce=;file;0;0;/a.rs");
    terminal.set_nonce("secret".into());
    for request in [
        "nonce=wrong;file;0;0;/a.rs",
        "file;0;0;/a.rs",
        "nonce=secret;file;0;0;/a.rs;extra",
        "nonce=secret;other;0;0;/a.rs",
        "nonce=secret;file;0;0;a.rs",
        "nonce=secret;file;0;0;",
        "nonce=secret;file;0;0;/a%00.rs",
        "nonce=secret;file;0;0;/a%0A.rs",
        "nonce=secret;file;0;0;/a%7F.rs",
        "nonce=secret;file;0;0;/a%C2%85.rs",
        "nonce=secret;file;0;0;/a/%2e%2e/b.rs",
        "nonce=secret;dir;1;0;/src",
        "nonce=secret;dir;0;1;/src",
        "nonce=secret;file;0;1;/a.rs",
        "nonce=secret;file;+1;0;/a.rs",
        "nonce=secret;file;18446744073709551616;0;/a.rs",
    ] {
        send(&mut terminal, request);
    }
    send(
        &mut terminal,
        &format!("nonce=secret;file;0;0;/{}", "x".repeat(MAX_OPEN)),
    );
}
