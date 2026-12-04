//! 在文件中查找的对话框和底部面板「搜索」标签的测试：搜索、选择、打开、移动和改变大小、
//! 按设置打开、放进底部面板、文件掩码和范围、预览的缓存。

use super::*;
use crate::keymap::Context;
use crate::layout::ResultList;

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
    app.search_dialog_select(ResultList::SearchDialog, 1);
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
    app.search_dialog_select(ResultList::SearchDock, 1);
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
    let scroll = app
        .search_results_geometry(ResultList::SearchDialog)
        .unwrap()
        .scroll;
    let row = list.row(app.search_dialog.selected, scroll);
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
    app.close_docked_search();
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.search_dialog.docked);
    assert!(!app.terminal.primary.open);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 对话框和底部标签同时显示时，两边的滑块各按自己的列表高度拖动，共用结果和选中项。
#[test]
fn the_search_results_scrollbars_drag_in_both_views() {
    use crate::layout::Scrollbar;

    let dir = search_folder("search-results-scrollbars");
    std::fs::write(
        dir.join("src/matches.rs"),
        "let unique_scroll_marker = 1;\n".repeat(29),
    )
    .unwrap();
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    app.open_search_dialog();
    app.search_dialog.query.set_text("unique_scroll_marker");
    app.search_dialog_changed(true);
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());
    app.dock_search_results();
    app.terminal.height = 144.0;
    app.relayout();
    app.search_dialog.frame = Some(Rect::new(20.0, 24.0, 500.0, 560.0));
    app.open_search_dialog_with(None);
    paint(&mut app);

    let selected = app.search_dialog.selected;
    let dialog = app
        .search_results_geometry(ResultList::SearchDialog)
        .unwrap();
    let dock = app.search_results_geometry(ResultList::SearchDock).unwrap();
    assert_eq!(app.search_dialog.hits.len(), 29);
    assert_eq!(
        (dialog.list.y, dialog.list.h, dock.list.h),
        (120.0, 216.0, 48.0)
    );
    assert!(
        app.search_dialog_page(ResultList::SearchDialog)
            > app.search_dialog_page(ResultList::SearchDock)
    );

    for (list, other) in [
        (ResultList::SearchDialog, ResultList::SearchDock),
        (ResultList::SearchDock, ResultList::SearchDialog),
    ] {
        let geometry = app.search_results_geometry(list).unwrap();
        app.set_search_results_scroll(geometry, 0.0);
        paint(&mut app);
        let geometry = app.search_results_geometry(list).unwrap();
        let thumb = geometry.thumb().unwrap();
        let x = thumb.x + thumb.w / 2.0;
        let y = thumb.y + thumb.h / 2.0;
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        assert!(
            matches!(app.pointer.drag, Drag::Scrollbar { bar: Scrollbar::Results(held), .. } if held == list)
        );
        app.on_mouse_move(x, geometry.list.bottom() - 1.0);
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(app.search_dialog.scroll, geometry.max_scroll());
        assert_eq!(app.search_dialog.selected, selected);

        let other = app.search_results_geometry(other).unwrap();
        assert_eq!(
            other.scroll,
            app.search_dialog.scroll.min(other.max_scroll())
        );
    }

    // 底部列表在自己的末尾。选中最后一行时保持该行可见，使用底部的高度而不是对话框的高度。
    let last = app.search_dialog.hits.len() - 1;
    click(&mut app, (dock.list.x + 32.0, dock.list.bottom() - 8.0));
    assert_eq!(app.focus, Focus::SearchDock);
    assert_eq!(app.search_dialog.selected, last);
    assert_eq!(app.search_dialog.scroll, dock.max_scroll());

    // 对话框的滑块高度带小数。原位按住不能因反算误差把底部列表拉回对话框的末尾。
    let dialog = app
        .search_results_geometry(ResultList::SearchDialog)
        .unwrap();
    let thumb = dialog.thumb().unwrap();
    assert_eq!(dialog.scroll, dialog.max_scroll());
    assert_ne!(thumb.h.fract(), 0.0);
    let x = thumb.x + thumb.w / 2.0;
    let y = (thumb.y + thumb.h / 2.0).round();
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Scrollbar {
            bar: Scrollbar::Results(ResultList::SearchDialog),
            ..
        }
    ));
    assert_eq!(app.search_dialog.scroll, dock.max_scroll());
    app.on_mouse_move(x, y);
    assert_eq!(app.search_dialog.scroll, dock.max_scroll());
    app.on_mouse_move(x, y - 20.0);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.search_dialog.scroll < dialog.max_scroll());

    // 底部面板压到最矮时没有可拖的滑块；再留出一整行就能用短滑块拖到两端。
    app.close_search_dialog();
    app.terminal.height = crate::app::terminal::MIN_HEIGHT;
    app.relayout();
    paint(&mut app);
    let compact = app.search_results_geometry(ResultList::SearchDock).unwrap();
    assert!(compact.max_scroll() > 0.0);
    assert!(compact.thumb().is_none());
    let x = compact.list.right() - 4.0;
    let y = compact.list.y + compact.list.h / 2.0;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(!matches!(app.pointer.drag, Drag::Scrollbar { .. }));
    app.on_mouse_up(MouseButton::Left);

    app.terminal.height += crate::app::PICKER_ROW / 2.0;
    app.relayout();
    paint(&mut app);
    let compact = app.search_results_geometry(ResultList::SearchDock).unwrap();
    let thumb = compact.thumb().unwrap();
    let x = thumb.x + thumb.w / 2.0;
    app.on_mouse_move(x, thumb.y + thumb.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Scrollbar {
            bar: Scrollbar::Results(ResultList::SearchDock),
            ..
        }
    ));
    app.on_mouse_move(x, compact.list.y);
    assert_eq!(app.search_dialog.scroll, 0.0);
    app.on_mouse_move(x, compact.list.bottom() - 1.0);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.search_dialog.scroll, compact.max_scroll());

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

    app.search_dialog_select(ResultList::SearchDialog, 1);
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
    app.search_dialog_select(ResultList::SearchDialog, 1);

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
