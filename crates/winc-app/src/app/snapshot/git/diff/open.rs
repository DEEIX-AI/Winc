//! 差异标题栏上的「打开文件」：打开差异对应的工作区文件，停在差异中正在看的那一行。

use super::*;
use crate::app::DiffTarget;

/// 回归：单栏差异最后一行下方的空白属于只读的左侧，点击后无法输入。
#[test]
fn clicking_below_a_unified_diff_edits_the_file() {
    let Some((mut app, root)) = git_app("git-diff-click-below", false) else {
        return;
    };
    let file = root.join("short.txt");
    std::fs::write(&file, "one\n").unwrap();
    git_in(&root, &["add", "short.txt"]);
    git_in(&root, &["commit", "-q", "-m", "short"]);
    std::fs::write(&file, "two\n").unwrap();
    app.git_refresh();
    app.git_preview_changes(&file);
    app.press_diff(DiffTarget::Layout);
    paint(&mut app);
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    let text = app.diff_parts(view).panes[1].text;
    app.on_mouse_move(text.x + 4.0, text.y + text.h - 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    app.diff_edit_text("x");
    assert!(
        app.editor
            .active()
            .unwrap()
            .diff
            .as_deref()
            .unwrap()
            .editing
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// F4（`DiffOpenFile`）与标题栏上的「打开文件」做同一件事：打开文件、停在差异正在看的地方。
/// 打开以后不是差异了，同一个命令不再接手（同一个键留给其他命令）。
#[test]
fn the_open_file_key_does_the_same_as_the_header_button() {
    use crate::keymap::{Action, Context};

    let Some((mut app, root)) = git_app("git-diff-open-key", false) else {
        return;
    };
    // 一百行的文件提交以后改动第 61 行（下标 60）。
    let file = root.join("long.txt");
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    std::fs::write(&file, &text).unwrap();
    git_in(&root, &["add", "long.txt"]);
    git_in(&root, &["commit", "-q", "-m", "long"]);
    std::fs::write(&file, text.replace("line 60\n", "line sixty\n")).unwrap();
    app.git_refresh();
    app.git_preview_changes(&file);
    paint(&mut app);
    app.focus = crate::app::Focus::Editor;
    let key = crate::keymap::single_stroke(Action::DiffOpenFile, Context::Editor).unwrap();

    assert!(app.on_shortcut(key));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(file.as_path()));
    let (line, col) = doc.text().pos_to_line_col(doc.selection.head);
    assert!(line <= 60 && col == 0, "{line}:{col}");
    // 改动的那一行仍在屏幕上。
    let row = doc.row_of(60) as f64;
    assert!(row >= doc.scroll_line && row < doc.scroll_line + app.visible_lines() as f64);
    assert!(doc.diff.is_none());

    // 打开的是文件本身，不是差异：同一个命令在普通文件里不接手。
    assert!(!app.run_action(Action::DiffOpenFile));
    let _ = std::fs::remove_dir_all(&root);
}
