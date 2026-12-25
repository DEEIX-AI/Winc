//! 设置浮层的测试：模态行为、键盘遍历、快捷键打开、分类列表的滚动、窗口位置的记录，以及开始页的
//! 首次设置。

mod ai_key;
// 格式化设置页的测试用 sh 脚本冒充格式化工具。
mod appearance;
mod plugins;
mod transfer;

use super::*;

#[test]
fn settings_position_survives_window_recreation_and_explicit_targets_win() {
    let window = || {
        let mut app = blank_app(false);
        app.window.settings_only = true;
        app.frame.renderer = Some(offscreen(&app, (860.0, 240.0), SCALE));
        app.relayout();
        app
    };
    let mut app = window();
    app.open_settings();
    assert!(app.switch_on(Setting::RestoreSettingsPosition));
    app.settings_show_page(SettingsPage::Keys);
    app.settings_scroll_by(-125.5);
    let automatic = app.settings.nav_scroll;
    app.settings_nav_scroll_by(-10.0);
    let nav = app.settings.nav_scroll;
    assert!(nav > automatic);
    app.close_settings();

    let mut next = window();
    next.state = winc_config::State::parse(&app.state.to_json());
    next.open_settings();
    assert_eq!(next.settings.selected.page(), SettingsPage::Keys);
    assert_eq!(next.settings.scroll, 125.5);
    assert_eq!(next.settings.nav_scroll, nav);
    next.settings.keys_query.set_text("Ctrl");
    next.close_settings();
    let mut clean = window();
    clean.state = next.state;
    clean.open_settings();
    assert!(clean.settings.keys_query.text().is_empty());
    assert_eq!(clean.settings.scroll, 0.0);
    clean.settings_show_page(SettingsPage::Editor);
    clean.settings_scroll_by(-80.0);
    clean.open_settings();
    assert_eq!(clean.settings.scroll, 80.0);
    clean.close_settings();

    let mut jump = window();
    jump.state = clean.state;
    jump.open_settings_target(crate::winc::SettingsTarget::Setting(
        Setting::RestoreSettingsPosition,
    ));
    assert_eq!(jump.settings.selected, Setting::RestoreSettingsPosition);
    jump.close_settings();
    assert_eq!(jump.state.settings_position.unwrap().page, "general");
}

#[test]
fn settings_position_handles_search_hidden_pages_and_opt_out() {
    let mut app = blank_app(false);
    app.config.remote_enabled = Some(true);
    app.open_settings();
    app.settings_show_page(SettingsPage::Remote);
    app.settings.search.set_text("Git");
    app.settings_search_changed();
    app.close_settings();
    app.open_settings();
    assert!(app.settings.search.text().is_empty());
    assert_eq!(app.settings.selected.page(), SettingsPage::Remote);
    app.close_settings();
    app.config.remote_enabled = Some(false);
    app.open_settings();
    assert_eq!(app.settings.selected.page(), SettingsPage::General);
    assert_eq!(app.settings.scroll, 0.0);
    app.settings_show_page(SettingsPage::Files);
    app.close_settings();
    app.state.settings_position.as_mut().unwrap().scroll = 100_000.0;
    app.open_settings();
    let layout = app.settings_layout();
    assert_eq!(app.settings.scroll, layout.max_scroll());
    assert!(layout.row(app.settings.selected).unwrap().row.y >= layout.body.y);
    app.settings_toggle(Setting::RestoreSettingsPosition);
    assert_eq!(
        Config::parse(&app.config.to_json())
            .0
            .restore_settings_position,
        Some(false)
    );
    app.settings_show_page(SettingsPage::Editor);
    app.close_settings();
    assert!(app.state.settings_position.is_none());
    app.open_settings();
    assert_eq!(app.settings.selected.page(), SettingsPage::General);
    assert_eq!(app.settings.nav_scroll, 0.0);
}

#[cfg(windows)]
#[test]
fn standalone_settings_allows_native_resize_below_the_title_bar() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HTBOTTOM, HTCLIENT, HTRIGHT};
    let mut app = blank_app(false);
    app.window.settings_only = true;
    app.window.controls = true;
    app.open_settings();
    let hit = app.window_hit_test();
    assert_eq!(hit.hit(799.0, 300.0, 800.0, 600.0, false), HTRIGHT);
    assert_eq!(hit.hit(400.0, 599.0, 800.0, 600.0, false), HTBOTTOM);
    assert_eq!(hit.hit(400.0, 599.0, 800.0, 600.0, true), HTCLIENT);
}

#[test]
fn settings_window_header_clears_window_controls() {
    let mut app = blank_app(false);
    app.config.plugins_enabled = Some(true);
    app.window.settings_only = true;
    app.window.controls = true;
    app.frame.renderer = Some(offscreen(&app, (860.0, 620.0), SCALE));
    app.set_window_controls(WindowControls::default());
    app.relayout();
    app.open_settings();
    app.settings_show_page(SettingsPage::Keys);
    let keys = app.keys_layout().header;
    shoot_if_asked(&mut app, "settings-window-keys");
    app.settings_show_page(SettingsPage::Plugins);
    shoot_if_asked(&mut app, "settings-window-plugins");
    let layout = app.settings_layout();
    let tools = layout.row(Setting::InstallPlugin).unwrap();
    let search = winc_layout::plugin_search_rect(tools);
    assert_eq!(app.window_control_rects().count(), 3);
    let items = [keys.search, keys.record, search, tools.control];
    let end = app.layout.controls.x - 8.0;
    assert!(
        items.iter().all(|r| r.w > 0.0 && r.right() <= end),
        "{items:?}, end = {end}"
    );
    assert!(keys.search.y >= layout.header.y && keys.search.bottom() <= layout.header.bottom());
    app.set_window_controls(WindowControls {
        left: WindowControl::ALL.to_vec(),
        right: Vec::new(),
    });
    let left_search = app.settings_layout().search;
    assert!(left_search.y >= app.layout.controls_left.bottom());
    assert!(left_search.w > 120.0);
}

#[test]
fn remote_settings_page_shows_global_defaults_and_host_overrides() {
    let mut app = blank_app(false);
    app.config.remote_enabled = Some(true);
    app.config.remote_server_dir = Some("~/.local/share/winc-server".into());
    app.config
        .remote_env
        .insert("HTTP_PROXY".into(), "http://127.0.0.1:7890".into());
    app.window.settings_only = true;
    app.frame.renderer = Some(offscreen(&app, (860.0, 680.0), SCALE));
    app.relayout();
    app.open_settings();
    app.settings_show_page(SettingsPage::Remote);

    let layout = app.settings_layout();
    assert!(layout.row(Setting::RemoteServerDir).is_some());
    assert!(layout.row(Setting::AddRemoteEnv).is_some());
    assert!(layout.row(Setting::HostServerDir).is_none());
    shoot_if_asked(&mut app, "settings-remote-global");

    app.settings.listed.remote_host = Some("prod");
    let layout = app.settings_layout();
    assert!(layout.row(Setting::HostServerDir).is_some());
    assert!(layout.row(Setting::AddHostEnv).is_some());
    shoot_if_asked(&mut app, "settings-remote-with-host");
}

#[test]
fn palette_shortcuts_outline_toggle_and_open_global_config() {
    use winc_keymap::Action;

    let dir = search_folder("keymap-commands-preview");
    let config_path = dir.join("config.json");
    let mut app = app_with(&dir, false);
    app.store.config_path = Some(config_path.clone());
    app.frame.renderer = Some(offscreen(&app, (980.0, 660.0), SCALE));
    app.relayout();

    // 1. ShowOutline 两次触发切换大纲显示与隐藏。
    assert!(!app.panels.outline.open);
    app.run_action(Action::ShowOutline);
    assert!(app.panels.outline.open);
    app.run_action(Action::ShowOutline);
    assert!(!app.panels.outline.open);

    // 2. 命令面板 `>` 显示右侧快捷键配置按钮，点击直达对应命令的快捷键录制。
    app.open_palette();
    app.overlays.picker.input.set_text(">折叠所有目录");
    app.palette_refresh();
    draw(&mut app);
    shoot_if_asked(&mut app, "palette-shortcuts-light");
    let hit = app.overlays.picker.hits[0];
    let part = crate::app::PickerPart::ConfigureShortcut(hit);
    assert!(app.hits.picker_parts.iter().any(|(_, p)| *p == part));
    app.press_picker_part(part);
    assert!(app.settings.open);
    assert_eq!(app.settings.selected.page(), SettingsPage::Keys);
    assert_eq!(
        app.settings.key_edit.as_ref().map(|e| e.row),
        Some(winc_keymap::RowId::Action(Action::CollapseAllFolders))
    );
    shoot_if_asked(&mut app, "settings-keys-jump-light");

    // 3. 设置 → 通用 中的「全局配置文件」按钮一键写出并打开 config.json。
    app.settings_show_page(SettingsPage::General);
    app.settings.scroll = app.settings_layout().max_scroll();
    shoot_if_asked(&mut app, "settings-general-config-light");
    app.run_action(Action::OpenConfigFile);
    assert!(!app.settings.open);
    assert!(config_path.exists());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(config_path.as_path())
    );

    // 4. 项目配置文件：不存在时创建 .winc/config.json 并打开，已存在时不覆写内容。
    let project_config = winc_config::project_config_path(&dir);
    assert!(!project_config.exists());
    assert!(app.run_action(Action::OpenProjectConfigFile));
    assert!(project_config.exists());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(project_config.as_path())
    );
    let custom = "{\n  \"files\": {\"exclude\": [\"dist/**\"]}\n}\n";
    std::fs::write(&project_config, custom).unwrap();
    assert!(app.run_action(Action::OpenProjectConfigFile));
    assert_eq!(std::fs::read_to_string(&project_config).unwrap(), custom);

    std::fs::remove_dir_all(&dir).unwrap();
}
