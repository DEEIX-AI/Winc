//! 侧栏位置（`sidebar.position`）的测试：设置在两侧之间切换并写回文件，分隔条的拖动方向随位置
//! 变化，收起后侧栏开关仍留在窗口里。

use super::*;
use crate::app::input::context_menu::MenuCommand;
use crate::keymap::Action;
use crate::layout::SettingControl;
use winc_config::Side;

/// 返回处于展开状态、侧栏在 `side` 一侧的界面，侧栏动画直接到位。
fn app_on_side(name: &str, side: Side) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.sidebar_side = Some(side);
    app.panels.sidebar.motion = None;
    paint(&mut app);
    (app, dir)
}

#[test]
fn the_settings_row_moves_the_sidebar_and_saves_the_choice() {
    let (mut app, dir) = app_on_side("sidebar-position-setting", Side::Left);
    let config_path = dir.join("settings.json");
    app.store.config_path = Some(config_path.clone());
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    let setting = Setting::SidebarPosition;
    assert_eq!(setting.control(), SettingControl::Choice);
    let left = MenuCommand::SidebarPosition(Side::Left);
    let right = MenuCommand::SidebarPosition(Side::Right);
    app.settings_open_menu(setting);
    assert_eq!(menu_commands(&app), [(left, true), (right, true)]);
    assert!(app.menu_checked(left));
    assert!(!app.menu_checked(right));
    app.run_menu_command(right);
    assert!(app.menu_checked(right));
    assert_eq!(app.config.sidebar_side, Some(Side::Right));

    // 写进配置文件，下次启动、新开的窗口都是右侧。
    let (saved, problems) = Config::load_from(&config_path);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(saved.sidebar_side, Some(Side::Right));

    // 侧栏卡片贴到窗口右边缘，编辑区在它左边，分隔条夹在两者之间。
    let l = app.layout;
    assert!(l.sidebar.right() <= l.window.w);
    assert!(l.sidebar.x > l.editor.right());
    assert!(l.splitter.x >= l.editor.right() && l.splitter.x < l.sidebar.x);

    // 搜索也能找到这一项：「外观 › 界面」组偏下，不进这一页也能改。
    app.settings.search.set_text(setting.label());
    app.settings_search_changed();
    assert!(app.settings_layout().row(setting).is_some());
    app.settings.search.set_text("");
    app.settings_search_changed();

    // 换回左侧：卡片回到窗口左边，编辑区跟着回到右边。
    app.settings_open_menu(setting);
    app.run_menu_command(left);
    assert_eq!(app.config.sidebar_side, Some(Side::Left));
    let l = app.layout;
    assert!(l.sidebar.x < l.editor.x && l.editor.right() <= l.window.w);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dragging_the_splitter_widens_the_sidebar_toward_the_window_edge() {
    let (mut app, dir) = app_on_side("sidebar-position-drag", Side::Right);
    let l = app.layout;
    let (x, y) = (l.splitter.x + 1.0, 400.0);
    app.on_mouse_move(x, y);
    assert_eq!(app.pointer.hover, Hover::Splitter);
    app.on_mouse_down(MouseButton::Left);
    let before = app.panels.sidebar.width;
    // 侧栏在右边：往左拖是变宽，往右拖是变窄。
    app.on_mouse_move(x - 40.0, y);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.panels.sidebar.width, before + 40.0);
    assert_eq!(app.state.panel_width, Some(before + 40.0));

    let x = app.layout.splitter.x + 1.0;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x + 20.0, y);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.panels.sidebar.width, before + 20.0);

    // 拖到窗口外边时不会超过最大宽度。
    let x = app.layout.splitter.x + 1.0;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x - 800.0, y);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.panels.sidebar.width, app.layout.window.w - 320.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_sidebar_button_stays_in_the_window_when_the_right_sidebar_is_hidden() {
    let (mut app, dir) = app_on_side("sidebar-position-button", Side::Right);
    // 展开时视图切换靠编辑区、开关靠窗口，两者分在卡片顶部那一行的两头。
    let opened = app.layout.sidebar_button;
    let tabs = app.sidebar_tabs();
    assert!(tabs.iter().all(|(rect, _)| rect.right() <= opened.x));
    // 开关靠窗口一边，与左侧时靠红绿灯一边对称。
    assert!(opened.right() <= app.layout.window.w - 8.0);

    app.run_action(Action::ToggleSidebar);
    app.panels.sidebar.motion = None;
    paint(&mut app);
    assert!(!app.panels.sidebar.visible);
    // 卡片整个滑到窗口右边之外，开关留在窗口里，原位就能再点开。
    assert!(app.layout.sidebar.x >= app.layout.window.w);
    let button = app.layout.sidebar_button;
    assert!(button.x >= 0.0 && button.right() <= app.layout.window.w);
    // 收起、展开时开关不动：连着点两次不用重新定位。
    assert_eq!(button.x, opened.x);
    let (x, y) = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    app.on_mouse_move(x, y);
    assert_eq!(app.pointer.hover, Hover::SidebarButton);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panels.sidebar.visible);

    // 标签栏让出开关：收起的开关压在顶栏右端时，标签不会画到它下面。
    app.run_action(Action::ToggleSidebar);
    app.panels.sidebar.motion = None;
    paint(&mut app);
    assert!(app.layout.tabs.right() <= app.layout.sidebar_button.x);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "截图，手动运行"]
fn snapshot_the_sidebar_on_both_sides() {
    let dir = sample_folder("sidebar-position-shot");
    for (tag, side) in [("left", Side::Left), ("right", Side::Right)] {
        let mut app = app_with(&dir.join("short.rs"), true);
        app.config.sidebar_side = Some(side);
        app.panels.sidebar.motion = None;
        shoot(&mut app, &format!("sidebar-position-{tag}"));
    }

    // 右侧时收起：卡片滑出窗口右边，开关停在窗口右上角。
    let mut app = app_with(&dir.join("short.rs"), true);
    app.config.sidebar_side = Some(Side::Right);
    app.panels.sidebar.motion = None;
    app.toggle_sidebar();
    app.panels.sidebar.motion = None;
    shoot(&mut app, "sidebar-position-right-hidden");

    let _ = std::fs::remove_dir_all(&dir);
}
