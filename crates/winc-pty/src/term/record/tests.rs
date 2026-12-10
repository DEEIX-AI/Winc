//! 保存最近输出的测试：样式和折行写进另一个终端后还原，等输入的提示符和全屏程序的画面不保存。

use super::*;
use crate::protocol::Color;

/// shell 集成上报命令开始时附带的随机数。
const NONCE: &str = "0123456789abcdef";

#[test]
fn recent_output_keeps_styles_and_rewraps() {
    let mut old = Terminal::new(10, 3, 100);
    old.feed(b"\x1b[1;31mred\x1b[0m plain 0123456789abc\r\nnext\r\n");
    let mut new = Terminal::new(40, 5, 100);
    new.feed(&old.recent_output());
    assert_eq!(new.screen_text(), "red plain 0123456789abc\nnext");
    let red = new.line(0).runs[0].style;
    assert!(red.attrs.has(Attrs::BOLD));
    assert_eq!(red.fg, Color::Indexed(1));
    assert_eq!(new.line(0).runs[1].style, Style::default());
}

#[test]
fn waiting_prompts_and_full_screen_programs_are_left_out() {
    let mut t = Terminal::new(20, 4, 100);
    t.set_nonce(NONCE.into());
    let run = |cmd: &str| format!("\x1b]133;B\x07{cmd}\r\n\x1b]133;C;nonce={NONCE}\x07");
    let prompt = "\x1b]133;A\x07$ ";
    t.feed(format!("{prompt}{}a\r\n\x1b]133;D;0\x07{prompt}", run("ls")).as_bytes());
    assert_eq!(t.recent_output(), b"$ ls\r\na\r\n");
    // 命令还在运行：提示符和命令都保存；备用屏上的画面不保存。
    t.feed(format!("{}working\r\n\x1b[?1049hfull screen", run("top")).as_bytes());
    assert_eq!(t.recent_output(), b"$ ls\r\na\r\n$ top\r\nworking\r\n");
}
