//! 两侧终端面板的移动、布局、焦点及现场恢复。

use super::*;
use crate::app::terminal::Dock;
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

/// 删除测试目录，不检查结果：接上的记录脚本在后台启动，可能在目录清空之后才在其中建文件。
fn remove_sample(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// 返回当前终端栏所属的停靠面板。
fn active_dock(app: &App) -> Dock {
    app.terminal.group_dock(app.terminal.group_at)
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
