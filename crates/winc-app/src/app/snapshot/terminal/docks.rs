//! 两侧终端面板的移动、布局、焦点及现场恢复。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::terminal::{Dock, HeaderHit};
use crate::keymap::Action;
use winc_config::{Session, State};
use winc_pty::protocol::ToHelper;

/// 在默认位置和另一侧各显示一个带名称的仿真终端。
pub(super) fn two_docks(app: &mut App) {
    show_terminal(app, "$ cargo run\r\nListening on 127.0.0.1:3000\r\n");
    add_tab(app, "sh", "$ assistant\r\nReady for input\r\n> ");
    app.terminal.tabs[0].name = "Dev server".into();
    app.terminal.tabs[1].name = "Assistant".into();
    app.move_terminal_to_other_dock();
    paint(app);
}

/// 在指定的逻辑坐标处单击鼠标左键。
fn click_at(app: &mut App, x: f32, y: f32) {
    app.pointer.last_click = None;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
}

/// 删除测试目录，不检查结果：接上的记录脚本在后台启动，可能在目录清空之后才在其中建文件。
fn remove_sample(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// 返回当前终端栏所属的停靠面板。
fn active_dock(app: &App) -> Dock {
    app.terminal.group_dock(app.terminal.group_at)
}

/// 从两种右键菜单移动同一标签，核对会话编号和辅助进程收到的消息。
#[test]
fn terminal_tab_and_body_menus_move_the_same_live_tab_between_docks() {
    let dir = sample_folder("terminal-docks-menu");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    add_tab(&mut app, "sh", "keep\r\n");
    let log = app.attach_recording_helper(&dir);
    paint(&mut app);
    let tab = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Tab(0))
        .unwrap()
        .0;
    for (x, y, right) in [(tab.x + 8.0, tab.y + tab.h / 2.0, true), (0.0, 0.0, false)] {
        let (x, y) = if right {
            (x, y)
        } else {
            let grid = app.terminal_grid();
            (grid.x + 12.0, grid.y + 12.0)
        };
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Right);
        app.on_mouse_up(MouseButton::Right);
        let command = MenuCommand::MoveTerminalToDock(right);
        assert!(
            app.overlays
                .context_menu
                .as_ref()
                .unwrap()
                .entries
                .contains(&MenuEntry::Item(command, true))
        );
        app.run_menu_command(command);
        paint(&mut app);
        assert_eq!(app.terminal.tab().unwrap().id, 1);
        assert_eq!(
            active_dock(&app),
            if right { Dock::Other } else { Dock::Primary }
        );
    }
    assert!(!app.terminal.other.open);
    assert_eq!(app.terminal.tabs.len(), 2);
    assert!(
        app.sent_to_helper(&log)
            .iter()
            .all(|message| !matches!(message, ToHelper::Spawn { .. } | ToHelper::Close { .. }))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 关闭另一侧面板的最后一个标签时保留默认面板。
#[test]
fn closing_the_last_secondary_terminal_keeps_the_default_dock_open() {
    let mut app = blank_app(false);
    two_docks(&mut app);
    app.close_terminal_tab(0);
    assert!(!app.terminal.other.open);
    assert_eq!(app.layout.other_terminal, Rect::default());
    assert!(app.terminal.primary.open);
    assert_eq!(app.terminal.tab().unwrap().id, 1);
}

/// 最大化和收起分别作用于目标面板，并检查恢复后的焦点和标签。
#[test]
fn terminal_focus_maximise_and_collapse_belong_to_the_selected_dock() {
    let mut app = blank_app(false);
    two_docks(&mut app);
    for dock in Dock::ALL {
        let card = app.terminal_dock_card(dock);
        click_at(&mut app, card.x + 30.0, card.y + card.h / 2.0);
        assert_eq!(app.focus, Focus::Terminal);
        assert_eq!(active_dock(&app), dock);
        app.run_action(Action::MaximizeTerminal);
        assert!(app.terminal.dock(dock).maximized);
        assert!(!app.terminal.dock(dock.opposite()).maximized);
        assert_eq!(app.terminal_dock_card(dock), app.layout.column);
        assert_eq!(app.terminal_dock_card(dock.opposite()), Rect::default());
        app.run_action(Action::MaximizeTerminal);
        assert!(app.terminal_dock_card(dock.opposite()).w > 0.0);
        paint(&mut app);
    }
    let hide = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Hide)
        .unwrap()
        .0;
    click_at(&mut app, hide.x + hide.w / 2.0, hide.y + hide.h / 2.0);
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.terminal.other.open && app.terminal.primary.open);
    // 收起后从状态栏上该面板的开关展开。
    paint(&mut app);
    let item = crate::app::StatusItem::OtherTerminal;
    let button = app.hits.status.iter().find(|(_, i)| *i == item).unwrap().0;
    click_at(
        &mut app,
        button.x + button.w / 2.0,
        button.y + button.h / 2.0,
    );
    assert!(app.terminal.other.open);
    assert_eq!(active_dock(&app), Dock::Other);
    assert_eq!(app.focus, Focus::Terminal);
    assert_eq!(app.terminal.tab().unwrap().id, 2);
    assert!(app.run_action(Action::ToggleTerminalPanel));
    assert!(!app.terminal.primary.open && app.terminal.other.open);
    assert_eq!(app.focus, Focus::Terminal);
}

/// 现场往返保存后恢复两个面板的开关、尺寸和标签归属。
#[test]
fn terminal_session_round_trips_a_closed_default_dock_and_an_open_secondary_dock() {
    let dir = sample_folder("terminal-docks-session");
    let mut app = app_with(&dir.join("short.rs"), false);
    two_docks(&mut app);
    app.terminal.height = 291.0;
    app.terminal.width = 407.0;
    app.click_terminal_button();
    app.terminal.tab_mut().unwrap().shell = Some("/bin/sh".into());
    let saved = app.terminal_session_with_tabs(&[]).unwrap();
    let mut state = State::default();
    state.set_session(Session {
        folder: dir.clone(),
        terminal: Some(saved.clone()),
        ..Session::default()
    });
    let state = State::parse(&state.to_json());
    let session = state.session_for(&dir).unwrap().terminal.as_ref().unwrap();
    assert_eq!(session, &saved);
    app.close_all_terminal_tabs();
    app.restore_terminal(session);
    app.terminal.error = None;
    app.attach_recording_helper(&dir);
    app.relayout();
    paint(&mut app);
    assert!(!app.terminal.primary.open && app.terminal.other.open);
    assert_eq!(app.terminal.height, 291.0);
    assert_eq!(app.terminal.width, 407.0);
    for (dock, name) in [(Dock::Primary, "Dev server"), (Dock::Other, "Assistant")] {
        let at = app.terminal.dock_groups(dock).next().unwrap();
        assert_eq!(app.terminal.group_tabs(at)[0].name, name);
    }
    remove_sample(&dir);
}

/// 只用默认面板时，更换默认位置会把面板移到新位置。两侧都在用时终端都留在原处，只是默认面板
/// 换成新位置上的那一个；整个面板换位置的按钮和命令不再提供。
#[test]
fn terminal_position_moves_a_single_dock_and_keeps_two_docks_in_place() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "$ ");
    assert!(app.layout.terminal.y > app.layout.editor.y);
    assert_eq!(app.layout.other_terminal, Rect::default());
    assert!(
        app.terminal_session_with_tabs(&[])
            .unwrap()
            .groups
            .is_empty()
    );
    app.set_terminal_position(true);
    assert!(app.layout.terminal.x > app.layout.editor.right());
    assert_eq!(app.layout.other_terminal, Rect::default());

    add_tab(&mut app, "sh", "$ ");
    app.move_terminal_to_other_dock();
    paint(&mut app);
    let (right, bottom) = (app.layout.terminal, app.layout.other_terminal);
    let position =
        |app: &App| (app.hits.terminal.iter()).any(|(_, hit)| *hit == HeaderHit::Position);
    assert!(!position(&app));
    assert!(!app.action_available(Action::ToggleTerminalPosition));
    let grid = app.terminal_grid();
    app.on_mouse_move(grid.x + 12.0, grid.y + 12.0);
    app.on_mouse_down(MouseButton::Right);
    app.on_mouse_up(MouseButton::Right);
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::MoveTerminalToDock(true), true)));
    assert!(
        !commands
            .iter()
            .any(|(c, _)| *c == MenuCommand::TerminalDock)
    );
    app.overlays.context_menu = None;

    // 设置页改默认位置：两个面板都不动，底部的面板成为默认面板。
    app.set_terminal_position(false);
    assert_eq!(
        (app.layout.terminal, app.layout.other_terminal),
        (bottom, right)
    );
    assert_eq!(app.terminal.tab().unwrap().id, 2);
    assert_eq!(active_dock(&app), Dock::Primary);
    // 配置文件改默认位置同样如此。
    let mut config = app.config.clone();
    config.terminal_right = Some(true);
    app.adopt_config(config);
    assert_eq!(
        (app.layout.terminal, app.layout.other_terminal),
        (right, bottom)
    );
    assert_eq!(active_dock(&app), Dock::Other);
}

/// 现场记下默认面板所在的一侧：恢复时默认位置已经换了边，终端仍回到原来的一侧。
#[test]
fn restored_terminals_stay_on_their_side_after_the_default_position_changes() {
    let dir = sample_folder("terminal-docks-position-restore");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    assert!(app.run_action(Action::MoveTerminalToOtherDock));
    assert!(app.dock_right(active_dock(&app)));
    let saved = app.terminal_session_with_tabs(&[]).unwrap();
    assert_eq!(saved.right, Some(false));
    let mut state = State::default();
    state.set_session(Session {
        folder: dir.clone(),
        terminal: Some(saved),
        ..Session::default()
    });
    let state = State::parse(&state.to_json());
    let session = state.session_for(&dir).unwrap().terminal.as_ref().unwrap();
    app.close_all_terminal_tabs();
    app.config.terminal_right = Some(true);
    app.restore_terminal(session);
    app.terminal.error = None;
    app.attach_recording_helper(&dir);
    paint(&mut app);
    assert_eq!(app.terminal.tab_count(), 1);
    assert_eq!(active_dock(&app), Dock::Primary);
    assert!(app.dock_right(Dock::Primary));
    assert!(app.terminal.primary.open && !app.terminal.other.open);
    remove_sample(&dir);
}

/// 只有另一侧面板有终端时，恢复面板归属和开关状态。
#[test]
fn a_single_terminal_on_the_other_side_keeps_its_dock_after_restore() {
    let dir = sample_folder("terminal-docks-other-only");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    assert!(app.run_action(Action::MoveTerminalToOtherDock));
    assert!(!app.terminal.primary.open && app.terminal.other.open);
    let saved = app.terminal_session_with_tabs(&[]).unwrap();
    assert_eq!(saved.groups.len(), 1);
    assert!(saved.groups[0].other_dock);
    let mut state = State::default();
    state.set_session(Session {
        folder: dir.clone(),
        terminal: Some(saved),
        ..Session::default()
    });
    let state = State::parse(&state.to_json());
    let session = state.session_for(&dir).unwrap().terminal.as_ref().unwrap();
    app.close_all_terminal_tabs();
    app.restore_terminal(session);
    app.terminal.error = None;
    app.attach_recording_helper(&dir);
    paint(&mut app);
    assert_eq!(app.terminal.tab_count(), 1);
    assert_eq!(active_dock(&app), Dock::Other);
    assert!(!app.terminal.primary.open && app.terminal.other.open);
    remove_sample(&dir);
}

/// 唯一的终端在右侧面板，下方面板却记成开着：恢复后下方面板不排、不画，存回去也是收着。
#[test]
fn restoring_never_opens_an_empty_panel() {
    let dir = sample_folder("terminal-docks-empty-restore");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.terminal_enabled = Some(true);
    let session = winc_config::TerminalSession {
        tabs: vec![PathBuf::new()],
        open: true,
        other_open: true,
        right: Some(false),
        groups: vec![winc_config::TerminalGroup {
            tabs: 1,
            share: 1.0,
            editor: None,
            other_dock: true,
        }],
        ..Default::default()
    };
    let folder = app.session_key().unwrap();
    app.state.set_session(Session {
        folder,
        terminal: Some(session),
        ..Session::default()
    });
    app.restore_terminal_for_window();
    app.restore_aux_for_window();
    app.terminal.error = None;
    app.attach_recording_helper(&dir);
    paint(&mut app);
    assert_eq!(app.terminal_dock_card(Dock::Primary), Rect::default());
    assert!(!app.terminal.primary.open && app.terminal.other.open);
    assert!(app.terminal_dock_card(Dock::Other).w > 0.0);
    assert_eq!(active_dock(&app), Dock::Other);
    assert!(!app.terminal_session_with_tabs(&[]).unwrap().open);
    remove_sample(&dir);
}

/// 最大化一侧面板后，仅向可见面板的前台终端发送帧额度。
#[test]
fn hidden_terminal_docks_do_not_receive_frame_credit() {
    let dir = sample_folder("terminal-docks-credit");
    let mut app = app_with(&dir.join("short.rs"), false);
    two_docks(&mut app);
    let log = app.attach_recording_helper(&dir);
    for dock in Dock::ALL {
        let hidden = dock.opposite();
        app.set_terminal_maximized(dock, true);
        for at in 0..app.terminal.group_count() {
            app.with_terminal_group(at, |app| {
                app.terminal.tab_mut().unwrap().credit_due = true;
            });
        }
        let hidden_group = app.terminal.dock_groups(hidden).next().unwrap();
        let hidden_id = app.terminal.group_tabs(hidden_group)[0].id;
        let before = app.sent_to_helper(&log).len();
        app.after_terminal_frame();
        let messages = app.sent_to_helper(&log);
        let credits: Vec<_> = messages[before..]
            .iter()
            .filter_map(|message| match message {
                ToHelper::Credit { tab } => Some(*tab),
                _ => None,
            })
            .collect();
        assert_eq!(credits.len(), 1);
        assert_ne!(credits[0], hidden_id);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 回归：底部面板显示「搜索」标签时，另一侧面板中切换终端、最大化底部面板都不换掉该标签，焦点
/// 留在结果列表；最大化后被盖住的编辑区新建按钮不接走面板标签栏的点击。
#[test]
fn the_search_tab_survives_the_other_dock_and_maximizing() {
    let mut app = blank_app(false);
    two_docks(&mut app);
    app.dock_search_results();
    paint(&mut app);
    let hit = |app: &App, dock: Dock, target: HeaderHit| {
        let group = app.terminal.dock_groups(dock).next().unwrap();
        let hits = &app.hits.terminal_groups[group];
        hits.iter().find(|(_, hit)| *hit == target).map(|(r, _)| *r)
    };
    let tab = hit(&app, Dock::Other, HeaderHit::Tab(0)).unwrap();
    click_at(&mut app, tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    assert_eq!(active_dock(&app), Dock::Other);
    assert!(app.search_dialog.in_panel);

    app.show_result_tab(None);
    app.run_action(Action::MaximizeTerminal);
    app.terminal.primary.grow = None;
    paint(&mut app);
    assert!(app.docked_search_shown());
    assert_eq!(app.focus, Focus::SearchDock);
    let tab = hit(&app, Dock::Primary, HeaderHit::Tab(0)).unwrap();
    click_at(&mut app, tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    paint(&mut app);
    assert!(!app.docked_search_shown());
    let search = hit(
        &app,
        Dock::Primary,
        HeaderHit::AuxTab(crate::app::AuxTab::Result(None)),
    )
    .unwrap();
    click_at(&mut app, search.x + 10.0, search.y + search.h / 2.0);
    assert!(app.docked_search_shown());
    assert_eq!(app.editor.tab_count(), 0);
}
