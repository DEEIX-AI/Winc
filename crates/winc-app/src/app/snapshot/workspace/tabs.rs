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

/// `editor.breadcrumbs` 可以在底部状态栏、编辑区顶部和隐藏之间切换：
/// - `top` 模式在每个窗格的标签栏下方显示可点击路径段，状态栏不再重复显示，菜单从路径栏下方弹出；
/// - 隐藏状态栏时顶部路径栏照常工作；拆分窗格各自拥有顶部路径栏，点击后台窗格路径段会切到该窗格
///   并弹出其目录菜单；回到欢迎页时顶部路径栏收起；
/// - `off` 模式顶部与状态栏都不显示路径段。
#[test]
fn breadcrumbs_can_move_to_editor_top_or_hide() {
    use crate::theme::{BREADCRUMB_HEIGHT, TOP_BAR, TOP_BAR_END};
    use winc_config::Breadcrumbs;
    use winc_editor::panes::Axis;

    let dir = sample_folder("breadcrumbs-position");
    let mut app = app_with(&dir, false);
    let short = dir.join("short.rs");
    let dockerfile = dir.join("Dockerfile");
    app.open_path(&short);
    paint(&mut app);

    // 默认 `bottom`：路径段在状态栏中，顶部路径栏不占高度。
    assert_eq!(app.breadcrumbs(), Breadcrumbs::Bottom);
    assert_eq!(app.layout.breadcrumbs.h, 0.0);
    assert!(!app.hits.crumbs.is_empty());
    assert!(
        app.hits
            .crumbs
            .iter()
            .all(|(r, _)| r.y >= app.layout.status.y)
    );

    // `off`：顶部与底部都没有路径段。
    app.config.breadcrumbs = Some(Breadcrumbs::Off);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.breadcrumbs.h, 0.0);
    assert_eq!(app.layout.editor.y, TOP_BAR_END);
    assert!(app.hits.crumbs.is_empty());

    // `top`：路径栏紧接在标签栏下方，状态栏不再重复绘制路径段，菜单从路径栏下方弹出。
    app.config.breadcrumbs = Some(Breadcrumbs::Top);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.breadcrumbs.y, TOP_BAR_END);
    assert_eq!(app.layout.breadcrumbs.h, BREADCRUMB_HEIGHT);
    assert_eq!(app.layout.editor.y, TOP_BAR_END + BREADCRUMB_HEIGHT);
    assert!(!app.hits.crumbs.is_empty());
    assert!(app.hits.crumbs.iter().all(|(r, _)| {
        r.y >= app.layout.breadcrumbs.y && r.bottom() <= app.layout.breadcrumbs.bottom()
    }));
    let root_crumb = app.hits.crumbs[0].0;
    let (cx, cy) = (
        root_crumb.x + root_crumb.w / 2.0,
        root_crumb.y + root_crumb.h / 2.0,
    );
    app.on_mouse_move(cx, cy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    let popup = app
        .popup()
        .expect("clicking top folder crumb should open folder menu");
    assert_eq!(
        popup.line,
        Some((app.layout.breadcrumbs.y, app.layout.breadcrumbs.bottom()))
    );
    app.dismiss_popup();

    // 隐藏状态栏后，顶部路径栏及点击交互照常可用。
    app.config.status_bar = Some(false);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.breadcrumbs.y, TOP_BAR_END);
    assert_eq!(app.layout.breadcrumbs.h, BREADCRUMB_HEIGHT);
    assert!(!app.hits.crumbs.is_empty());

    // 拆分窗格（左右与上下）：每个窗格都有顶部路径栏，点击后台窗格路径段会聚焦并打开菜单。
    app.split_editor(Axis::Row);
    app.open_path(&dockerfile);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.panes.rects.len(), 2);
    for pane in &app.panes.rects {
        assert_eq!(pane.breadcrumbs.h, BREADCRUMB_HEIGHT);
        assert_eq!(pane.editor.y, pane.breadcrumbs.bottom());
    }
    let right_pane = app.editor.panes.focused;
    let left_pane = app
        .panes
        .rects
        .iter()
        .find(|p| p.id != right_pane)
        .copied()
        .expect("should have a background left pane");
    let click_x = left_pane.breadcrumbs.x + 24.0;
    let click_y = left_pane.breadcrumbs.y + left_pane.breadcrumbs.h / 2.0;
    app.on_mouse_move(click_x, click_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.panes.focused, left_pane.id);
    assert!(app.popup().is_some());
    app.dismiss_popup();

    app.split_editor(Axis::Column);
    app.relayout();
    paint(&mut app);
    let lower_pane = app
        .panes
        .rects
        .iter()
        .find(|pane| pane.whole.y > app.layout.top_bar.y)
        .expect("vertical split should create a lower pane");
    assert_eq!(lower_pane.tabs.h, TOP_BAR);
    assert_eq!(lower_pane.breadcrumbs.y, lower_pane.whole.y + TOP_BAR);
    assert_eq!(lower_pane.breadcrumbs.h, BREADCRUMB_HEIGHT);
    assert_eq!(lower_pane.editor.y, lower_pane.breadcrumbs.bottom());

    // 关闭所有文件回到欢迎页：顶部路径栏收起。
    while let Some(active) = app.editor.active {
        app.close_tab(active);
    }
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.breadcrumbs.h, 0.0);

    std::fs::remove_dir_all(dir).unwrap();
}
