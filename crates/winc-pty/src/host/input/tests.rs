//! 按键、鼠标、粘贴和焦点编码的测试：覆盖各修饰键组合、模式开关与坐标边界。

use super::*;

fn bytes(key: Key<'_>, mods: Mods, modes: Modes) -> Vec<u8> {
    let mut out = Vec::new();
    encode(key, mods, modes, 0, &mut out);
    out
}

const NONE: Mods = Mods {
    shift: false,
    alt: false,
    ctrl: false,
};
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const ALT: Mods = Mods { alt: true, ..NONE };
const SHIFT: Mods = Mods {
    shift: true,
    ..NONE
};

#[test]
fn control_and_meta_characters() {
    let modes = Modes::default();
    assert_eq!(bytes(Key::Char('c'), CTRL, modes), [3]);
    assert_eq!(bytes(Key::Char('['), CTRL, modes), [0x1b]);
    assert_eq!(bytes(Key::Char(' '), CTRL, modes), [0]);
    assert_eq!(bytes(Key::Char('/'), CTRL, modes), [0x1f]);
    assert_eq!(bytes(Key::Char('b'), ALT, modes), b"\x1bb");
    assert_eq!(bytes(Key::Char('B'), ALT, modes), b"\x1bB");
    let both = Mods {
        ctrl: true,
        alt: true,
        shift: false,
    };
    assert_eq!(bytes(Key::Char('x'), both, modes), b"\x1b\x18");
    // 没有对应控制字符的组合不写入任何字节。
    let mut out = Vec::new();
    assert!(!encode(Key::Char('.'), CTRL, modes, 0, &mut out));
    assert!(out.is_empty());
}

#[test]
fn kitty_level_one_only_changes_ambiguous_keys() {
    let k = |key, mods| {
        let mut out = Vec::new();
        encode(key, mods, Modes::default(), DISAMBIGUATE, &mut out);
        String::from_utf8(out).unwrap()
    };
    assert_eq!(k(Key::Escape, NONE), "\x1b[27u");
    assert_eq!(k(Key::Enter, NONE), "\r");
    assert_eq!(k(Key::Enter, SHIFT), "\x1b[13;2u");
    assert_eq!(k(Key::Tab, SHIFT), "\x1b[9;2u");
    assert_eq!(k(Key::Backspace, CTRL), "\x1b[127;5u");
    assert_eq!(k(Key::Char('i'), CTRL), "\x1b[105;5u");
    assert_eq!(
        k(
            Key::Char('A'),
            Mods {
                shift: true,
                alt: true,
                ctrl: false
            }
        ),
        "\x1b[97;4u"
    );
    // 打字和方向键保持原有编码。
    assert_eq!(k(Key::Text("a"), NONE), "a");
    assert_eq!(k(Key::Up, CTRL), "\x1b[1;5A");
}

#[test]
fn mouse_reports_follow_the_requested_modes() {
    let report = |button, action, modes: u32| {
        let mut out = Vec::new();
        mouse(button, action, (4, 9), NONE, Modes(modes), &mut out).then_some(out)
    };
    let sgr = Modes::MOUSE_PRESS | Modes::MOUSE_SGR;
    assert_eq!(report(Button::Left, MouseAction::Press, 0), None);
    assert_eq!(
        report(Button::Left, MouseAction::Press, sgr).unwrap(),
        b"\x1b[<0;5;10M"
    );
    assert_eq!(
        report(Button::Left, MouseAction::Release, sgr).unwrap(),
        b"\x1b[<0;5;10m"
    );
    assert_eq!(
        report(Button::WheelDown, MouseAction::Press, sgr).unwrap(),
        b"\x1b[<65;5;10M"
    );
    // 只开 1000 时不上报拖动；开 1002 上报拖动但不上报无按键的移动；开 1003 两者都上报。
    assert_eq!(report(Button::Left, MouseAction::Motion, sgr), None);
    let drag = sgr | Modes::MOUSE_DRAG;
    assert_eq!(
        report(Button::Left, MouseAction::Motion, drag).unwrap(),
        b"\x1b[<32;5;10M"
    );
    assert_eq!(report(Button::None, MouseAction::Motion, drag), None);
    let all = sgr | Modes::MOUSE_MOTION;
    assert_eq!(
        report(Button::None, MouseAction::Motion, all).unwrap(),
        b"\x1b[<35;5;10M"
    );
    // 旧编码：每个数加 32 写成字节，松开时上报 3。
    let legacy = Modes::MOUSE_PRESS;
    assert_eq!(
        report(Button::Right, MouseAction::Press, legacy).unwrap(),
        b"\x1b[M\"%*"
    );
    assert_eq!(
        report(Button::Right, MouseAction::Release, legacy).unwrap(),
        b"\x1b[M#%*"
    );
    let mut out = Vec::new();
    assert!(!mouse(
        Button::Left,
        MouseAction::Press,
        (300, 0),
        NONE,
        Modes(legacy),
        &mut out
    ));
}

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
