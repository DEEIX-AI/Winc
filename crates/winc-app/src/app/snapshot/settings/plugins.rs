//! 插件页及工具选择。

use std::sync::Arc;

use winc_i18n::t;

use super::*;
use crate::app::plugins::PluginCatalog;

fn manifest(root: &Path, id: &str, text: &str) {
    let folder = root.join(id);
    winc_backend::fs::create_dir_all(&folder).unwrap();
    winc_backend::fs::write(folder.join("plugin.json"), text.as_bytes()).unwrap();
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
            "description":"A light theme"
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
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, || true))));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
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
    assert!(
        !app.settings.listed.plugin_details[1].contains(t!("settings-plugin-permission-process"))
    );
    assert!(
        app.settings.listed.plugin_details[2].contains(t!("settings-plugin-permission-process"))
    );
    assert_eq!(
        layout.row(Setting::InstallPlugin).unwrap().row.x,
        layout.row(Setting::OpenPluginsFolder).unwrap().row.x
    );
    assert!(app.switch_on(Setting::Plugin(1)));
    assert!(!app.switch_on(Setting::Plugin(2)));
    delete_for_test(&dir).unwrap();
}
