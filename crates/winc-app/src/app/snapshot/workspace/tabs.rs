//! 标签栏的测试：按序号与最近使用切换、拖动调整顺序、把未命名文档拖到文件树上另存、多选与关闭、
//! 双击关闭、窗口变窄时留住当前标签，以及图片和 SVG 的预览标签。

use super::*;

/// 返回第 `index` 个标签（从 0 起）内的一点：距标签左边缘 20 逻辑像素，垂直居中。
fn tab_point(app: &App, index: usize) -> (f32, f32) {
    let rect = app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab;
    (rect.x + 20.0, rect.y + rect.h / 2.0)
}

/// 未命名文档的标签拖到文件树中的目录上松开：在该目录中插入填好名字的输入行，确认后文档保存为
/// 该目录中的新文件，仍是原来的标签。
#[test]
fn dropping_an_untitled_tab_on_a_folder_saves_it_there() {
    let dir = search_folder("tabs-save-drop");
    let mut app = app_with(&dir, false);
    app.new_file();
    app.run(winc_editor::Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    paint(&mut app);
    let (x, y) = tab_point(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    let (x, y) = tree_row_center(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_up(MouseButton::Left);
    let src = dir.join("src");
    let input = app.panels.name_input.as_ref().unwrap();
    assert_eq!((&input.dir, input.field.text()), (&src, "untitled.txt"));

    app.submit_name_input();
    let path = src.join("untitled.txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "draft");
    let doc = app.editor.document(id).unwrap();
    assert_eq!(doc.path.as_deref(), Some(path.as_path()));
    assert!(!doc.is_dirty());
    assert_eq!(app.editor.tab_count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 开启「关闭标签页时放弃修改」后关闭标签不询问、不写盘，退出仍然询问。
#[test]
fn closing_a_tab_discards_edits_only_when_enabled() {
    let dir = sample_folder("close-discard");
    let file = dir.join("a.txt");
    std::fs::write(&file, "a\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.close_without_saving = Some(true);
    app.config.hot_exit = Some(false);
    app.run(winc_editor::Command::Insert("x".into()));
    app.close_tab(app.editor.active.unwrap());
    assert!(app.closing.prompt.is_none() && app.editor.documents.is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\n");

    app.open_path(&file);
    app.run(winc_editor::Command::Insert("x".into()));
    app.request_close(crate::app::lifecycle::closing::CloseRequest::Quit);
    assert!(app.closing.prompt.is_some() && !app.closing.quit_requested);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 多选跨过固定分界时，标签栏内只调整同一组，固定的预览文件不再被下一个预览替换。
#[test]
fn pinned_previews_survive_mixed_tab_drags() {
    use crate::keymap::Action;
    let dir = sample_folder("pin-preview");
    let mut app = app_with(&dir, false);
    app.config.preview_on_click = Some(true);
    app.preview_path(&dir.join("a.txt"));
    let pin = app.editor.active().unwrap().id;
    assert!(app.run_action(Action::TogglePinTab));
    app.preview_path(&dir.join("short.rs"));
    app.open_path(&dir.join("Cargo.toml"));
    app.open_path(&dir.join("Dockerfile"));
    let ids = |app: &App| app.editor.tabs().iter().map(|d| d.id).collect::<Vec<_>>();
    let before = ids(&app);
    assert_eq!(before[0], pin);
    app.activate_tab(0);
    app.select_tab_range(2);
    paint(&mut app);
    let (x, y) = tab_point(&app, 1);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(app.layout.tabs.right() - 1.0, y);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(ids(&app), [pin, before[3], before[1], before[2]]);
    app.run_action(Action::CloseAllTabs);
    assert_eq!(ids(&app), [pin]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn each_pane_reuses_its_own_preview_tab() {
    use winc_editor::panes::Axis;
    let dir = sample_folder("preview-per-pane");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.preview_on_click = Some(true);
    let left = app.editor.panes.focused;
    app.split_editor(Axis::Row);
    let right = app.editor.panes.focused;
    app.focus_pane(left);
    app.preview_path(&dir.join("a.txt"));
    app.focus_pane(right);
    app.preview_path(&dir.join("Dockerfile"));
    assert_eq!(app.editor.active().unwrap().name(), "Dockerfile");
    assert_eq!(app.preview_index(), app.editor.active);
    app.focus_pane(left);
    assert_eq!(app.editor.active().unwrap().name(), "a.txt");
    assert_eq!(app.preview_index(), app.editor.active);
    app.preview_path(&dir.join("Cargo.toml"));
    let names: Vec<_> = app
        .editor
        .tabs()
        .iter()
        .map(|d| d.name().into_owned())
        .collect();
    assert_eq!(names, ["short.rs", "Cargo.toml"]);
    app.settings_toggle(Setting::PreviewOnClick);
    app.settings_toggle(Setting::PreviewOnClick);
    assert!(app.preview_index().is_none());
    app.focus_pane(right);
    assert_eq!(app.editor.active().unwrap().name(), "Dockerfile");
    assert!(app.preview_index().is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn related_file_results_require_the_original_pane_and_document() {
    use crate::app::workspace::related::RelatedSearch;
    use std::sync::mpsc;
    use winc_editor::panes::Axis;
    let dir = sample_folder("related-file-source");
    let path = dir.join("short.css");
    std::fs::write(&path, "").unwrap();
    let source = dir.join("short.rs");
    let mut app = app_with(&source, false);
    let pane = app.editor.panes.focused;
    let doc = app.editor.active().unwrap().id;
    let pending = |app: &mut App| {
        let (sender, result) = mpsc::channel();
        app.disk.related = Some(RelatedSearch {
            pane,
            doc,
            path: source.clone(),
            result,
        });
        sender
    };
    let sender = pending(&mut app);
    app.poll_related_file();
    app.split_editor(Axis::Row);
    // 右窗格也显示同一文档，来源仍须匹配窗格。
    sender.send(Some(path.clone())).unwrap();
    app.poll_related_file();
    assert_eq!(app.editor.active().unwrap().id, doc);

    app.focus_pane(pane);
    let sender = pending(&mut app);
    app.open_path(&dir.join("Dockerfile"));
    sender.send(Some(path.clone())).unwrap();
    app.poll_related_file();
    assert_eq!(app.editor.active().unwrap().name(), "Dockerfile");

    app.open_path(&source);
    let superseded = pending(&mut app);
    app.go_to_related_file();
    assert_eq!(app.editor.active().unwrap().name(), "short.css");
    assert!(superseded.send(Some(path)).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 隐藏标签栏后，不绘制标签与新建按钮；编辑区顶栏在没有窗口按钮或红绿灯占用时收起，顶部点击
/// 仍落到正文上，侧栏收起后可通过状态栏左端入口重新打开；自定义右置窗口按钮保留顶栏高度，
/// 但下方分栏窗格同样不留标签栏。
#[test]
fn hiding_the_tab_bar_collapses_unused_chrome_and_keeps_editor_clickable() {
    use crate::app::{StatusItem, WindowControls};
    use crate::keymap::Action;
    use crate::theme::{ISLAND_MARGIN, TOP_BAR, TOP_BAR_END};
    use winc_editor::panes::Axis;

    let dir = sample_folder("hide-tab-bar");
    let mut app = app_with(&dir, false);
    app.config.ui_native_title_bar = Some(true);
    app.sync_title_bar();
    app.open_path(&dir.join("short.rs"));
    paint(&mut app);

    assert!(app.tab_bar_shown());
    assert_eq!(app.layout.top_bar.h, TOP_BAR);
    assert_eq!(app.layout.editor.y, TOP_BAR_END);
    assert!(!app.hits.tabs.is_empty());

    // 通过命令关闭标签栏：侧栏展开时编辑区顶栏收起，正文顶到卡片上沿，且顶部区域属于编辑区。
    assert!(app.run_action(Action::ToggleTabBar));
    assert!(!app.tab_bar_shown());
    assert_eq!(app.config.tab_bar, Some(false));
    paint(&mut app);
    assert_eq!(app.layout.top_bar.h, 0.0);
    assert_eq!(app.layout.tabs.w, 0.0);
    assert_eq!(app.layout.editor.y, ISLAND_MARGIN);
    assert!(app.hits.tabs.is_empty());
    assert_eq!(app.tabs.new_tab.w, 0.0);
    assert!(app.layout.sidebar_button.w > 0.0);

    let editor_top_x = app.layout.text.x + 20.0;
    let editor_top_y = ISLAND_MARGIN + 10.0;
    assert!(!app.over_title_bar(editor_top_x, editor_top_y));

    // 收起侧栏：无左置窗口按钮/红绿灯时编辑区顶栏保持收起，状态栏左端出现侧栏入口且可重新打开。
    app.toggle_sidebar();
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);
    if app.left_end() == 0.0 {
        assert_eq!(app.layout.top_bar.h, 0.0);
        assert_eq!(app.layout.sidebar_button.w, 0.0);
        let sidebar_hit = app
            .hits
            .status
            .iter()
            .find(|(_, item)| *item == StatusItem::Sidebar)
            .map(|(rect, _)| *rect)
            .expect("collapsed sidebar should expose a status bar toggle");
        let (sx, sy) = (
            sidebar_hit.x + sidebar_hit.w / 2.0,
            sidebar_hit.y + sidebar_hit.h / 2.0,
        );
        app.on_mouse_move(sx, sy);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        assert!(app.sidebar_open());
    } else {
        assert_eq!(app.layout.top_bar.h, TOP_BAR);
        assert_eq!(app.layout.tabs.w, 0.0);
        assert!(app.hits.tabs.is_empty());
        assert!(app.layout.sidebar_button.w > 0.0);
    }

    // 自定义右置窗口按钮：保留顶栏高度以容纳窗口按钮，但仍不绘制标签；下方拆分窗格收起标签栏。
    app.window.controls = true;
    app.set_window_controls(WindowControls::default());
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.top_bar.h, TOP_BAR);
    assert_eq!(app.layout.tabs.w, 0.0);
    assert!(app.hits.tabs.is_empty());
    assert_eq!(app.tabs.new_tab.w, 0.0);

    app.split_editor(Axis::Column);
    app.relayout();
    paint(&mut app);
    let bottom_pane = app
        .panes
        .rects
        .iter()
        .find(|pane| pane.whole.y > app.layout.top_bar.y)
        .expect("vertical split should create a lower pane");
    assert_eq!(bottom_pane.tabs.h, 0.0);
    assert_eq!(bottom_pane.editor, bottom_pane.whole);

    // 再次切换恢复标签栏。
    assert!(app.run_action(Action::ToggleTabBar));
    assert!(app.tab_bar_shown());
    paint(&mut app);
    assert_eq!(app.layout.top_bar.h, TOP_BAR);
    assert!(app.layout.tabs.w > 0.0);
    assert!(!app.hits.tabs.is_empty());

    std::fs::remove_dir_all(dir).unwrap();
}
