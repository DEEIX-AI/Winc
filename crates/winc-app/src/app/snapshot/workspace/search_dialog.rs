//! 在文件中查找的对话框和底部面板「搜索」标签的测试：搜索、选择、打开、移动和改变大小、
//! 按设置打开、放进底部面板、文件掩码和范围、预览的缓存。

use super::*;
use crate::app::snapshot::editor::navigation::press;
use crate::app::terminal::{Dock, HeaderHit, TermTab};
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
    app.close_docked_search();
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

fn open_test_terminal(app: &mut App, right: bool) {
    app.config.terminal_enabled = Some(true);
    app.config.terminal_right = Some(right);
    app.terminal.primary.open = true;
    app.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
    app.relayout();
    add_test_terminal_tab(app, 1);
    app.focus = Focus::Terminal;
}

fn add_test_terminal_tab(app: &mut App, id: u16) {
    let tab = TermTab::new(id, app.terminal_size());
    app.terminal.tabs.push(tab);
    app.terminal.active = app.terminal.tabs.len() - 1;
}

fn two_docks_with_search(right: bool) -> App {
    let mut app = blank_app(false);
    open_test_terminal(&mut app, right);
    add_test_terminal_tab(&mut app, 2);
    app.move_terminal_to_other_dock();
    app.dock_search_results();
    paint(&mut app);
    app
}

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn terminal_header(app: &App, dock: Dock, hit: HeaderHit) -> Rect {
    app.terminal
        .dock_groups(dock)
        .flat_map(|group| &app.hits.terminal_groups[group])
        .find_map(|&(rect, cell)| (cell == hit).then_some(rect))
        .unwrap()
}

fn click_terminal_header(app: &mut App, dock: Dock, hit: HeaderHit) {
    let at = center(terminal_header(app, dock, hit));
    click(app, at);
}

fn click_docked_query(app: &mut App) {
    let query = app.docked_parts().unwrap().query;
    click(app, center(query));
}

fn drag_to_maximize(app: &mut App) {
    let (x, y) = center(app.layout.terminal_divider);
    let column = app.layout.column;
    let end = if app.dock_right(Dock::Primary) {
        (column.x + 1.0, y)
    } else {
        (x, column.y + 1.0)
    };
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(end.0, end.1);
    app.on_mouse_up(MouseButton::Left);
}

fn press_to_maximize(app: &mut App) {
    use crate::keymap::{KeyCode, Preset};
    crate::keymap::install(Preset::Idea, &Default::default());
    assert!(press(app, &["cmd", "shift"], KeyCode::Char('\'')));
}

const PANEL_POSITIONS: [(bool, &str); 2] = [(false, "bottom"), (true, "right")];
type PanelMaximizer = (&'static str, fn(&mut App), Focus);
const PANEL_MAXIMIZERS: [PanelMaximizer; 3] = [
    ("drag", drag_to_maximize, Focus::SearchDock),
    (
        "button",
        |app| click_terminal_header(app, Dock::Primary, HeaderHit::Maximize),
        Focus::SearchDialog,
    ),
    ("shortcut", press_to_maximize, Focus::SearchDock),
];

#[test]
fn maximizing_preserves_search_results_and_focus() {
    let escape_to_editor = |app: &mut App| {
        // 若还原动画停在第一帧，Esc 也要立即把编辑区让出来。
        app.terminal.frozen = Some(Duration::ZERO);
        app.escape_file_search();
        assert_eq!(app.focus, Focus::Editor);
        assert!(app.layout.editor.w > 0.0 && app.layout.editor.h > 0.0);
        assert!(app.docked_search_shown() && !app.terminal.primary.maximized);
        app.terminal.frozen = None;
    };
    for (right, position) in PANEL_POSITIONS {
        let (mut app, dir) =
            search_dialog_with_results(&format!("search-dock-maximize-{position}"));
        open_test_terminal(&mut app, right);
        app.dock_search_results();
        let count = app.search_dialog.hits.len();
        assert!(count > 1);
        app.search_dialog_select(1);

        for (path, maximize, focus) in PANEL_MAXIMIZERS {
            app.show_docked_search();
            paint(&mut app);
            if focus == Focus::SearchDialog {
                click_docked_query(&mut app);
            }
            maximize(&mut app);
            assert_eq!(app.layout.terminal, app.layout.column, "{position} {path}");
            assert!(app.docked_search_shown(), "{position} {path}");
            assert_eq!(app.focus, focus, "{position} {path}");
            assert_eq!(app.search_dialog.hits.len(), count);
            assert_eq!(app.search_dialog.selected, 1);
            escape_to_editor(&mut app);
        }

        app.set_terminal_open(false);
        press_to_maximize(&mut app);
        assert!(app.terminal.primary.maximized && app.docked_search_shown());
        app.open_search_dialog_with(None);
        assert!(app.search_dialog.open);
        escape_to_editor(&mut app);
        assert!(!app.search_dialog.open);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn maximizing_preserves_the_current_terminal_and_its_find_focus() {
    for (right, position) in PANEL_POSITIONS {
        let mut app = blank_app(false);
        open_test_terminal(&mut app, right);
        add_test_terminal_tab(&mut app, 2);
        app.open_terminal_find();
        for (path, maximize, _) in PANEL_MAXIMIZERS {
            paint(&mut app);
            maximize(&mut app);
            assert!(app.terminal.primary.maximized, "{position} {path}");
            assert_eq!(app.terminal.tab().unwrap().id, 2);
            assert_eq!(app.focus, Focus::TerminalFind);
            assert!(app.terminal_find_bar().is_some());
            app.set_terminal_maximized(Dock::Primary, false);
        }
    }
}

#[test]
fn maximizing_search_keeps_the_sidebar_gap_at_the_window_background_color() {
    for (right, position) in PANEL_POSITIONS {
        let mut app = blank_app(false);
        app.panels.sidebar.visible = true;
        app.config.terminal_right = Some(right);
        app.editor.new_untitled();
        app.dock_search_results();
        paint(&mut app);

        app.tabs.scroll = 0.0;
        app.set_terminal_maximized(Dock::Primary, true);
        paint(&mut app);
        assert_eq!(app.layout.tabs.w, 0.0);
        assert!(app.tabs.max_scroll() > app.tabs.scroll);
        let x = (app.layout.sidebar.right() + app.layout.terminal.x) / 2.0;
        let y = app.layout.tabs.y + app.layout.tabs.h / 2.0;
        let background = pixel(&app, (x, app.layout.tabs.bottom() + 4.0));
        assert!(near(background, app.palette.frame_bg));
        assert_eq!(pixel(&app, (x, y)), background, "{position}");
    }
}

#[test]
fn panel_tabs_take_clicks_over_the_editor_new_tab_button() {
    for (right, position) in PANEL_POSITIONS {
        for elapsed in [None, Some(Duration::from_millis(180))] {
            let mut app = blank_app(false);
            open_test_terminal(&mut app, right);
            app.dock_search_results();
            paint(&mut app);
            let editor_new_tab = app.tabs.new_tab;

            app.terminal.frozen = elapsed;
            app.set_terminal_maximized(Dock::Primary, true);
            paint(&mut app);
            if elapsed.is_none() {
                assert_eq!(app.tabs.new_tab.w, 0.0);
                assert!(app.tabs.list.is_none());
            }
            let click_overlap = |app: &mut App, hit| {
                let overlap = terminal_header(app, Dock::Primary, hit).intersect(editor_new_tab);
                assert!(overlap.w > 0.0 && overlap.h > 0.0, "{position} {hit:?}");
                click(app, center(overlap));
                assert_eq!(app.editor.tab_count(), 0, "{position} {hit:?}");
            };

            click_docked_query(&mut app);
            click_overlap(&mut app, HeaderHit::SearchTab);
            assert_eq!(app.focus, Focus::SearchDock);

            app.close_docked_search();
            add_test_terminal_tab(&mut app, 2);
            paint(&mut app);
            click_overlap(&mut app, HeaderHit::Tab(0));
            assert_eq!(app.terminal.tab().unwrap().id, 1);
        }
    }
}

#[test]
fn clicking_maximize_in_another_terminal_group_keeps_rename_focus() {
    for (right, _) in PANEL_POSITIONS {
        let mut app = blank_app(false);
        open_test_terminal(&mut app, right);
        add_test_terminal_tab(&mut app, 2);
        app.move_terminal_to_new_group();
        if !right {
            let first = app.terminal.dock_groups(Dock::Primary).next().unwrap();
            app.focus_terminal_group(first);
        }
        let group = app.terminal.group_at;
        app.open_terminal_rename(0);
        paint(&mut app);
        assert!(
            app.hits.terminal_groups[group]
                .iter()
                .all(|(_, hit)| *hit != HeaderHit::Maximize)
        );
        click_terminal_header(&mut app, Dock::Primary, HeaderHit::Maximize);
        assert!(app.terminal.primary.maximized);
        assert_eq!(app.terminal.group_at, group);
        assert_eq!(app.focus, Focus::TerminalRename);
    }
}

#[test]
fn terminal_controls_act_on_their_own_panel_while_search_is_selected() {
    for (right, _) in PANEL_POSITIONS {
        let mut app = two_docks_with_search(right);
        let (x, y) = center(terminal_header(&app, Dock::Other, HeaderHit::Split));
        assert_eq!(app.hover_at(x, y), Hover::TerminalHeader(HeaderHit::Split));
        click_terminal_header(&mut app, Dock::Other, HeaderHit::Tab(0));
        assert!(app.docked_search_shown());
        if !right {
            click_terminal_header(&mut app, Dock::Other, HeaderHit::New);
            assert!(app.docked_search_shown());
        }
        paint(&mut app);

        click_docked_query(&mut app);
        let group = app.terminal.group_at;
        assert_eq!(app.terminal.group_dock(group), Dock::Other);
        let pending = app.terminal.want.len();
        click_terminal_header(&mut app, Dock::Primary, HeaderHit::Split);
        assert_eq!(app.terminal.want.len(), pending);
        assert_eq!(app.terminal.group_at, group);
        assert!(app.docked_query_focused());

        click_terminal_header(&mut app, Dock::Primary, HeaderHit::Maximize);
        assert!(app.terminal.primary.maximized && !app.terminal.other.maximized);
        assert!(app.docked_query_focused());
        paint(&mut app);
        let (x, y) = center(terminal_header(&app, Dock::Primary, HeaderHit::Split));
        assert_eq!(app.hover_at(x, y), Hover::None);
        assert!(!app.over_title_bar(x, y));
        assert!(app.blocks_context_menu(x, y));

        click_terminal_header(&mut app, Dock::Primary, HeaderHit::Tab(0));
        assert!(!app.docked_search_shown());
        assert_eq!(app.terminal.tab().unwrap().id, 1);
        paint(&mut app);
        let (x, y) = center(terminal_header(&app, Dock::Primary, HeaderHit::Split));
        assert_eq!(app.hover_at(x, y), Hover::TerminalHeader(HeaderHit::Split));
    }
}

#[test]
fn clicking_maximize_during_restore_does_not_focus_the_covered_editor_pane() {
    let mut app = blank_app(false);
    app.editor.new_untitled();
    open_test_terminal(&mut app, false);
    assert!(app.run_action(crate::keymap::Action::SplitRight));
    let left = app.panes.rects[0].id;
    app.focus_pane(left);
    app.dock_search_results();
    paint(&mut app);
    click_docked_query(&mut app);
    app.set_terminal_maximized(Dock::Primary, true);

    app.terminal.frozen = Some(Duration::from_millis(60));
    app.set_terminal_maximized(Dock::Primary, false);
    paint(&mut app);
    let (x, y) = center(terminal_header(&app, Dock::Primary, HeaderHit::Maximize));
    assert!(app.panes.rects[1].editor.contains(x, y));
    click(&mut app, (x, y));
    assert!(app.terminal.primary.maximized);
    assert_eq!(app.editor.panes.focused, left);
    assert!(app.docked_query_focused());
}

#[test]
fn maximizing_during_the_other_panels_close_animation_preserves_search() {
    for (right, _) in PANEL_POSITIONS {
        for click_button in [false, true] {
            let mut app = two_docks_with_search(right);
            app.set_terminal_maximized(Dock::Other, true);
            paint(&mut app);
            app.terminal.frozen = Some(Duration::ZERO);
            click_terminal_header(&mut app, Dock::Other, HeaderHit::Hide);
            assert!(!app.terminal.other.open && app.terminal.other.motion.is_some());

            if click_button {
                paint(&mut app);
                click_terminal_header(&mut app, Dock::Other, HeaderHit::Maximize);
                assert!(app.terminal.other.open && app.terminal.other.maximized);
                assert!(!app.terminal.primary.maximized);
                assert_eq!(app.terminal.tab().unwrap().id, 2);
                app.terminal.frozen = None;
                paint(&mut app);
                click_terminal_header(&mut app, Dock::Other, HeaderHit::Maximize);
            } else {
                press_to_maximize(&mut app);
                assert!(app.terminal.primary.maximized && !app.terminal.other.open);
                assert_eq!(app.focus, Focus::SearchDock);
            }
            assert!(app.docked_search_shown());
        }
    }
}

#[test]
fn search_dock_shortcut_works_with_the_terminal_module_disabled() {
    for (right, _) in PANEL_POSITIONS {
        let mut app = blank_app(false);
        app.config.terminal_right = Some(right);
        assert!(!app.terminal_enabled());
        app.dock_search_results();
        paint(&mut app);
        click_docked_query(&mut app);
        for maximized in [true, false] {
            press_to_maximize(&mut app);
            assert_eq!(app.terminal.primary.maximized, maximized);
            assert!(app.docked_query_focused());
            assert!(app.terminal.tabs.is_empty());
        }
    }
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
