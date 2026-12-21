//! Right dock visibility and panel movement.

use super::*;
use crate::app::terminal::Dock;

#[test]
fn right_panel_toggles_independently_of_terminal_position() {
    let mut app = blank_app(true);
    for terminal_right in [false, true] {
        app.config.terminal_right = Some(terminal_right);
        let right = if terminal_right {
            Dock::Primary
        } else {
            Dock::Other
        };
        app.toggle_right_panel();
        assert!(app.terminal.dock(right).open && app.winc_ai_shown());
        app.toggle_right_panel();
        assert!(!app.terminal.dock(right).open && app.winc_ai.open);
    }

    app.move_aux_tab(AuxTab::WincAi, false);
    app.toggle_right_panel();
    assert!(app.terminal.primary.open && app.empty_right_panel);
    assert!(!app.winc_ai.right);
    app.toggle_right_panel();
    assert!(!app.terminal.primary.open && !app.empty_right_panel);
}
