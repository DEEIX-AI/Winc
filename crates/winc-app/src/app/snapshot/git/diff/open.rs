//! 差异标题栏上的「打开文件」：打开差异对应的工作区文件，停在差异中正在看的那一行。

use super::*;
use crate::app::DiffTarget;
use winc_editor::diff_view::{DiffSide, DiffView, SideRow};

/// 一百行的文件提交以后改动第 61 行（下标 60），返回文件路径。
fn long_change(root: &Path) -> PathBuf {
    let file = root.join("long.txt");
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    std::fs::write(&file, &text).unwrap();
    git_in(root, &["add", "long.txt"]);
    git_in(root, &["commit", "-q", "-m", "long"]);
    std::fs::write(&file, text.replace("line 60\n", "line sixty\n")).unwrap();
    file
}

/// 标题栏上是否有「打开文件」。
fn has_open_button(app: &mut App) -> bool {
    paint(app);
    app.hits
        .diff
        .iter()
        .any(|(_, t)| *t == DiffTarget::OpenFile)
}

/// 当前文档的路径、光标所在的（行，列）和第 `line` 行是否在屏幕上。
fn opened(app: &App, line: usize) -> (Option<PathBuf>, (usize, usize), bool) {
    let doc = app.editor.active().unwrap();
    let caret = doc.text().pos_to_line_col(doc.selection.head);
    let row = doc.row_of(line) as f64;
    let shown = row >= doc.scroll_line && row < doc.scroll_line + app.visible_lines() as f64;
    (doc.path.clone(), caret, shown)
}

#[test]
fn the_diff_header_opens_the_file_where_the_diff_is_looking() {
    let Some((mut app, root)) = git_app("git-diff-open-file", false) else {
        return;
    };
    let file = long_change(&root);
    app.git_refresh();
    app.git_preview_changes(&file);
    assert!(has_open_button(&mut app));

    // 差异滚到改动处：打开后改动的那一行仍在屏幕上，光标停在右侧最上面的一行。
    app.press_diff(DiffTarget::OpenFile);
    let (path, (line, col), shown) = opened(&app, 60);
    assert_eq!(path.as_deref(), Some(file.as_path()));
    assert!(line <= 60 && col == 0, "{line}:{col}");
    assert!(shown);
    assert_eq!(app.focus, Focus::Editor);

    // 光标在右侧：停在光标处。
    let doc = app.editor.active_mut().unwrap();
    let at = doc.text().line_col_to_pos(70, 3);
    app.select(at, at);
    app.git_preview_changes(&file);
    let index = app.editor.active.unwrap();
    app.editor.documents[index]
        .diff
        .as_deref_mut()
        .unwrap()
        .editing = true;
    app.press_diff(DiffTarget::OpenFile);
    let (path, caret, shown) = opened(&app, 70);
    assert_eq!(path.as_deref(), Some(file.as_path()));
    assert_eq!(caret, (70, 3));
    assert!(shown);

    // 文件已不在工作区中：说明原因，仍停在差异上。
    app.git_preview_changes(&file);
    let diff = app.editor.active().unwrap().id;
    std::fs::remove_file(&file).unwrap();
    app.press_diff(DiffTarget::OpenFile);
    assert_eq!(app.editor.active().unwrap().id, diff);
    let message = app.status.message.as_deref().or(app.notices.text());
    assert_eq!(message, Some(winc_i18n::t!("git-commit-open-deleted")));

    // 没有对应文件的差异（两段文字的比较）没有这个按钮。
    let language = winc_syntax::detect("texts.txt");
    let side = |title: &str, text: &str| DiffSide::new(title, text, None, language);
    let view = DiffView::new(side("a", "one\n"), side("b", "two\n"));
    app.editor.show_diff("texts", view);
    assert!(!has_open_button(&mut app));
    let _ = std::fs::remove_dir_all(&root);
}

/// 打开查找条时差异不移动、不打开文件，`Esc` 关闭查找条；开始输入时在后台打开的标签停在差异中
/// 的高度。
#[test]
fn finding_in_a_diff_keeps_the_place_being_read() {
    let Some((mut app, root)) = git_app("git-diff-find-place", false) else {
        return;
    };
    let file = long_change(&root);
    app.git_refresh();
    app.git_preview_changes(&file);
    paint(&mut app);
    let diff = app.editor.active.unwrap();
    let place = |app: &App| {
        let doc = &app.editor.documents[diff];
        let rows = &doc.diff.as_deref().unwrap().rows[1];
        let folds = rows.iter().filter(|r| matches!(r, SideRow::Fold { .. }));
        (doc.scroll_line, folds.count(), app.editor.documents.len())
    };
    let before = place(&app);
    app.open_search(false);
    assert_eq!(place(&app), before);
    // 差异中尚未放置光标，不取顶部一行的词作为查找内容。
    assert!(app.bars.search.query.is_empty());
    app.focus = Focus::Editor;
    let escape = winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape);
    let event = crate::app::input::keyboard::EditorKey {
        key: &escape,
        text: None,
        repeat: false,
    };
    app.on_key_editor(&event, false);
    assert!(!app.bars.find.open);

    assert!(app.place_read_caret());
    app.diff_edit_text("x");
    let source = (app.editor.documents.iter())
        .position(|d| d.path.as_deref() == Some(file.as_path()))
        .unwrap();
    app.editor.active = Some(source);
    app.run_when_loaded();
    // 光标靠近差异屏幕的顶部，切换过来后同样靠近顶部；未对齐时停在底部。
    let doc = app.editor.active().unwrap();
    let row = doc.row_of(doc.text().line_of(doc.selection.head)) as f64;
    assert!(doc.scroll_line > 0.0 && row - doc.scroll_line < 10.0);
    let _ = std::fs::remove_dir_all(&root);
}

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
