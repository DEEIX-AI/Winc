//! 插件设置页「提供」一组与社区插件确认框列出的名称。

use super::*;

/// 菜单项按菜单中显示的文字列出：内置命令、片段、对话框和其他插件命令的标题，或菜单项自身的
/// 标题。一类中没有可显示的名称时只写种类和数目，确认框中这一行不带冒号。
#[test]
fn provides_lists_menu_items_by_the_text_the_menu_shows() {
    let dir = search_folder("plugin-provides-names");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "menus",
        r#"{
            "id":"acme.menus","name":"Menus","version":"1.0.0","winc":">=0.2.0",
            "contributes":{
                "settings":[{"key":"mode","title":"Mode","type":"choice",
                             "options":["off","on"],"default":"off"}],
                "dialogs":[{"id":"main","title":"Main Dialog","fields":["mode"]}],
                "snippets":[{"language":"*","path":"snippets.json"}],
                "menus":[
                    {"command":"selectAll","where":["editor"]},
                    {"command":"snippet:acme.menus.Wrap Selection","where":["selection"]},
                    {"command":"dialog:acme.menus.main","where":["editor"]},
                    {"command":"acme.tools.go","where":["editor"]},
                    {"command":"selectAll","where":["editor"],"title":"Own Title"}
                ]
            }
        }"#,
    );
    winc_backend::fs::write(
        plugins.join("menus/snippets.json"),
        br#"{"Wrap Selection":{"prefix":"wrap","body":"[$TM_SELECTED_TEXT]"}}"#,
    )
    .unwrap();
    manifest(
        &plugins,
        "tools",
        r#"{
            "id":"acme.tools","name":"Tools","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{"commands":[
                {"id":"go","title":"Go Tools","command":"echo go","in":"background"}
            ]}
        }"#,
    );
    let save = if cfg!(target_os = "macos") {
        "cmd+s"
    } else {
        "ctrl+s"
    };
    manifest(
        &plugins,
        "inline",
        &format!(
            r#"{{
            "id":"acme.inline","name":"Inline","version":"1.0.0","winc":">=0.2.0",
            "contributes":{{"keybindings":[{{"key":"ctrl+alt+shift+f3","snippet":"hello $0"}},
                {{"key":"{save}","command":"selectAll"}}]}}
        }}"#
        ),
    );
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    let value = |app: &App, index: usize, label: &str| {
        let lines = &app.settings.listed.plugin_provides[index];
        let line = lines.iter().find(|line| line.label == label);
        line.map(|line| line.value.clone())
    };

    let select_all = crate::keymap::Action::from_id("selectAll").unwrap().title();
    let names = [
        select_all,
        "Wrap Selection",
        "Main Dialog",
        "Go Tools",
        "Own Title",
    ];
    let menus = t!("settings-plugin-provides-menus", count = 5);
    let expected = names.join(t!("settings-list-separator"));
    assert_eq!(value(&app, 1, &menus), Some(expected));

    // 占用现有快捷键的项单独列出原来的命令。
    let replaced = t!("settings-plugin-provides-replaced", count = 1);
    let listed = value(&app, 0, &replaced).unwrap();
    let original = crate::keymap::Action::from_id("save").unwrap().title();
    assert!(listed.contains(original), "{listed}");
    // 用户自定义的键优先于插件的键，这时没有被替换的项。
    app.config
        .shortcuts
        .insert("selectAll".into(), vec![save.into()]);
    app.refresh_plugins();
    assert!(
        app.settings.listed.plugin_provides[0]
            .iter()
            .all(|line| line.label != replaced)
    );

    // 只有内联片段时没有语言可列，这一类只写种类和数目。
    let snippets = t!("settings-plugin-provides-snippets", count = 1);
    assert_eq!(value(&app, 0, &snippets), Some(String::new()));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    app.settings_toggle(Setting::Plugin(0));
    let detail = &app.overlays.alert.as_ref().unwrap().detail;
    assert!(detail.lines().any(|line| line == snippets), "{detail}");
    delete_for_test(&dir).unwrap();
}
