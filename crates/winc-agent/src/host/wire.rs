//! 插件协议使用 Content-Length 帧，和到 agent 的按行连接独立。
use std::io::{self, BufRead, Write};
use winc_config::Json;

pub(super) fn read(input: &mut impl BufRead) -> Option<Json> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line.trim().is_empty() {
            break;
        }
        let (key, v) = line.split_once(':')?;
        if key.eq_ignore_ascii_case("Content-Length") {
            length = v.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length.filter(|n| *n <= 32 << 20)?];
    input.read_exact(&mut body).ok()?;
    Json::parse(std::str::from_utf8(&body).ok()?)
}
pub(super) fn write(out: &mut impl Write, msg: &Json) -> io::Result<()> {
    let body = msg.compact();
    write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    out.flush()
}
