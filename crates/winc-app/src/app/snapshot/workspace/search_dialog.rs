//! 在文件中查找的对话框和底部面板「搜索」标签的测试：搜索、选择、打开、移动和改变大小、
//! 按设置打开、放进底部面板、文件掩码和范围、预览的缓存、结果列表的滚动条。

use super::*;
use crate::keymap::Context;

#[test]
fn committing_composition_searches_the_dialog_sidebar_and_find_bar() {
    use winit::event::Ime;

    let dir = search_folder("search-ime");
    let file = dir.join("src/chinese.txt");
    std::fs::write(&file, "中文\n").unwrap();
    let mut app = app_with(&file, false);
    // 光标放在空的末行，打开搜索时不以光标处的词作为初始查询。
    app.run(winc_editor::Command::DocEnd { extend: false });
    paint(&mut app);

    app.open_search_dialog();
    assert_eq!(app.focus, Focus::SearchDialog);
    app.on_ime(Ime::Preedit("zhong".into(), None));
    assert!(app.search_dialog.query.text().is_empty());
    assert!(app.search_dialog.due.is_none());
    app.on_ime(Ime::Preedit(String::new(), None));
    app.on_ime(Ime::Commit("中".into()));
    assert_eq!(app.search_dialog.query.text(), "中");
    let due = app.search_dialog.due.expect("提交文字后应安排搜索");
    app.poll_search_dialog(due);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(due);
    assert_eq!(app.search_dialog.hits.len(), 1);

    app.close_search_dialog();
    app.open_global_search(false);
    assert_eq!(app.focus, Focus::GlobalQuery);
    app.on_ime(Ime::Preedit("zhong".into(), None));
    assert!(app.panels.global.due.is_none());
    app.on_ime(Ime::Commit("中".into()));
    assert_eq!(app.panels.global.query.text(), "中");
    assert!(app.panels.global.due.is_some());
    app.panels.global.due = Some(Instant::now());
    app.tick();
    finish_search(&mut app);
    assert_eq!(app.panels.global.engine.total(), 1);

    app.open_search(false);
    assert_eq!(app.focus, Focus::Search);
    app.on_ime(Ime::Preedit("zhong".into(), None));
    assert!(app.bars.search.query.is_empty());
    app.on_ime(Ime::Commit("中".into()));
    assert_eq!(app.bars.search.query, "中");
    assert_eq!(app.bars.search.matches(), &[(0, 1)]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 在文件中查找的对话框：搜索、方向键选择、回车打开并选中匹配；拖动空白处移动、拖动边缘改变
/// 大小；点编辑区不关闭，Esc 关闭。
#[test]
fn the_search_dialog_finds_moves_and_stays_open() {
    let dir = search_folder("search-dialog");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    let search = |app: &mut App, text: &str| {
        app.search_dialog.query.set_text(text);
        app.search_dialog_changed(true);
        app.search_dialog.engine.wait();
        app.poll_search_dialog(Instant::now());
        paint(app);
        app.search_dialog.hits.len()
    };

    app.open_search_dialog();
    assert!(app.search_dialog.open);
    assert_eq!(app.focus, Focus::SearchDialog);
    assert_eq!(app.key_context(), Context::Panel);
    assert!(search(&mut app, "load_config") >= 2);
    app.toggle_search_dialog_option(crate::layout::PanelButton::Regex);
    assert!(search(&mut app, "load_conf.g") >= 2);
    app.toggle_search_dialog_option(crate::layout::PanelButton::Regex);
    assert_eq!(search(&mut app, "load_conf.g"), 0);
    assert!(search(&mut app, "load_config") >= 2);

    // 拖动标题行的空白处移动；拖动右下角改变大小，不小于最小大小。
    let parts = app.search_dialog_parts();
    let (x, y) = (parts.header.x + 300.0, parts.header.y + 14.0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x - 40.0, y + 30.0);
    app.on_mouse_up(MouseButton::Left);
    let moved = app.search_dialog_rect();
    assert_eq!(
        (moved.x, moved.y),
        (parts.card.x - 40.0, parts.card.y + 30.0)
    );
    let corner = (moved.right() - 2.0, moved.bottom() - 2.0);
    app.on_mouse_move(corner.0, corner.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(corner.0 - 2000.0, corner.1 - 2000.0);
    app.on_mouse_up(MouseButton::Left);
    let small = app.search_dialog_rect();
    assert_eq!((small.x, small.y), (moved.x, moved.y));
    assert!(small.w >= 480.0 && small.h >= 360.0 && small.w < moved.w);

    // 点对话框以外的编辑区：焦点离开，对话框不关闭。
    let editor = app.layout.editor;
    super::click(&mut app, (editor.right() - 20.0, editor.bottom() - 20.0));
    assert!(app.search_dialog.open);
    assert_ne!(app.focus, Focus::SearchDialog);

    // 再打开：沿用位置；回车打开选中的一处并选中匹配，对话框关闭。
    app.open_search_dialog();
    assert_eq!(app.search_dialog_rect(), small);
    app.search_dialog_select(1);
    app.search_dialog_accept();
    paint(&mut app);
    paint(&mut app);
    assert!(!app.search_dialog.open);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.selection.head.abs_diff(doc.selection.anchor),
        "load_config".len()
    );

    // Esc 关闭。
    app.open_search_dialog();
    app.close_search_dialog();
    assert!(!app.search_dialog.open);
    assert_eq!(app.focus, Focus::Editor);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 放进面板的书签与查找结果各占一个标签：切换时各自的列表和选中项留着，书签标签不在前面时增删
/// 的书签在切回来时列出；再放进书签时换掉原来的书签标签；关闭正在看的标签时显示余下的一个。
/// 结果标签上没有终端的按钮。
#[test]
fn pinned_lists_take_their_own_tabs() {
    use crate::app::editor::definition::PlacesKind::Bookmarks;
    use crate::app::terminal::HeaderHit;
    use crate::keymap::Action;

    let dir = search_folder("search-pins");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("load_config");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    app.dock_search_results();
    let count = app.search_dialog.hits.len();
    app.search_dialog_select(1);

    app.run_action(Action::ToggleBookmark);
    app.run_action(Action::ListBookmarks);
    app.pin_places();
    paint(&mut app);
    assert_eq!(app.result_tabs(), [None, Some(Bookmarks)]);
    assert!(app.docked_search_shown());
    assert_eq!(app.search_dialog.hits.len(), 1);

    let tab = |app: &App, tab| {
        let hit = app
            .hits
            .terminal
            .iter()
            .find(|(_, h)| *h == HeaderHit::AuxTab(crate::app::AuxTab::Result(tab)));
        let rect = hit.unwrap().0;
        (rect.x + 8.0, rect.y + rect.h / 2.0)
    };
    let at = tab(&app, None);
    click(&mut app, at);
    assert_eq!(app.search_dialog.pinned, None);
    assert_eq!(
        (app.search_dialog.hits.len(), app.search_dialog.selected),
        (count, 1)
    );

    app.focus = Focus::Editor;
    app.run(winc_editor::Command::DocEnd { extend: false });
    app.run_action(Action::ToggleBookmark);
    paint(&mut app);
    let at = tab(&app, Some(Bookmarks));
    click(&mut app, at);
    assert_eq!(app.search_dialog.pinned, Some(Bookmarks));
    assert_eq!(app.search_dialog.hits.len(), 2);

    app.run_action(Action::ListBookmarks);
    app.pin_places();
    assert_eq!(app.result_tabs(), [None, Some(Bookmarks)]);

    app.close_result_tab(Some(Bookmarks));
    assert!(app.docked_search_shown());
    assert_eq!(app.search_dialog.pinned, None);
    assert_eq!(app.search_dialog.hits.len(), count);

    paint(&mut app);
    let hits: Vec<HeaderHit> = app.hits.terminal.iter().map(|&(_, hit)| hit).collect();
    assert!(hits.contains(&HeaderHit::SearchDialog));
    assert!(!hits.contains(&HeaderHit::New) && !hits.contains(&HeaderHit::Split));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 辅助栏的布局随目录的现场保存：换目录再回来，各辅助标签回到原来的一侧，各面板显示的标签、
/// 展开状态和大小都恢复；「搜索」标签显示时按记下的查询重新搜索，书签按文档的书签列出。
#[test]
fn the_aux_panel_layout_returns_with_the_folder() {
    use crate::app::AuxTab::{Outline, Result};
    use crate::app::editor::definition::PlacesKind::Bookmarks;
    use crate::keymap::Action;

    let dir = search_folder("aux-session");
    let other = sample_folder("aux-session-other");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    paint(&mut app);
    app.set_outline_position(winc_config::OutlinePosition::Right);
    app.open_search_dialog();
    app.search_dialog.query.set_text("load_config");
    app.search_dialog.case_sensitive = true;
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    app.dock_search_results();
    let count = app.search_dialog.hits.len();
    app.run_action(Action::ToggleBookmark);
    app.run_action(Action::ListBookmarks);
    app.pin_places();
    app.move_aux_tab(Result(Some(Bookmarks)), true);
    app.move_aux_tab(Result(None), false);
    app.show_aux_tab(Outline);
    app.show_aux_tab(Result(None));
    (app.terminal.height, app.terminal.width) = (222.0, 333.0);
    let layout = |app: &App| {
        let (bottom, right) = (app.side_dock(false), app.side_dock(true));
        let open = |dock| app.terminal.dock(dock).open;
        (
            [app.aux_tabs_in(bottom), app.aux_tabs_in(right)],
            [app.shown_aux_tab_in(bottom), app.shown_aux_tab_in(right)],
            [open(bottom), open(right)],
            (app.terminal.height, app.terminal.width),
        )
    };
    let before = layout(&app);
    assert_eq!(
        before.0,
        [vec![Result(None)], vec![Outline, Result(Some(Bookmarks))]]
    );
    assert_eq!(before.1, [Some(Result(None)), Some(Outline)]);

    app.open_path(&other);
    assert!(app.result_tabs().is_empty());
    (app.terminal.height, app.terminal.width) = (0.0, 0.0);
    app.open_path(&root);
    assert_eq!(layout(&app), before);
    let d = &app.search_dialog;
    assert_eq!((d.query.text(), d.case_sensitive), ("load_config", true));

    // 显示着的「搜索」标签在下一次唤醒时重新搜索；书签标签显示时列出文档中的书签。
    app.poll_search_dialog(Instant::now());
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    assert_eq!(app.search_dialog.hits.len(), count);
    app.show_aux_tab(Result(Some(Bookmarks)));
    assert_eq!(app.search_dialog.hits.len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&other).unwrap();
}

/// 「在底部显示」把结果放进底部面板的「搜索」标签：对话框关闭，结果和选中项留着；方向键选择、
/// 回车打开，结果仍在；关闭标签后面板里没有终端时一起收起。
#[test]
fn search_results_move_to_the_bottom_panel() {
    let dir = search_folder("search-dock");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("load_config");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    paint(&mut app);
    let count = app.search_dialog.hits.len();
    assert!(count >= 2);

    app.dock_search_results();
    paint(&mut app);
    assert!(!app.search_dialog.open);
    assert!(app.docked_search_shown() && app.terminal.primary.open);
    assert_eq!(app.focus, Focus::SearchDock);
    assert_eq!(app.search_dialog.hits.len(), count);
    let dock = app.docked_parts().unwrap();
    let row = dock.list.row(1, app.search_dialog.scroll);
    assert_eq!(
        app.docked_part_at(row.x + 40.0, row.y + 4.0),
        Some(crate::app::workspace::search_dialog::DialogPart::Row(1))
    );

    // 选中第二条并打开：文件打开、匹配选中，结果仍在面板里。
    app.search_dialog_select(1);
    app.search_dialog_accept();
    paint(&mut app);
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.selection.head.abs_diff(doc.selection.anchor),
        "load_config".len()
    );
    assert!(app.docked_search_shown());

    // 「在对话框中打开」：查询不变，选中的一行在对话框的列表中可见。
    use crate::app::workspace::search_dialog::DialogPart;
    app.search_dialog.scroll = 500.0;
    app.open_search_dialog_with(None);
    assert!(app.search_dialog.open);
    assert_eq!(app.search_dialog.query.text(), "load_config");
    let list = app.search_dialog_parts().list;
    let row = list.row(app.search_dialog.selected, app.search_dialog.scroll);
    assert!(row.y >= list.list.y && row.bottom() <= list.list.bottom());
    app.close_search_dialog();

    // 面板标题栏上有「在对话框中打开」；标签里的查询框可以直接改查询、重新搜索。
    paint(&mut app);
    let reopen = crate::app::terminal::HeaderHit::SearchDialog;
    assert!(app.hits.terminal.iter().any(|(_, h)| *h == reopen));
    let field = app.docked_parts().unwrap().query;
    app.press_docked_search(DialogPart::Query, field.x + 4.0, field.y + 4.0);
    assert!(app.docked_query_focused());
    app.edit_field(|f| {
        f.select_all();
        f.insert("struct Config")
    });
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    assert_eq!(app.search_dialog.hits.len(), 1);
    assert!(app.docked_search_shown() && !app.search_dialog.open);

    // 收起底部面板或关闭「搜索」标签时，焦点从标签里的查询回到编辑区。
    app.set_terminal_open(false);
    assert_eq!(app.focus, Focus::Editor);
    app.set_terminal_open(true);
    paint(&mut app);
    let field = app.docked_parts().unwrap().query;
    app.press_docked_search(DialogPart::Query, field.x + 4.0, field.y + 4.0);
    assert!(app.docked_query_focused());
    app.close_result_tab(None);
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.search_dialog.docked);
    assert!(!app.terminal.primary.open);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 对话框的文件掩码和范围：显示文件掩码时只搜索匹配的文件；「目录」只搜索当前文件所在的目录。
#[test]
fn the_search_dialog_filters_by_mask_and_directory() {
    use crate::app::workspace::search_dialog::DialogPart;
    let dir = search_folder("search-dialog-scope");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    paint(&mut app);
    let files = |app: &mut App| {
        app.search_dialog.engine.wait();
        app.poll_search_dialog(Instant::now());
        let mut names: Vec<String> = (app.search_dialog.engine.results.iter())
            .map(|f| f.relative.clone())
            .collect();
        names.sort();
        names
    };
    app.open_search_dialog();
    app.search_dialog.query.set_text("config");
    app.search_dialog_changed(true);
    assert!(files(&mut app).iter().any(|n| n.ends_with("Cargo.toml")));

    // 文件掩码：只搜索 `*.toml`；隐藏后恢复。
    app.search_dialog.mask.set_text("*.toml");
    app.press_search_dialog(DialogPart::MaskToggle, 0.0, 0.0);
    assert_eq!(files(&mut app), ["Cargo.toml"]);
    app.press_search_dialog(DialogPart::MaskToggle, 0.0, 0.0);
    assert!(files(&mut app).len() > 1);

    // 目录：只搜索 src，不再有 Cargo.toml。
    app.press_search_dialog(DialogPart::Scope(1), 0.0, 0.0);
    assert!(app.search_dialog.in_dir);
    let names = files(&mut app);
    assert!(
        !names.is_empty() && names.iter().all(|n| !n.ends_with("Cargo.toml")),
        "{names:?}"
    );
    app.press_search_dialog(DialogPart::Scope(0), 0.0, 0.0);
    assert!(files(&mut app).iter().any(|n| n.ends_with("Cargo.toml")));

    // 在文件掩码中输入时点范围，焦点留在文件掩码中。
    app.press_search_dialog(DialogPart::MaskToggle, 0.0, 0.0);
    assert_eq!(app.focus, Focus::SearchMask);
    app.press_search_dialog(DialogPart::Scope(1), 0.0, 0.0);
    assert_eq!(app.focus, Focus::SearchMask);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 比预览区短的文件读一次后留在缓存里，重绘时不再读盘。
#[test]
fn a_short_file_preview_is_read_once() {
    let dir = search_folder("search-dialog-cache");
    std::fs::write(dir.join("src/tiny.rs"), "fn tiny_marker() {}\n").unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("tiny_marker");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    let first = app.search_dialog_context().unwrap();
    assert_eq!(first.2, ["fn tiny_marker() {}"]);
    // 文件删掉后仍从缓存取到同样的几行。
    std::fs::remove_file(dir.join("src/tiny.rs")).unwrap();
    assert_eq!(app.search_dialog_context(), Some(first));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 预览的代码可以横向滚动（#843）：匹配在长行的右端时先露出匹配；横向滚轮（鼠标滚轮按住
/// `Shift`）在代码上滚动代码，不超出最长的一行；换了选中处后恢复为露出匹配。
#[test]
fn the_preview_scrolls_sideways_to_long_lines() {
    use winit::event::{MouseScrollDelta, TouchPhase};

    let dir = search_folder("search-preview-wide");
    let wide = format!(
        "let {} = far_marker;\nlet near_marker = 1;\n",
        "x".repeat(300)
    );
    std::fs::write(dir.join("src/wide.rs"), wide).unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("_marker");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    paint(&mut app);
    let preview = |app: &App| app.hits.search_preview.unwrap();
    let far = preview(&app);
    assert!(far.scroll > 0.0 && far.max >= far.scroll, "{far:?}");

    let at = (far.area.x + far.area.w / 2.0, far.area.y + 10.0);
    app.on_mouse_move(at.0, at.1);
    app.on_wheel_event(
        MouseScrollDelta::PixelDelta((400.0, 0.0).into()),
        TouchPhase::Moved,
    );
    paint(&mut app);
    assert!(preview(&app).scroll < far.scroll);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -100.0), TouchPhase::Moved);
    paint(&mut app);
    assert_eq!(preview(&app).scroll, far.max);
    assert_eq!(app.search_dialog.scroll, 0.0, "横向滚动滚到了列表");

    app.search_dialog_select(1);
    paint(&mut app);
    assert_eq!(app.search_dialog.preview_x, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 换了查询而新的结果还没到时，列表留着上一次的结果（淡色），新的结果到了再换上并回到第一条。
#[test]
fn old_results_stay_until_new_ones_arrive() {
    let dir = search_folder("search-dialog-stale");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("config");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    let before = app.search_dialog.hits.len();
    assert!(before > 1);
    app.search_dialog_select(1);

    app.search_dialog.query.set_text("load_config");
    app.search_dialog_changed(true);
    assert!(app.search_dialog.stale);
    assert_eq!(app.search_dialog.hits.len(), before);
    // 这时回车不打开上一次的结果。
    let opened = app.editor.documents.len();
    app.search_dialog_accept();
    assert!(app.search_dialog.open);
    assert_eq!(app.editor.documents.len(), opened);

    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    assert!(!app.search_dialog.stale);
    assert!(app.search_dialog.hits.len() < before);
    assert_eq!(app.search_dialog.selected, 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 回归：开着在文件中查找的对话框时打开设置，鼠标在两者重叠处滚动：滚的是上面的设置，不是下面
/// 的对话框。
#[test]
fn the_wheel_scrolls_settings_over_the_search_dialog() {
    use winit::event::{MouseScrollDelta, TouchPhase};

    let dir = search_folder("dialog-under-settings");
    for i in 0..40 {
        std::fs::write(dir.join(format!("src/f{i}.rs")), "let config = 1;\n").unwrap();
    }
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("config");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    paint(&mut app);
    let list = app.search_dialog_parts().list.list;
    let at = (list.x + list.w / 2.0, list.y + list.h / 2.0);
    // 先确认这里滚得动对话框。
    app.on_mouse_move(at.0, at.1);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -1.0), TouchPhase::Moved);
    assert!(app.search_dialog.scroll > 0.0);
    app.search_dialog.scroll = 0.0;

    app.open_settings();
    paint(&mut app);
    assert!(
        app.settings_layout().body.contains(at.0, at.1),
        "设置盖在对话框上"
    );
    app.on_mouse_move(at.0, at.1);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -1.0), TouchPhase::Moved);
    assert_eq!(app.search_dialog.scroll, 0.0, "滚到了下面的对话框");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 结果超出列表时拖动滚动条的滑块滚动结果，选中项不变，对话框不关闭。
#[test]
fn the_search_results_scrollbar_scrolls_without_choosing() {
    let dir = search_folder("search-dialog-scrollbar");
    std::fs::write(dir.join("src/many.rs"), "let needle = 1;\n".repeat(200)).unwrap();
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("needle");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    paint(&mut app);

    let (list, _, content) = app.search_results_extent().unwrap();
    let thumb = scrollbar_thumb(list, 0.0, content).expect("结果多于一屏");
    let x = thumb.x + thumb.w / 2.0;
    app.on_mouse_move(x, thumb.y + 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, thumb.y + 2.0 + list.h / 4.0);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.search_dialog.open);
    assert!(app.search_dialog.scroll > 0.0);
    assert_eq!(app.search_dialog.selected, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 在文件中查找的对话框里搜 `load_config`，等结果列出来。
fn search_dialog_with_results(name: &str) -> (App, std::path::PathBuf) {
    let dir = search_folder(name);
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("load_config");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    paint(&mut app);
    (app, dir)
}

/// 回归：在文件中查找的对话框盖在编辑区上，在它上面右键不弹出编辑区的菜单，光标不动。
#[test]
fn right_clicks_on_the_search_dialog_reach_no_menu() {
    let (mut app, dir) = search_dialog_with_results("search-dialog-menu");
    let list = app.search_dialog_parts().list.list;
    let at = (list.x + list.w / 2.0, list.y + list.h / 2.0);
    assert!(app.layout.editor.contains(at.0, at.1), "对话框盖在编辑区上");
    let caret = app.editor.active().unwrap().selection;
    right_click(&mut app, at);
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(app.editor.active().unwrap().selection, caret);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：底部面板的「搜索」标签盖在终端上，在它上面右键不弹出终端的菜单。
#[cfg(unix)]
#[test]
fn right_clicks_on_the_search_tab_reach_no_menu() {
    let (mut app, dir) = search_dialog_with_results("search-tab-menu");
    let _term = super::super::terminal::show_terminal(&mut app, "$ ");
    app.dock_search_results();
    paint(&mut app);
    assert!(app.docked_search_shown());
    let row = app
        .docked_parts()
        .unwrap()
        .list
        .row(0, app.search_dialog.scroll);
    let at = (row.x + 40.0, row.y + 4.0);
    assert!(
        app.layout.terminal.contains(at.0, at.1),
        "「搜索」标签盖在终端上"
    );
    right_click(&mut app, at);
    assert!(app.overlays.context_menu.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Vim 模式中对话框按 `Esc` 进入普通模式：字母键在结果中移动而不输入查询，`i` 回到输入；普通
/// 模式中再按 `Esc` 才关闭，关掉 Vim 模式也回到输入。底部面板的结果同样用 `j` `k` 移动。
#[test]
fn the_search_dialog_has_a_vim_normal_mode() {
    use winit::keyboard::Key;
    let (mut app, dir) = search_dialog_with_results("search-vim");
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    let press = |app: &mut App, typed: &str| {
        let base = typed.to_lowercase();
        app.vim_list_key(&Key::Character(typed.into()), &base)
    };
    let last = app.search_dialog.hits.len() - 1;
    assert!(last > 0);

    app.search_dialog_escape();
    assert!(app.search_dialog.open && app.search_dialog.vim_normal);
    assert!(!app.takes_text());
    for (typed, selected) in [("j", 1), ("g", 1), ("g", 0), ("G", last), ("x", last)] {
        assert!(press(&mut app, typed), "{typed}");
        assert_eq!(app.search_dialog.selected, selected, "{typed}");
    }
    assert_eq!(app.search_dialog.query.text(), "load_config");

    assert!(press(&mut app, "i"));
    assert!(!app.search_dialog.vim_normal && app.takes_text());
    assert!(!press(&mut app, "j"));
    app.search_dialog_escape();
    app.search_dialog_escape();
    assert!(!app.search_dialog.open);

    // 普通模式中关掉 Vim 模式：回到输入。
    app.open_search_dialog();
    app.search_dialog_escape();
    app.config.vim_enabled = Some(false);
    app.vim_apply_config();
    assert!(app.takes_text());
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();

    app.focus = Focus::SearchDock;
    app.search_dialog.selected = 0;
    assert!(press(&mut app, "j"));
    assert_eq!(app.search_dialog.selected, 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
