//! 公开给其他程序的选中内容：编辑区与可编辑预览中的主选区、只读预览与终端中选中的文字，输入框
//! 中的文字不公开；macOS 上经辅助功能接口公开，Linux 上写入 PRIMARY 选区。

use winc_core::Selection;

use super::*;
use crate::app::Focus;
use crate::app::selected::Picked;

/// 打开内容为 `text` 的文件 `name`，焦点在编辑区。
fn open(dir_name: &str, name: &str, text: &str) -> (App, PathBuf) {
    let dir = sample_folder(dir_name);
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.focus = Focus::Editor;
    paint(&mut app);
    (app, dir)
}

/// 返回当前选中的文字与范围（UTF-16 码元）；没有选区时返回 `None`。
fn selected(app: &App) -> Option<(String, (usize, usize))> {
    let selected = app.selected_for(app.picked_selection())?;
    Some((selected.text(), selected.range))
}

#[test]
fn the_editor_selection_is_read_by_utf16_offsets() {
    let (mut app, dir) = open("ax-editor", "a.txt", "😀 你好 world\n");
    // 没有选区时不公开。
    assert_eq!(app.picked_selection(), Picked::Nothing);
    assert_eq!(selected(&app), None);

    // 表情占两个 UTF-16 码元：「你好」从第 3 个码元起。
    app.editor.active_mut().unwrap().selection = Selection::new(2, 4);
    assert_eq!(selected(&app), Some(("你好".to_owned(), (3, 2))));
    let picked = app.picked_selection();

    // 文字改变后标识随之改变；输入框持有焦点时不公开。
    app.run(winc_editor::Command::DocEnd { extend: false });
    app.run(winc_editor::Command::Insert("!".into()));
    app.editor.active_mut().unwrap().selection = Selection::new(2, 4);
    assert_ne!(app.picked_selection(), picked);
    app.focus = Focus::Search;
    assert_eq!(app.picked_selection(), Picked::Nothing);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 查询释义的是指针处的词，指针在选区上时是选中的文字；行尾之后的空白处没有。
#[cfg(target_os = "macos")]
#[test]
fn look_up_reads_the_word_under_the_pointer() {
    let (mut app, dir) = open("look-up", "a.txt", "first line\nhello brave world\n");
    let mut look_up = |pos: usize, dx: f32, selection: Selection| {
        app.editor.active_mut().unwrap().selection = selection;
        let (x, y) = app.anchor_point(pos).unwrap();
        app.pointer.mouse = (x + dx, y + app.fonts.line_height / 2.0);
        app.look_up_target()
            .map(|(text, (left, _), _)| (text, left))
    };
    let caret = Selection::point(0);
    // 「brave」从第 17 个字符起，指针在其中的 `a` 上。
    let (text, left) = look_up(19, 1.0, caret).unwrap();
    assert_eq!(text, "brave");
    let selected = look_up(19, 1.0, Selection::new(17, 28)).unwrap();
    assert_eq!(selected, ("brave world".to_owned(), left));
    // 选区在别处时仍取指针处的词。
    let (text, _) = look_up(19, 1.0, Selection::new(0, 5)).unwrap();
    assert_eq!(text, "brave");
    assert_eq!(look_up(28, 40.0, caret), None);
    let _ = std::fs::remove_dir_all(&dir);
}
