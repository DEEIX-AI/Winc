//! 编辑器终端：移动时保留会话，复用文件标签的拖放和窗格，并可移回面板。

use super::*;
use crate::app::terminal::TermTab;
use crate::app::workspace::panes::TabDrop;
use winc_editor::panes::Axis;
use winc_pty::protocol::{Event, FromHelper, Line};

fn terminal_app(name: &str) -> (App, PathBuf, DocumentId) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir.join("short.rs"), false);
    let file = app.editor.active().unwrap().id;
    app.config.terminal_enabled = Some(true);
    app.terminal.primary.open = true;
    app.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
    app.relayout();
    let mut tab = TermTab::new(1, app.terminal_size());
    tab.name = "session".into();
    tab.rows[0] = Line {
        text: "retained output".into(),
        ..Line::default()
    };
    app.terminal.tabs.push(tab);
    app.focus = Focus::Terminal;
    paint(&mut app);
    (app, dir, file)
}

#[test]
fn terminal_editor_hidden_tabs_keep_messages_without_claiming_visible_frames() {
    let (mut app, dir, file) = terminal_app("terminal-editor-hidden");
    app.move_terminal_to_editor();
    let terminal = app.editor.active().unwrap().id;
    app.activate_tab(app.editor.index_of(file).unwrap());
    let blocks = FromHelper::Blocks {
        tab: 1,
        blocks: Vec::new(),
        early: false,
    };
    assert!(!app.terminal.message_is_shown(&blocks));
    app.terminal_message(FromHelper::Event {
        tab: 1,
        event: Event::Title("background title".into()),
    });
    app.terminal.tabs[0].name.clear();
    paint(&mut app);
    assert_eq!(
        app.editor.document(terminal).unwrap().name(),
        "background title"
    );
    app.activate_tab(app.editor.index_of(terminal).unwrap());
    assert!(app.terminal.message_is_shown(&blocks));
    assert_eq!(app.focus, Focus::Terminal);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_alt_drag_moves_a_single_live_session_instead_of_duplicating_it() {
    let (mut app, dir, file) = terminal_app("terminal-editor-alt");
    app.move_terminal_to_editor();
    paint(&mut app);
    let terminal = app.editor.active().unwrap().id;
    let source = app.editor.panes.focused;
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    app.drop_tabs(
        &[terminal],
        terminal,
        TabDrop::Split {
            pane: source,
            axis: Axis::Row,
            before: false,
        },
        true,
    );
    paint(&mut app);
    assert_eq!(
        app.editor
            .tabs()
            .iter()
            .map(|doc| doc.id)
            .collect::<Vec<_>>(),
        [terminal]
    );
    let other = app
        .editor
        .panes
        .others
        .iter()
        .find(|pane| pane.id == source)
        .unwrap();
    assert_eq!(other.tabs, [file]);
    assert_eq!(
        app.terminal
            .all_tabs()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [1]
    );
    std::fs::remove_dir_all(dir).unwrap();
}
