//! 底部面板「书签」标签的测试：从浮窗放进面板、跟随当前文档、在标签与终端之间切换、关闭、
//! 面板内的跳转、右键与滚轮。

use super::*;
use crate::app::editor::definition::Places;
use crate::app::workspace::bookmark_dock::BookmarkDockPart;
use crate::keymap::Action;

/// 打开 `search_folder` 的 `src/main.rs`，在第 1、3 行打上书签。
fn app_with_bookmarks(name: &str) -> (App, std::path::PathBuf) {
    let dir = search_folder(name);
    let main = dir.join("src/main.rs");
    let mut app = app_with(&main, false);
    paint(&mut app);
    bookmark(&mut app, &[1, 3]);
    (app, dir)
}

/// 在第 `lines` 各行打上书签。
fn bookmark(app: &mut App, lines: &[usize]) {
    for &line in lines {
        let at = app.editor.active().unwrap().text().line_start(line);
        app.select(at, at);
        app.run_action(Action::ToggleBookmark);
    }
    paint(app);
}

/// 把书签列表放进底部面板。
fn dock(app: &mut App) {
    app.run_action(Action::ListBookmarks);
    app.dock_bookmarks();
    paint(app);
    assert!(app.docked_bookmark_shown());
}

/// 没有书签时列出书签：只有状态栏提示，不出现浮窗（与现在一致）。
#[test]
fn listing_bookmarks_without_any_still_only_flashes() {
    let dir = search_folder("bookmark-dock-empty");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    app.run_action(Action::ListBookmarks);
    assert!(!app.overlays.picker.open);
    assert_eq!(app.status.message.as_deref(), Some("此文件中暂无书签"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 书签浮窗底栏右端有「在底部显示」；点它之后浮窗关闭，列表放进打开的面板，焦点在列表里。
#[test]
fn the_bookmark_card_moves_to_the_bottom_panel() {
    let (mut app, dir) = app_with_bookmarks("bookmark-dock-button");
    app.run_action(Action::ListBookmarks);
    paint(&mut app);
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.hits.len(), 2);
    let button = app
        .places_dock_button()
        .expect("书签浮窗的底栏应提供「在底部显示」");
    let at = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    click(&mut app, at);
    paint(&mut app);

    assert!(!app.overlays.picker.open);
    assert!(app.docked_bookmark_shown());
    assert!(app.terminal.primary.open);
    assert_eq!(app.focus, Focus::BookmarkDock);
    assert_eq!(app.bookmark_dock.hits.len(), 2);
    let line = |app: &App| {
        let doc = app.editor.active().unwrap();
        doc.text().line_of(doc.selection.head)
    };
    assert_eq!(line(&app), 3, "浮窗关掉后光标仍在原处");

    // 面板里选中第二条并回车：跳到该行，面板留着、焦点留在列表。
    app.bookmark_dock_select(1);
    app.bookmark_dock_accept();
    paint(&mut app);
    assert_eq!(line(&app), 3);
    assert!(app.docked_bookmark_shown());
    assert_eq!(app.focus, Focus::BookmarkDock);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 面板跟随当前标签：换文件、增删书签都跟上；回到原文件时又是它自己的书签。
#[test]
fn the_bookmark_panel_follows_the_active_document() {
    let (mut app, dir) = app_with_bookmarks("bookmark-dock-follow");
    dock(&mut app);
    assert_eq!(app.bookmark_dock.hits.len(), 2);

    // 切到没有书签的文件：列表空了，标签还在。
    app.open_path(&dir.join("src/config.rs"));
    paint(&mut app);
    assert!(app.docked_bookmark_shown());
    assert!(app.bookmark_dock.hits.is_empty());

    // 在新文件里加书签：列表跟上。
    bookmark(&mut app, &[2]);
    assert_eq!(app.bookmark_dock.hits.len(), 1);

    // 回到原来的文件：它自己的两个书签。
    app.open_path(&dir.join("src/main.rs"));
    paint(&mut app);
    assert_eq!(app.bookmark_dock.hits.len(), 2);

    // 在第一个书签所在行上方插入一行：书签跟着下移，列表里的行号也变。
    app.select(0, 0);
    app.run(winc_editor::Command::Insert("// 新的一行\n".into()));
    paint(&mut app);
    let listed: Vec<usize> = app
        .bookmark_dock
        .places
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|place| place.line)
        .collect();
    assert_eq!(listed, [2, 4]);

    // 删掉两个书签：列表跟着空。
    app.run_action(Action::ClearBookmarks);
    paint(&mut app);
    assert!(app.bookmark_dock.hits.is_empty());
    assert!(app.docked_bookmark_shown());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 标签与终端内容之间来回切；关闭标签时面板里没有终端就一起收起。
#[test]
fn the_bookmark_tab_switches_with_the_terminal_and_closes() {
    let (mut app, dir) = app_with_bookmarks("bookmark-dock-switch");
    dock(&mut app);

    // 点终端标签（或新建标签）时面板让出内容，标签留着。
    app.show_terminal_content();
    assert!(!app.docked_bookmark_shown());
    assert!(app.bookmark_dock.docked);

    // 点回「书签」标签。
    app.show_docked_bookmarks();
    assert!(app.docked_bookmark_shown());
    assert_eq!(app.focus, Focus::BookmarkDock);

    // 关闭标签：面板里没有终端，面板一起收起，焦点回到编辑区。
    app.close_docked_bookmarks();
    assert!(!app.bookmark_dock.docked);
    assert!(!app.terminal.primary.open);
    assert_eq!(app.focus, Focus::Editor);

    // 可以再从浮窗放进来。
    dock(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 面板头部有「在浮窗中打开」：浮窗按当前文档给出书签，面板保持显示。
#[test]
fn the_panel_header_reopens_the_floating_card() {
    let (mut app, dir) = app_with_bookmarks("bookmark-dock-popup");
    dock(&mut app);
    paint(&mut app);
    assert!(
        app.hits
            .terminal
            .iter()
            .any(|(_, hit)| *hit == crate::app::terminal::HeaderHit::BookmarkPopup),
        "面板头部应有「在浮窗中打开」"
    );

    app.list_bookmarks();
    paint(&mut app);
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.hits.len(), 2);
    assert!(app.docked_bookmark_shown(), "打开浮窗不影响面板");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 浮窗里的列表确实是书签时 `⌘↩` 才把列表放进面板；其他种类不提供。
#[test]
fn only_the_bookmark_card_offers_the_panel_button() {
    let (mut app, dir) = app_with_bookmarks("bookmark-dock-other");
    app.run_action(Action::ListBookmarks);
    paint(&mut app);
    assert!(app.bookmarks_listed());
    app.close_picker();

    // 定义、用法的浮窗（这里直接放一份「在文件中查找」的结果）没有这个按钮。
    app.focus = Focus::Picker;
    app.overlays.picker.places = Some(Places::search("config".into(), Vec::new()));
    app.overlays.picker.open = true;
    paint(&mut app);
    assert!(!app.bookmarks_listed());
    assert!(app.places_dock_button().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 面板上的右键不弹出终端或编辑区的菜单；滚轮不把面板滚走。
#[test]
fn right_clicks_and_wheel_on_the_bookmark_panel_stay_in_it() {
    let (mut app, dir) = app_with_bookmarks("bookmark-dock-mouse");
    dock(&mut app);
    let list = app.bookmark_dock_parts().unwrap().list.list;
    let at = (list.x + 60.0, list.y + 4.0);
    assert_eq!(
        app.bookmark_dock_part_at(at.0, at.1),
        Some(BookmarkDockPart::Row(0))
    );
    right_click(&mut app, at);
    assert!(app.overlays.context_menu.is_none());

    app.on_wheel_event(
        winit::event::MouseScrollDelta::LineDelta(0.0, -1.0),
        winit::event::TouchPhase::Moved,
    );
    paint(&mut app);
    assert!(app.docked_bookmark_shown());
    assert_eq!(app.focus, Focus::BookmarkDock);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 面板里左边是列表，右边是选中书签周围的几行代码（与「搜索」标签一致）。
#[test]
fn the_bookmark_panel_shows_the_lines_around_the_selected_one() {
    let (mut app, dir) = app_with_bookmarks("bookmark-dock-preview");
    dock(&mut app);
    let parts = app.bookmark_dock_parts().unwrap();
    assert!(parts.preview.w > 0.0, "右边应有预览区");
    assert!(
        parts.list.list.w < app.layout.terminal.w,
        "列表不再占满整个面板"
    );
    assert!(parts.preview.x > parts.list.list.x);

    // 选中第一条（第 1 行）：预览给出它周围的几行，选中的一行就在里面。
    app.bookmark_dock_select(0);
    paint(&mut app);
    let (at, first, lines, _state) = app.bookmark_dock_context().expect("应有预览");
    assert_eq!(at, 1);
    assert!(first <= at);
    assert!(
        lines
            .get(at - first)
            .is_some_and(|text| text.contains("load_config")),
        "预览中应有书签所在的这一行：{lines:?}"
    );

    // 换到第二条（第 3 行）：预览跟着换。
    app.bookmark_dock_select(1);
    paint(&mut app);
    let (at, first, lines, _state) = app.bookmark_dock_context().unwrap();
    assert_eq!(at, 3);
    assert!(lines.get(at - first).is_some_and(|text| text.trim() == "}"));
    let _ = std::fs::remove_dir_all(&dir);
}
