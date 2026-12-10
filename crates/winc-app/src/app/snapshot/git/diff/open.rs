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
