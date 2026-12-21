//! Window group behavior without creating system windows.

use super::*;
use winc_editor::Command;

fn app_with_text(text: Option<&str>) -> App {
    let mut editor = Editor::default();
    if let Some(text) = text {
        editor.new_untitled();
        editor
            .active_mut()
            .unwrap()
            .execute(Command::Insert(text.into()), 10, 4);
    }
    let config = winc_config::Config {
        hot_exit: Some(false),
        ..Default::default()
    };
    App::for_test(editor, config)
}

fn three_windows() -> (Winc, WindowKey, WindowKey, WindowKey) {
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(app_with_text(None));
    let b = winc.add_detached(app_with_text(None));
    let c = winc.add_detached(app_with_text(Some("unsaved")));
    (winc, a, b, c)
}

#[test]
fn merging_and_moving_preserve_window_state() {
    let (mut winc, a, b, c) = three_windows();
    winc.set_active(a);
    winc.merge_window_tabs();
    let group = winc.tab_group(a).unwrap();
    assert_eq!(winc.group_tabs(group), [a, b, c]);
    assert_eq!(winc.windows.iter().filter(|s| s.tab_selected).count(), 1);

    winc.move_window_tab(c);
    assert_eq!(winc.group_tabs(group), [a, b]);
    assert_ne!(winc.tab_group(c), Some(group));
    assert!(winc.app(c).editor.active().unwrap().is_dirty());

    winc.merge_window_tabs();
    assert_eq!(winc.tab_group(a), winc.tab_group(c));
    assert!(winc.app(c).editor.active().unwrap().is_dirty());
}

#[test]
fn canceling_a_close_prompt_stops_closing_other_windows() {
    let (mut winc, a, b, c) = three_windows();
    winc.set_active(a);
    winc.merge_window_tabs();
    winc.close_other_window_tabs(a);
    assert!(winc.app(c).closing.prompt.is_some());
    assert!(!winc.app(b).window.hidden);

    // Cancel the pending save prompt.
    winc.app(c).closing.prompt.take();
    winc.advance_window_tab_closures();
    assert!(winc.closing_window_tabs.is_none());
    assert!(!winc.app(a).window.hidden);
    assert!(!winc.app(b).window.hidden);
    assert!(!winc.app(c).window.hidden);
}

#[test]
fn closing_other_tabs_keeps_the_selected_window() {
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(app_with_text(None));
    let b = winc.add_detached(app_with_text(None));
    let c = winc.add_detached(app_with_text(None));
    winc.set_active(a);
    winc.merge_window_tabs();
    winc.close_other_window_tabs(a);
    assert!(winc.closing_window_tabs.is_none());
    assert!(!winc.app(a).window.hidden);
    assert!(winc.app(b).window.hidden);
    assert!(winc.app(c).window.hidden);
}
