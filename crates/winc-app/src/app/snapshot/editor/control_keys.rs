//! macOS 上 `⌃` 字母键对应的编辑命令：两套方案各自的行首、行尾，删除和剪切到行尾，交换字符，
//! 插入换行，滚到中间，以及等同于方向键、删除键的命令。

use super::*;
use crate::keymap::Action;

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

fn head(app: &App) -> usize {
    app.editor.active().unwrap().selection.head
}

/// 准备一个只有 `content` 的文件，光标在 `at`。
fn editor_with(name: &str, content: &str, at: usize) -> App {
    let dir = sample_folder(name);
    let file = dir.join("short.rs");
    std::fs::write(&file, content).unwrap();
    let mut app = app_with(&file, false);
    app.select(at, at);
    app
}

/// 剪切到行尾把剪下的文字放进剪贴板，在行尾时剪下换行符；删除到行尾不动剪贴板。
#[test]
fn cut_and_delete_to_line_end() {
    let mut app = editor_with("control-kill", "abc def\nxyz\n", 3);
    assert!(app.run_action(Action::CutToLineEnd));
    assert_eq!(text(&app), "abc\nxyz\n");
    assert_eq!(app.clipboard_text().as_deref(), Some(" def"));
    assert!(app.run_action(Action::CutToLineEnd));
    assert_eq!(text(&app), "abcxyz\n");
    assert_eq!(app.clipboard_text().as_deref(), Some("\n"));
    assert!(app.run_action(Action::DeleteAllRight));
    assert_eq!(text(&app), "abc\n");
    assert_eq!(app.clipboard_text().as_deref(), Some("\n"));
}

/// 交换字符后光标移到两个字符之后；插入换行后光标留在原处。
#[test]
fn transpose_and_line_break() {
    let mut app = editor_with("control-transpose", "ab\n", 1);
    assert!(app.run_action(Action::TransposeLetters));
    assert_eq!((text(&app).as_str(), head(&app)), ("ba\n", 2));
    app.select(1, 1);
    assert!(app.run_action(Action::InsertLineBreak));
    assert_eq!((text(&app).as_str(), head(&app)), ("b\na\n", 1));
}
