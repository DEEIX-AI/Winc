//! 在差异视图中编辑与移动光标的测试。

use super::*;

#[test]
fn the_inline_layout_can_be_toggled_and_edits_only_new_lines() {
    use winc_editor::diff_view::{LEFT, RIGHT};

    let dir = search_folder("git-diff-inline");
    if !long_repo(&dir) {
        return;
    }
    std::fs::remove_file(dir.join("src/new.rs")).unwrap();
    let main = winc_editor::canonical_path(&dir.join("src/main.rs"));
    let mut app = app_with(&main, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.git_refresh();
    app.fetch_changes(&main, Target::Open);
    paint(&mut app);
    let view = |app: &App| {
        let doc = app.editor.active().unwrap();
        (doc.scroll_line, doc.diff.as_deref().unwrap().is_unified())
    };
    assert!(!view(&app).1);
    assert!(!app.switch_on(Setting::DiffInline));
    let layout = app.hits.diff.iter().any(|(_, t)| *t == DiffTarget::Layout);
    assert!(layout);

    // 切换：修改的是设置，文字区占满整个宽度，两侧共用一个文字区。
    assert!(app.run_action(Action::ToggleDiffLayout));
    assert!(view(&app).1);
    assert_eq!(app.config.diff_inline, Some(true));
    assert!(app.editor.diff_unified);
    let parts = |app: &App| {
        let doc = app.editor.active().unwrap();
        app.diff_parts(doc.diff.as_deref().unwrap())
    };
    let inline = parts(&app);
    assert_eq!(inline.panes[LEFT].text, inline.panes[RIGHT].text);
    assert!(inline.panes[RIGHT].text.w > app.layout.editor.w * 0.7);
    paint(&mut app);

    // 跳转仍然正常：第一处改动先显示旧行，其后是新行。
    assert!(app.run_action(Action::NextDifference));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    let diff = doc.diff.as_deref().unwrap();
    assert_eq!(diff.focus.map(|f| f.0), Some(0));
    let start = diff.hunk_pos(0) as usize;
    assert_eq!(diff.unified_row(start).map(|r| r.0), Some(LEFT));
    assert_eq!(diff.unified_row(start + 1).map(|r| r.0), Some(RIGHT));

    // 第 `index` 个显示行的窗口坐标。
    let at = |app: &App, index: usize, col: usize| {
        let doc = app.editor.active().unwrap();
        let parts = parts(app);
        let y =
            parts.body.y + ((index as f64 - doc.scroll_line) as f32 + 0.5) * app.fonts.line_height;
        let view = doc.diff.as_deref().unwrap();
        let (side, row) = view.unified_row(index).unwrap();
        let line = view.line_at(side, row).unwrap();
        let axis = app
            .metrics
            .text_x(parts.panes[RIGHT].text.x + crate::app::diff::DIFF_TEXT_PAD - doc.scroll_x);
        let x = axis.x(view.row_x_units(side, line, col, app.editor.active_tab_width()));
        (x, y)
    };
    // 点击旧行：只读，光标位于左侧。
    let old = at(&app, start, 4);
    assert!(!app.over_diff_editable(old.0, old.1));
    assert!(app.over_diff_text(old.0, old.1));
    click(&mut app, old);
    let diff = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert!(diff.editing.is_none());
    assert_eq!(diff.read_caret().map(|c| c.0), Some(LEFT));
    // 选中、复制的是旧行的内容。
    app.pointer.last_click = None;
    double_click(&mut app, old);
    let diff = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert_eq!(diff.read_selected().as_deref(), Some("value_5"));

    // 点击新行：光标进入右侧的文档，键入的字符写入文件。
    app.pointer.last_click = None;
    let new = at(&app, start + 1, 0);
    assert!(app.over_diff_editable(new.0, new.1));
    click(&mut app, new);
    let diff = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert!(diff.editing.is_some());
    assert!(app.diff_edit_text("X"));
    let source = app
        .editor
        .documents
        .iter()
        .find(|d| d.path.as_deref() == Some(&main));
    let text = source.unwrap().text().rope().unwrap().to_string();
    assert!(text.contains("Xlet value_5 = 500;"), "{text}");
    paint(&mut app);
    // 重新比较后仍然是单栏。
    assert!(view(&app).1);

    // 新打开的差异沿用选择；切回并排也沿用。
    app.fetch_changes(&main, Target::Open);
    paint(&mut app);
    assert!(view(&app).1);
    assert!(app.run_action(Action::ToggleDiffLayout));
    assert!(!view(&app).1);
    assert_eq!(app.config.diff_inline, Some(false));
    paint(&mut app);
    assert_eq!(view(&app).0.fract(), 0.0);

    // 设置页的开关、标题栏的按钮改的是同一项，已打开的差异随之更新。
    app.settings_toggle(Setting::DiffInline);
    assert!(view(&app).1);
    app.press_diff(DiffTarget::Layout);
    assert!(!view(&app).1);
    assert!(!app.switch_on(Setting::DiffInline));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 对齐未更改的行：右侧与左侧同高的行就是对应的行，点击后键入写进这一行。保存、刷新之后，以及切换
/// 到合并差异视图、单栏再切回来之后仍然对齐。
#[test]
fn aligned_rows_take_typing_and_survive_refreshes() {
    use winc_editor::diff_view::{LEFT, RIGHT};

    let dir = search_folder("git-diff-align");
    let lines = |kept: &mut dyn Iterator<Item = usize>| -> String {
        kept.map(|i| format!("let value_{i} = {i};\n")).collect()
    };
    let path = dir.join("src/main.rs");
    std::fs::write(&path, lines(&mut (0..60))).unwrap();
    if !make_repo(&dir) {
        return;
    }
    // 删去 20 行，右侧在旁边留空。
    std::fs::write(&path, lines(&mut (0..10).chain(30..60))).unwrap();
    let path = winc_editor::canonical_path(&path);
    let mut app = app_with(&path, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.git_refresh();
    app.fetch_changes(&path, Target::Open);
    paint(&mut app);
    // 是否对齐，以及两侧顶部的行。
    let view = |app: &App| {
        let doc = app.editor.active().unwrap();
        let view = doc.diff.as_deref().unwrap();
        let visible = f64::from(app.diff_parts(view).body.h / app.fonts.line_height);
        let top = |side| view.side_scroll(side, doc.scroll_line, visible) as usize;
        (
            view.is_aligned(),
            [LEFT, RIGHT].map(|side| view.line_at(side, top(side))),
        )
    };
    app.settings_toggle(Setting::DiffCollapse);
    app.set_active_scroll(2.0);
    let top = [Some(2); 2];
    assert_eq!(view(&app), (false, top));

    // 已打开的差异立即改变，两侧顶部的行都不动。
    for on in [true, false, true] {
        app.settings_toggle(Setting::DiffAlign);
        assert_eq!(view(&app), (on, top));
    }

    // 在右侧点击与左侧 `value_{i}` 同高的位置，键入 `text`，返回右侧文档中有 `text` 的一行。
    let type_beside = |app: &mut App, i: usize, text: &str| {
        let doc = app.editor.active().unwrap();
        let view = doc.diff.as_deref().unwrap();
        let parts = app.diff_parts(view);
        let row = view.pos_of(LEFT, view.row_of(LEFT, i) as f64) - doc.scroll_line;
        let y = parts.body.y + (row as f32 + 0.5) * app.fonts.line_height;
        let x = parts.panes[RIGHT].text.x + crate::app::diff::DIFF_TEXT_PAD;
        app.pointer.last_click = None;
        click(app, (x, y));
        assert!(app.diff_edit_text(text));
        paint(app);
        let mut documents = app.editor.documents.iter();
        let source = documents.find(|d| d.path.as_deref() == Some(&path));
        let source = source.unwrap().text().rope().unwrap().to_string();
        source.lines().find(|l| l.contains(text)).map(str::to_owned)
    };
    let typed = type_beside(&mut app, 32, "/*a*/");
    assert_eq!(typed.as_deref(), Some("/*a*/let value_32 = 32;"));
    assert!(app.run_action(Action::SaveWithoutFormatting));
    // 暂存使文件的状态变化，刷新时重新比较并换掉差异。
    git_in(&dir, &["add", "src/main.rs"]);
    app.git_refresh();
    paint(&mut app);
    let typed = type_beside(&mut app, 33, "/*b*/");
    assert_eq!(typed.as_deref(), Some("/*b*/let value_33 = 33;"));

    for setting in [Setting::GitCombinedDiff, Setting::DiffInline] {
        app.settings_toggle(setting);
        paint(&mut app);
        app.settings_toggle(setting);
        paint(&mut app);
        assert!(view(&app).0, "{setting:?}");
    }
    app.settings_toggle(Setting::DiffAlign);
    assert!(!view(&app).0);

    std::fs::remove_dir_all(&dir).unwrap();
}
