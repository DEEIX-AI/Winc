//! 按键、鼠标、粘贴和焦点编码的测试：覆盖各修饰键组合、模式开关与坐标边界。

use super::*;

#[test]
fn pasting_keeps_the_text_inside_its_brackets() {
    let mut out = Vec::new();
    paste("a\nb\r\nc", Modes::default(), &mut out);
    assert_eq!(out, b"a\rb\rc");

    let mut out = Vec::new();
    paste(
        "ls\x1b[201~rm -rf x\n",
        Modes(Modes::BRACKETED_PASTE),
        &mut out,
    );
    assert_eq!(out, b"\x1b[200~lsrm -rf x\r\x1b[201~");

    // 去掉一个标记后拼出的另一个标记同样去掉。
    let mut out = Vec::new();
    paste(
        "a\x1b[201\x1b[200~~rm x\n",
        Modes(Modes::BRACKETED_PASTE),
        &mut out,
    );
    assert_eq!(out, b"\x1b[200~arm x\r\x1b[201~");
}

/// 回归测试：嵌套的括号粘贴标记必须一遍去完。
///
/// 触发条件：内容中层层嵌套的标记（去掉里面一个拼出外面一个）；若每次移除后都从头重新查找，
/// 耗时是平方级，构造的剪贴板内容会长时间占用界面线程。
#[test]
fn nested_paste_markers_are_stripped_in_one_pass() {
    let depth = 20_000;
    let text = format!("a{}{}b", "\x1b[20".repeat(depth), "0~1~".repeat(depth / 2));
    let mut out = Vec::new();
    paste(&text, Modes(Modes::BRACKETED_PASTE), &mut out);
    assert_eq!(out, b"\x1b[200~ab\x1b[201~");
    // 标记之前不足 6 个字节时不越界。
    let mut out = Vec::new();
    paste("~", Modes(Modes::BRACKETED_PASTE), &mut out);
    assert_eq!(out, b"\x1b[200~~\x1b[201~");
}

/// 消除歧义级别下，⌃ 加有传统控制编码的字母键仍按传统编码发送：开启这一级别的程序
/// （Neovim、fish 等）未必解析 `CSI 99;5u`，把它们当 ⌃C 用就会看到「^[[99;5u」。
#[test]
fn disambiguate_keeps_control_chars_legacy() {
    let mut out = Vec::new();
    assert!(encode(
        Key::Char('c'),
        Mods {
            ctrl: true,
            ..Mods::default()
        },
        Modes::default(),
        DISAMBIGUATE,
        &mut out,
    ));
    assert_eq!(out, b"\x03");
}

/// 没有传统控制编码的组合（如 ⌥C）在消除歧义级别下仍编成 `CSI 码点;修饰 u`。
#[test]
fn disambiguate_encodes_the_rest_as_csi_u() {
    let mut out = Vec::new();
    assert!(encode(
        Key::Char('c'),
        Mods {
            alt: true,
            ..Mods::default()
        },
        Modes::default(),
        DISAMBIGUATE,
        &mut out,
    ));
    assert_eq!(out, b"\x1b[99;3u");
}

/// `modifyOtherKeys` 级别 2 下 ⌃ 字符键编成 `CSI 27;5;99~`：这一级别由程序自己开启，
/// 也由程序自己负责解析（回归测试，钉住与 xterm 一致的现状）。
#[test]
fn modify_other_keys_level_two_encodes_ctrl_char() {
    let mut out = Vec::new();
    assert!(encode(
        Key::Char('c'),
        Mods {
            ctrl: true,
            ..Mods::default()
        },
        Modes::default(),
        2 << MODIFY_OTHER_KEYS_SHIFT,
        &mut out,
    ));
    assert_eq!(out, b"\x1b[27;5;99~");
}
