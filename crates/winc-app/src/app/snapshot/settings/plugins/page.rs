//! 独立插件设置页的导航、搜索、持久化和离屏截图。

use std::collections::BTreeMap;

use winc_config::Json;
use winc_config::plugin::SettingType;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, PopupRow};

const PLUGIN_ID: &str = "acme.tools";
const PLUGIN_NAME: &str = "Build Tools";
const SETTINGS_MANIFEST: &str = r#"{
    "id": "acme.tools",
    "name": "Build Tools",
    "version": "1.2.0",
    "winc": ">=0.2.0",
    "description": "Local tools for building and checking a project.",
    "contributes": {
        "settings": [
            {"key":"target","title":"Target name","description":"Default executable name.",
             "type":"string","default":"app"},
            {"key":"warnings","title":"Show warnings","description":"Report build warnings.",
             "type":"boolean","default":true},
            {"key":"jobs","title":"Parallel jobs","type":"number","default":4},
            {"key":"profile","title":"Build profile","description":"Optimisation policy.",
             "type":"choice","default":"Debug","options":["Debug","Release"]}
        ],
        "inputs": [
            {"key":"last-target","title":"Last target","type":"text"}
        ]
    }
}"#;
const TEXT: Setting = Setting::PluginValue(1, 0, SettingType::String);
const SWITCH: Setting = Setting::PluginValue(1, 1, SettingType::Boolean);
const NUMBER: Setting = Setting::PluginValue(1, 2, SettingType::Number);
const CHOICE: Setting = Setting::PluginValue(1, 3, SettingType::Choice);

fn reload(app: &mut App, dir: &Path) {
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        dir.join("plugins"),
        &[],
        || true,
    ))));
}

fn plugin_settings_app(dir: &Path, dark: bool) -> App {
    let plugins = dir.join("plugins");
    manifest(&plugins, "broken", "{");
    manifest(&plugins, "tools", SETTINGS_MANIFEST);
    manifest(
        &plugins,
        "theme",
        r#"{"id":"acme.visual","name":"Example theme","version":"1.0.0","winc":">=0.2.0"}"#,
    );
    let mut app = app_with(dir, dark);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme.visual".into(), true);
    app.state.approve_plugin("acme.visual", "1.0.0", &[]);
    reload(&mut app, dir);
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    app
}

#[test]
fn plugin_settings_row_navigation_and_header_menu() {
    let dir = search_folder("plugin-settings-navigation");
    let mut app = plugin_settings_app(&dir, false);
    app.frame.renderer = Some(offscreen(&app, (1280.0, 350.0), SCALE));
    app.relayout();
    show_row(&mut app, Setting::Plugin(1));
    let scroll = app.settings.scroll;
    assert!(scroll > 0.0);

    paint(&mut app);
    click_part(&mut app, SettingsPart::Action(Setting::Plugin(1)));
    assert_eq!(app.settings.listed.plugin_page, Some(1));
    assert!(app.settings_layout().row(TEXT).is_some());
    click_part(&mut app, SettingsPart::PluginBack);
    assert_eq!(app.settings.listed.plugin_page, None);
    assert_eq!(app.settings.scroll, scroll);

    // 开启的插件排在前面。切换开关后各行留在原处，重新打开插件页时才重新排列。
    assert_eq!(app.settings.listed.installed_order, [2, 0, 1]);
    app.settings.selected = Setting::Plugin(2);
    assert!(app.settings_named_key(NamedKey::Tab));
    assert_eq!(app.settings.selected, Setting::PluginActions(2));
    assert!(app.settings_named_key(NamedKey::Tab));
    assert_eq!(app.settings.selected, Setting::Plugin(0));
    app.settings.selected = Setting::Plugin(2);
    let top = |app: &App| app.settings_layout().row(Setting::Plugin(2)).unwrap().row.y;
    let y = top(&app);
    assert!(app.settings_named_key(NamedKey::Space));
    assert!(!app.switch_on(Setting::Plugin(2)));
    assert_eq!(top(&app), y);
    assert_eq!(app.settings.listed.plugin_page, None);
    click_part(&mut app, SettingsPart::Switch(Setting::Plugin(2)));
    assert!(app.switch_on(Setting::Plugin(2)));
    assert_eq!(app.settings.listed.plugin_page, None);

    // 行末的「⋯」位于开关之后，点击后弹出该插件的菜单，不进入插件页。
    let row = *app.settings_layout().row(Setting::Plugin(2)).unwrap();
    assert!(crate::layout::plugin_row_menu_rect(&row).x > row.control.right());
    click_part(&mut app, SettingsPart::PluginMenu(2));
    assert_eq!(app.settings.listed.plugin_page, None);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(
        menu.entries[0],
        MenuEntry::Item(MenuCommand::OpenPluginFolder, true)
    );
    app.overlays.context_menu = None;
    app.overlays.menu_button = None;

    app.settings.selected = Setting::Plugin(1);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.settings_named_key(NamedKey::Tab));
    assert_eq!(app.settings.selected, Setting::PluginActions(0));
    app.pointer.modifiers = ModifiersState::empty();
    assert!(app.settings_named_key(NamedKey::Tab));
    assert_eq!(app.settings.selected, Setting::Plugin(1));
    let scroll = app.settings.scroll;
    assert!(app.settings_named_key(NamedKey::Enter));
    assert_eq!(app.settings.listed.plugin_page, Some(1));
    assert!(app.settings_named_key(NamedKey::Tab));
    assert_eq!(app.settings.selected, Setting::PluginActions(1));
    assert!(app.settings_named_key(NamedKey::Tab));
    assert_eq!(app.settings.selected, TEXT);
    assert!(app.settings_named_key(NamedKey::Escape));
    assert_eq!(app.settings.listed.plugin_page, None);
    assert_eq!(app.settings.scroll, scroll);
    assert_eq!(app.settings.selected, Setting::Plugin(1));
    assert!(app.settings_named_key(NamedKey::Enter));
    assert_eq!(app.settings.listed.plugin_page, Some(1));
    assert!(app.settings_named_key(NamedKey::Escape));
    assert!(app.settings_named_key(NamedKey::Escape));
    assert!(!app.settings.open);

    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    app.state.set_plugin_source(
        "acme.visual",
        "https://github.com/acme/winc-visual.git",
        "0123456789abcdef",
        None,
    );
    show_row(&mut app, Setting::Plugin(2));
    click_part(&mut app, SettingsPart::Action(Setting::Plugin(2)));
    assert_eq!(app.settings.listed.plugin_page, Some(2));
    click_part(&mut app, SettingsPart::PluginMenu(2));
    paint(&mut app);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(
        menu.entries,
        [
            MenuEntry::Item(MenuCommand::OpenPluginFolder, true),
            MenuEntry::Item(MenuCommand::UpdatePluginFromGit, true),
            MenuEntry::Item(MenuCommand::RemovePlugin, true),
        ]
    );
    let level = &menu.popup.as_ref().unwrap().levels[0];
    let item = level
        .rows
        .iter()
        .position(|row| {
            matches!(row, PopupRow::Item { label, .. }
            if label.title == t!("settings-plugin-remove"))
        })
        .unwrap();
    let rect = level.row_rects[item];
    click(&mut app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    assert_eq!(app.settings.listed.plugin_page, Some(2));
    assert!(app.overlays.alert.is_some());
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    let layout = app.settings_layout();
    assert!(layout.row(Setting::PluginProject).is_none());
    // 没有设置项的插件不显示「全局设置」一组。
    assert!(layout.row(Setting::PluginGlobalScope).is_none());
    let global = t!("settings-plugin-global");
    assert!(!layout.headings.iter().any(|(_, title)| title == global));
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_settings_edit_and_reset_preserve_project_inputs() {
    let dir = search_folder("plugin-settings-persistence");
    let mut app = plugin_settings_app(&dir, false);
    let config_path = dir.join("config.json");
    app.store.config_path = Some(config_path.clone());
    let project = app.editor.root().unwrap().to_path_buf();
    let state_values = BTreeMap::from([("last-target".into(), Json::String("build-local".into()))]);
    app.state
        .remember_plugin_inputs(Some(&project), PLUGIN_ID, state_values.clone(), true);
    app.refresh_plugins();

    click_part(&mut app, SettingsPart::Action(Setting::Plugin(1)));
    assert!(!app.switch_on(Setting::PluginHeader(1)));
    click_part(&mut app, SettingsPart::Field(TEXT));
    app.edit_field(|field| field.insert("build-global"));
    app.settings_commit_field();
    click_part(&mut app, SettingsPart::Switch(SWITCH));
    let (saved, _) = Config::load_from(&config_path);
    assert_eq!(
        saved.plugins_settings[PLUGIN_ID],
        BTreeMap::from([
            ("target".into(), Json::String("build-global".into())),
            ("warnings".into(), Json::Bool(false))
        ])
    );
    assert_eq!(
        app.state.plugin_inputs(Some(&project), PLUGIN_ID),
        Some(&state_values)
    );

    paint(&mut app);
    click_part(&mut app, SettingsPart::Reset(TEXT));
    let (saved, _) = Config::load_from(&config_path);
    assert_eq!(
        saved.plugins_settings[PLUGIN_ID],
        BTreeMap::from([("warnings".into(), Json::Bool(false))])
    );
    assert_eq!(app.plugin_value_text(TEXT).as_deref(), Some("app"));

    click_part(&mut app, SettingsPart::Field(NUMBER));
    app.edit_field(|field| field.insert("8"));
    app.settings_commit_field();
    let (saved, _) = Config::load_from(&config_path);
    assert_eq!(saved.plugins_settings[PLUGIN_ID].len(), 2);
    click_part(&mut app, SettingsPart::Action(Setting::PluginResetAll(1)));
    let (saved, _) = Config::load_from(&config_path);
    assert!(!saved.plugins_settings.contains_key(PLUGIN_ID));
    assert!(app.switch_on(SWITCH));
    assert_eq!(app.plugin_value_text(NUMBER).as_deref(), Some("4"));
    assert_eq!(
        app.state.plugin_inputs(Some(&project), PLUGIN_ID),
        Some(&state_values)
    );
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_settings_search_opens_and_scrolls_to_the_setting() {
    let dir = search_folder("plugin-settings-search");
    let mut app = plugin_settings_app(&dir, false);
    app.frame.renderer = Some(offscreen(&app, (1280.0, 320.0), SCALE));
    app.relayout();

    for (query, keyboard) in [("Optimisation policy", false), ("Build profile", true)] {
        app.focus_settings_search();
        app.edit_field(|field| {
            field.set_text(query);
            true
        });
        assert!(app.settings_layout().searching);
        assert!(app.settings_layout().row(CHOICE).is_some());
        if keyboard {
            app.settings_enter_results();
            if app.settings.selected != CHOICE {
                assert!(app.settings_named_key(NamedKey::ArrowDown));
            }
            assert_eq!(app.settings.selected, CHOICE);
            assert!(app.settings_named_key(NamedKey::Enter));
        } else {
            click_part(&mut app, SettingsPart::PluginSearchHit(CHOICE));
        }
        let layout = app.settings_layout();
        assert!(!layout.searching);
        assert_eq!(app.settings.listed.plugin_page, Some(1));
        assert_eq!(app.settings.selected, CHOICE);
        assert!(app.settings.keyboard);
        assert!(app.settings.scroll > 0.0);
        let row = layout.row(CHOICE).unwrap().row;
        assert!(row.y >= layout.body.y && row.bottom() <= layout.body.bottom());
        assert!(app.settings_named_key(NamedKey::Escape));
        assert_eq!(app.settings.listed.plugin_page, None);
    }
    delete_for_test(&dir).unwrap();
}

/// 重新读取插件后插件页所示的插件和设置都没有变化时，正在编辑的值和选中的行保留。声明的设置
/// 有变化时取消编辑。
#[test]
fn plugin_settings_keep_the_edit_across_an_unchanged_reload() {
    let dir = search_folder("plugin-settings-reload");
    let mut app = plugin_settings_app(&dir, false);
    click_part(&mut app, SettingsPart::Action(Setting::Plugin(1)));
    click_part(&mut app, SettingsPart::Field(TEXT));
    app.edit_field(|field| field.insert("draft"));
    reload(&mut app, &dir);
    assert!(matches!(&app.settings.editing, Some((setting, field))
            if *setting == TEXT && field.text().contains("draft")));
    assert_eq!(app.settings.selected, TEXT);

    let changed = SETTINGS_MANIFEST.replace("Build profile", "Compilation profile");
    manifest(&dir.join("plugins"), "tools", &changed);
    reload(&mut app, &dir);
    assert!(app.settings.editing.is_none());
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_settings_palette_tracks_manifest_changes_and_uninstall() {
    let dir = search_folder("plugin-settings-palette");
    let mut app = plugin_settings_app(&dir, false);
    app.close_settings();
    let title = t!("settings-plugin-settings-palette", name = PLUGIN_NAME);
    app.open_palette();
    app.overlays
        .picker
        .input
        .set_text(&format!(">{PLUGIN_NAME}"));
    app.palette_refresh();
    let pos = app
        .overlays
        .picker
        .hits
        .iter()
        .position(|&hit| {
            app.palette_plugin_row(hit)
                .is_some_and(|(label, _)| label == title)
        })
        .unwrap();
    app.overlays.picker.selected = pos;
    app.palette_accept();
    assert!(app.settings.open);
    assert_eq!(app.settings.listed.plugin_page, Some(1));

    let root = dir.join("plugins");
    manifest(
        &root,
        "tools",
        &SETTINGS_MANIFEST
            .replace("1.2.0", "1.3.0")
            .replace("Build profile", "Compilation profile"),
    );
    manifest(
        &root,
        "example",
        r#"{"id":"acme.example","name":"Example","version":"1.0.0","winc":">=0.2.0"}"#,
    );
    reload(&mut app, &dir);
    assert_eq!(app.settings.listed.plugin_page, Some(2));
    let choice = Setting::PluginValue(2, 3, SettingType::Choice);
    assert!(app.settings_layout().row(choice).is_some());
    assert_eq!(
        app.settings.listed.plugin_value(choice).unwrap().title,
        "Compilation profile"
    );
    assert_eq!(
        app.settings.listed.plugin_details_page[2]
            .version
            .as_deref(),
        Some("1.3.0")
    );

    let installed = root.join("tools");
    app.remove_plugin(installed.clone());
    assert!(!installed.exists());
    reload(&mut app, &dir);
    assert!(app.settings.open);
    assert_eq!(app.settings_layout().page, SettingsPage::Plugins);
    assert_eq!(app.settings.listed.plugin_page, None);
    assert!(app.settings_layout().row(choice).is_none());
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_settings_validate_paths_text_and_stored_values() {
    let dir = search_folder("plugin-settings-validation");
    manifest(
        &dir.join("plugins"),
        "paths",
        r#"{
            "id":"acme.paths","name":"Paths","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"settings":[
                {"key":"outDir","title":"Output folder","type":"folder","default":"~/out"},
                {"key":"region","title":"Region","type":"string","default":"eu-1",
                 "pattern":"[a-z]+-[0-9]","patternMessage":"Use a region such as eu-1."},
                {"key":"notes","title":"Notes","type":"string","default":"","multiline":true},
                {"key":"retries","title":"Retries","type":"number","default":3,"max":10}
            ]}
        }"#,
    );
    let folder = Setting::PluginValue(0, 0, SettingType::Folder);
    let region = Setting::PluginValue(0, 1, SettingType::String);
    let notes = Setting::PluginValue(0, 2, SettingType::String);
    let mut app = app_with(&dir, false);
    let config_path = dir.join("config.json");
    app.store.config_path = Some(config_path.clone());
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme.paths".into(), true);
    app.config.plugins_settings.insert(
        "acme.paths".into(),
        BTreeMap::from([("retries".into(), Json::Number(99.0))]),
    );
    app.state.approve_plugin("acme.paths", "1.0.0", &[]);
    reload(&mut app, &dir);
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    let rejected = t!("settings-plugin-setting-rejected", key = "retries");
    assert!(
        app.settings.listed.plugin_details_page[0]
            .problems
            .contains(&rejected)
    );

    click_part(&mut app, SettingsPart::Action(Setting::Plugin(0)));
    click_part(&mut app, SettingsPart::Field(region));
    app.edit_field(|field| field.insert("EU"));
    app.settings_commit_field();
    let error = |app: &App| app.settings.error.clone().map(|(_, message)| message);
    assert_eq!(error(&app).as_deref(), Some("Use a region such as eu-1."));
    assert_eq!(app.plugin_value_text(region).as_deref(), Some("eu-1"));
    app.settings_cancel_field();

    click_part(&mut app, SettingsPart::Field(folder));
    app.edit_field(|field| field.insert("relative/out"));
    app.settings_commit_field();
    assert_eq!(
        error(&app).as_deref(),
        Some(t!("settings-plugin-input-error-global-path"))
    );
    app.settings_cancel_field();
    app.plugin_setting_picked(folder, PathBuf::from("/srv/out"));

    click_part(&mut app, SettingsPart::Field(notes));
    assert!(matches!(&app.settings.editing, Some((_, field)) if field.is_multiline()));
    app.edit_field(|field| field.insert("first\nsecond"));
    app.settings_commit_field();
    let (saved, _) = Config::load_from(&config_path);
    assert_eq!(
        saved.plugins_settings["acme.paths"]["outDir"],
        Json::String("/srv/out".into())
    );
    assert_eq!(
        saved.plugins_settings["acme.paths"]["notes"],
        Json::String("first\nsecond".into())
    );
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_settings_page_snapshots() {
    let dir = search_folder("plugin-settings-snapshots");
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        let mut app = plugin_settings_app(&dir, dark);
        let project = app.editor.root().unwrap().to_path_buf();
        app.state.remember_plugin_inputs(
            Some(&project),
            PLUGIN_ID,
            BTreeMap::from([("last-target".into(), Json::String("local-build".into()))]),
            true,
        );
        app.config.plugins_settings.insert(
            PLUGIN_ID.into(),
            BTreeMap::from([("target".into(), Json::String("custom-app".into()))]),
        );
        app.refresh_plugins();
        let layout = app.settings_layout();
        for setting in [
            TEXT,
            SWITCH,
            NUMBER,
            CHOICE,
            Setting::PluginRememberedValue(1, 0),
        ] {
            assert!(layout.row(setting).is_none());
        }
        shoot_if_asked(&mut app, &format!("settings-plugin-list-{theme}"));

        click_part(&mut app, SettingsPart::Action(Setting::Plugin(1)));
        assert_eq!(app.settings.listed.plugin_page, Some(1));
        app.on_mouse_move(4.0, 4.0);
        let layout = app.settings_layout();
        let mut last = layout.body.y;
        for setting in [
            Setting::PluginHeader(1),
            Setting::PluginDetails(1),
            Setting::PluginGlobalScope,
            TEXT,
            SWITCH,
            NUMBER,
            CHOICE,
            Setting::PluginProject,
            Setting::PluginRememberedValue(1, 0),
        ] {
            let row = layout
                .row(setting)
                .unwrap_or_else(|| panic!("缺少设置行 {setting:?}"))
                .row;
            assert!(row.y >= last);
            last = row.bottom();
        }
        shoot_if_asked(&mut app, &format!("settings-plugin-page-{theme}"));
    }
    delete_for_test(&dir).unwrap();
}
