//! 输入的测试：浮层的焦点和快捷键、右键菜单、输入法接管的按键。

use super::*;

pub(super) mod menus;

#[test]
fn a_key_taken_by_the_input_method_is_no_shortcut_while_composing() {
    use crate::keymap::{KeyCode, Mods, Stroke};
    use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey, PhysicalKey};

    let dir = sample_folder("ime-shortcut");
    let mut app = app_with(&dir, false);
    app.pointer.modifiers = ModifiersState::CONTROL;
    let stroke = |app: &App| {
        app.stroke_of(
            &Key::Named(NamedKey::Process),
            "",
            PhysicalKey::Code(winit::keyboard::KeyCode::Comma),
            KeyLocation::Standard,
        )
    };
    let comma = Stroke {
        key: KeyCode::Char(','),
        mods: Mods::CTRL,
    };

    assert_eq!(stroke(&app), Some(comma));
    app.ime.preedit = "ni".to_owned();
    assert_eq!(stroke(&app), None);
    app.ime.preedit.clear();
    app.ime.field_preedit = "ni".to_owned();
    assert_eq!(stroke(&app), None);
    app.ime.field_preedit.clear();
    assert_eq!(stroke(&app), Some(comma));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 按钮在松开时才执行：按下不触发，按住后移出按钮再松开则取消。
#[test]
fn a_button_acts_when_released_over_it() {
    let dir = sample_folder("button-release");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let button = app.layout.sidebar_button;
    let (x, y) = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    let shown = app.panels.sidebar.visible;

    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.sidebar.visible, shown, "按下时不触发");
    app.on_mouse_up(MouseButton::Left);
    assert_ne!(app.panels.sidebar.visible, shown, "在按钮上松开才触发");

    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, y + 200.0);
    app.on_mouse_up(MouseButton::Left);
    assert_ne!(app.panels.sidebar.visible, shown, "移出按钮后松开：取消");
}
