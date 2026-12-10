//! 插件页及工具选择。

mod authoring;
mod candidates;
mod commands;
mod community;
mod confirm;
mod dialogs;
mod discover;
mod docs;
mod editor_defaults;
mod flags;
mod git;
mod github;
mod highlighting;
mod inputs;
mod interface;
mod key_when;
mod lifecycle;
mod locales;
mod manifest;
mod overflow;
mod overview;
mod page;
mod problems;
mod provides;
#[cfg(unix)] // 用 `sh` 作为一定能在 `PATH` 中找到的程序
mod requires;
mod runs;
mod scaffold;
mod secrets;
mod shown;
mod snippets;
mod sources;
mod updates;
mod user_keys;
mod when;

use std::sync::Arc;

use winc_config::{Json, plugin::SettingType};
use winc_editor::format::Task;
use winc_i18n::t;

use super::*;
use crate::app::plugins::PluginCatalog;

fn manifest(root: &Path, id: &str, text: &str) {
    let folder = root.join(id);
    winc_backend::fs::create_dir_all(&folder).unwrap();
    winc_backend::fs::write(folder.join("plugin.json"), text.as_bytes()).unwrap();
}

fn show_row(app: &mut App, setting: Setting) {
    let layout = app.settings_layout();
    let row = layout.row(setting).unwrap().row;
    let midpoint = row.y + row.h / 2.0;
    app.settings_scroll_by(layout.body.y + layout.body.h / 2.0 - midpoint);
}

/// 返回终端命令行 `line` 中程序 `program` 之后的参数部分，开头不是该程序时返回 `None`。没有参数时
/// 返回空字符串。
///
/// Windows 上程序部分是 PowerShell 按完整路径调用 `<program>.exe` 的写法，以 ` )` 结束。
fn program_args<'a>(line: &'a str, program: &str) -> Option<&'a str> {
    if cfg!(windows) {
        let (head, args) = match line.split_once(" ) ") {
            Some(parts) => parts,
            None => (line.strip_suffix(" )")?, ""),
        };
        head.contains(&format!("'{program}.exe'")).then_some(args)
    } else {
        match line.strip_prefix(program)? {
            "" => Some(""),
            rest => rest.strip_prefix(' '),
        }
    }
}

fn plugin_has_problem(app: &App, index: usize, text: &str) -> bool {
    app.settings.listed.plugin_details_page[index]
        .problems
        .iter()
        .any(|problem| problem.contains(text))
}

#[test]
fn plugins_page_shows_on_off_and_broken() {
    let dir = search_folder("settings-plugins");
    let root = dir.join("plugins");
    manifest(
        &root,
        "active",
        r#"{
            "id":"active","name":"Example theme","version":"1.0.0","winc":">=0.2.0",
            "description":"A light theme",
            "contributes":{"settings":[
                {"key":"show-guides","title":"Show guides","type":"boolean","default":true}
            ]}
        }"#,
    );
    manifest(
        &root,
        "inactive",
        r#"{
            "id":"inactive","name":"Zig tools","version":"2.0.0","winc":">=0.2.0",
            "permissions":["process"]
        }"#,
    );
    manifest(&root, "broken", "{");
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("active".into(), true);
    app.state.approve_plugin("active", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    assert!(
        Setting::found("show guides", &app.settings.listed, app.settings_modules())
            .contains(&Setting::PluginValue(1, 0, SettingType::Boolean))
    );
    assert!(
        Setting::found(
            "example theme",
            &app.settings.listed,
            app.settings_modules()
        )
        .contains(&Setting::Plugin(1))
    );
    shoot_if_asked(&mut app, "settings-plugins");
    let layout = app.settings_layout();
    for (index, name, label) in [
        (0, "broken", t!("settings-plugin-error")),
        (1, "Example theme", t!("settings-plugin-on")),
        (2, "Zig tools", t!("settings-plugin-off")),
    ] {
        assert!(layout.row(Setting::Plugin(index)).is_some());
        assert_eq!(app.plugin_row(index).unwrap().0, name);
        assert!(app.settings.listed.plugin_details[index].starts_with(label));
    }
    assert!(!app.plugin_has_switch(0));
    assert!(app.plugin_has_switch(1));
    // 「提供」一组的最后一行列出插件启动的程序，没有权限的插件说明不启动程序。
    let programs = |index: usize| {
        let lines = &app.settings.listed.plugin_provides[index];
        lines.last().unwrap().value.clone()
    };
    assert_eq!(programs(1), t!("settings-plugin-provides-no-programs"));
    assert_eq!(programs(2), t!("settings-plugin-permission-any-program"));
    let toolbar = layout.row(Setting::InstallPlugin).unwrap();
    let search = crate::layout::plugin_search_rect(toolbar);
    assert!(search.right() <= toolbar.control.x);
    assert!(toolbar.row.bottom() <= layout.row(Setting::Plugin(0)).unwrap().row.y);
    let updates = layout.row(Setting::PluginCheckUpdates).unwrap().row;
    let token = layout.row(Setting::GithubToken).unwrap().row;
    let community = layout.row(Setting::CommunityNotice).unwrap().row;
    assert!(updates.y >= layout.row(Setting::Plugin(2)).unwrap().row.bottom());
    assert!(token.bottom() <= community.y);
    assert!(app.switch_on(Setting::Plugin(1)));
    assert!(!app.switch_on(Setting::Plugin(2)));
    assert!(layout.row(Setting::PluginDetails(1)).is_none());
    assert!(
        layout
            .row(Setting::PluginValue(1, 0, SettingType::Boolean))
            .is_none()
    );
    click_part(&mut app, SettingsPart::Action(Setting::Plugin(1)));
    let layout = app.settings_layout();
    let details = layout.row(Setting::PluginDetails(1)).unwrap().row;
    let header = layout.row(Setting::PluginHeader(1)).unwrap().row;
    assert!(header.bottom() <= details.y);
    assert!(
        details.bottom()
            <= layout
                .row(Setting::PluginValue(1, 0, SettingType::Boolean))
                .unwrap()
                .row
                .y
    );
    assert!(app.settings.listed.plugin_detail_text[1].contains("A light theme"));
    click_part(&mut app, SettingsPart::PluginBack);
    click_part(&mut app, SettingsPart::Action(Setting::Plugin(0)));
    assert_eq!(app.settings.listed.plugin_page, Some(0));
    assert!(
        app.settings_layout()
            .row(Setting::PluginProblem(0, 0))
            .is_some()
    );
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugins_fall_between_explicit_commands_and_automatic_tools() {
    let dir = search_folder("settings-plugin-precedence");
    let root = dir.join("plugins");
    manifest(
        &root,
        "alpha",
        r#"{
            "id":"alpha","name":"Alpha","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{"formatters":[{"language":"rust","command":"plugin-fmt"}]}
        }"#,
    );
    manifest(
        &root,
        "beta",
        r#"{
            "id":"beta","name":"Beta","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{"formatters":[{"language":"rust","command":"other-fmt"}]}
        }"#,
    );
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    for id in ["alpha", "beta"] {
        app.config.plugins_active.insert(id.into(), true);
        app.state
            .approve_plugin(id, "1.0.0", &[winc_config::plugin::Permission::Process]);
    }
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    let effective = |app: &App| app.format_command(Task::Format, "rust", None).0.cloned();
    assert_eq!(effective(&app).as_deref(), Some("plugin-fmt"));
    assert!(plugin_has_problem(&app, 1, "formatters"));
    let mut project = Config::default();
    project
        .format_commands
        .insert("rust".into(), "project-fmt".into());
    assert_eq!(
        app.format_command(Task::Format, "rust", Some(&project))
            .0
            .map(String::as_str),
        Some("project-fmt")
    );
    app.config
        .format_commands
        .insert("rust".into(), "user-fmt".into());
    assert_eq!(
        app.format_command(Task::Format, "rust", Some(&project))
            .0
            .map(String::as_str),
        Some("project-fmt")
    );
    assert_eq!(effective(&app).as_deref(), Some("user-fmt"));
    app.config.format_commands.clear();
    app.settings_toggle(Setting::PluginsModule);
    assert!(effective(&app).is_none());
    assert!(app.plugins.is_none());
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_language_detects_and_comments_in_its_window() {
    let dir = search_folder("settings-plugin-language");
    let root = dir.join("plugins");
    manifest(
        &root,
        "mylang",
        r#"{"id":"mylang","name":"MyLang","version":"1.0.0","winc":">=0.2.0",
          "contributes":{"languages":[{"id":"example-lang","name":"Example",
            "extensions":["example"],"lineComments":["//"]}]}}"#,
    );
    let file = dir.join("sample.example");
    winc_backend::fs::write(&file, b"word\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("mylang".into(), true);
    app.state.approve_plugin("mylang", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    let language = app.editor.active().unwrap().highlighter.language();
    assert_eq!(language.id, "example-lang");
    assert_eq!(app.editor.find_language("Example"), Some(language));
    assert!(!language.has_highlighting());
    app.close_settings();
    app.run_action(crate::keymap::Action::ToggleComment);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "// word\n"
    );
    app.use_language(language);
    app.settings_toggle(Setting::PluginsModule);
    assert_eq!(
        app.editor.active().unwrap().highlighter.language().id,
        "text"
    );
    delete_for_test(&dir).unwrap();
}

#[test]
fn development_plugin_overrides_the_installed_copy() {
    let dir = search_folder("settings-plugin-development");
    let root = dir.join("plugins");
    let dev = dir.join("source");
    for (folder, name, command, default) in [
        (&root, "Installed", "ruff installed", true),
        (&dev, "Working tree", "ruff development", false),
    ] {
        manifest(
            folder,
            "sample",
            &format!(
                r#"{{"id":"sample","name":"{name}","version":"1.0.0","winc":">=0.2.0",
              "permissions":[{{"kind":"process","command":"ruff"}}],
              "contributes":{{
                "formatters":[{{"language":"python","command":"{command}"}}],
                "settings":[{{"key":"show-guides","title":"Show guides","type":"boolean",
                             "default":{default}}}]
              }}}}"#
            ),
        );
    }
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("sample".into(), true);
    app.config
        .plugins_settings
        .entry("sample".into())
        .or_default()
        .insert("show-guides".into(), Json::Bool(false));
    let ruff = [winc_config::plugin::Permission::Program("ruff".into())];
    app.state.approve_plugin("sample", "1.0.0", &ruff);
    let folder = dev.join("sample");
    let key = winc_config::ApprovalKey {
        id: "sample",
        development: Some(&folder),
    };
    app.state.approve_plugin(key, "1.0.0", &ruff);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        root,
        &[dev.join("sample")],
        || true,
    ))));
    assert_eq!(
        app.format_command(Task::Format, "python", None)
            .0
            .map(String::as_str),
        Some("ruff development")
    );
    assert_eq!(app.plugin_row(1).unwrap().0, "Installed");
    assert!(app.settings.listed.plugin_details[1].starts_with(t!("settings-plugin-overridden")));
    assert!(!app.plugin_has_switch(1));
    app.open_plugin_settings(1);
    let setting = Setting::PluginValue(1, 0, SettingType::Boolean);
    assert!(app.switch_on(setting));
    click_part(&mut app, SettingsPart::Switch(setting));
    assert_eq!(
        app.config.plugins_settings["sample"]["show-guides"],
        Json::Bool(false)
    );
    assert!(app.switch_on(setting));
    delete_for_test(&dir).unwrap();
}

#[test]
fn platform_status_warns_locally_and_keeps_the_plugin_switch() {
    use winc_config::plugin::Platform;

    let dir = search_folder("settings-plugin-platform");
    let root = dir.join("plugins");
    let (systems, first, second) = match Platform::LOCAL {
        Platform::Macos => (r#"["linux","windows"]"#, "Linux", "Windows"),
        Platform::Linux => (r#"["macos","windows"]"#, "macOS", "Windows"),
        Platform::Windows => (r#"["macos","linux"]"#, "macOS", "Linux"),
    };
    let text = r#"{
        "id":"foreign","name":"Foreign tools","version":"1.0.0","winc":">=0.2.0",
        "platforms":SYSTEMS
    }"#
    .replace("SYSTEMS", systems);
    manifest(&root, "foreign", &text);
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("foreign".into(), true);
    app.state.approve_plugin("foreign", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    let detail = &app.settings.listed.plugin_details[0];
    assert!(detail.contains(&t!(
        "settings-plugin-platforms-two",
        first = first,
        second = second
    )));
    assert!(app.plugin_row(0).unwrap().1);
    assert!(app.plugin_has_switch(0));
    assert!(app.switch_on(Setting::Plugin(0)));
    delete_for_test(&dir).unwrap();
}

#[test]
fn a_project_turns_on_a_disabled_plugin_only_after_consent() {
    let dir = search_folder("plugin-project-consent");
    let root = dir.join("plugins");
    manifest(
        &root,
        "tool",
        r#"{"id":"tool","name":"Tool","version":"1.0.0","winc":">=0.2.0"}"#,
    );
    let project = dir.join("project");
    winc_backend::fs::create_dir_all(project.join(".winc")).unwrap();
    winc_backend::fs::write(
        project.join(".winc/config.json"),
        br#"{"plugins":{"active":{"tool":true}}}"#,
    )
    .unwrap();
    let mut app = app_with(&project, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("tool".into(), false);
    app.state.approve_plugin("tool", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));

    assert!(!app.plugin_on(0));
    let request = t!("settings-plugin-project-request", name = "Tool");
    assert_eq!(app.notices.take_text(), Some(request));
    app.set_plugin(0, true);
    assert!(app.plugin_on(0));
    assert_eq!(app.config.plugins_active.get("tool"), Some(&false));

    // 关闭后记下决定，不再开启，也不再提示。
    app.set_plugin(0, false);
    app.load_project_plugins();
    assert!(!app.plugin_on(0));
    assert_eq!(app.notices.take_text(), None);
    delete_for_test(&dir).unwrap();
}
