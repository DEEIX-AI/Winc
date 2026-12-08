//! 插件为语言给出的编辑器默认值：作用于文档、让位于用户设置、插件之间的冲突。

use winc_core::Indent;

use super::*;

#[test]
fn plugin_editor_defaults_apply_until_the_user_sets_a_value() {
    let dir = search_folder("plugin-editor-defaults");
    let root = dir.join("plugins");
    manifest(
        &root,
        "acme",
        r#"{
            "id":"acme","name":"Acme","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"languages":[
                {"id":"mylang","name":"MyLang","extensions":["my"],"editor":{
                    "tabWidth":2,"insertSpaces":false,"wordWrap":true,"rulers":[72,100],
                    "formatOnSave":true
                }},
                {"language":"yaml","editor":{"insertSpaces":false}}
            ]}
        }"#,
    );
    manifest(
        &root,
        "beta",
        r#"{
            "id":"beta","name":"Beta","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"languages":[
                {"language":"mylang","editor":{"tabWidth":6,"wordWrap":false}},
                {"language":"python","editor":{"rulers":[79]}}
            ]}
        }"#,
    );
    let file = dir.join("a.my");
    winc_backend::fs::write(&file, b"word\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.plugins_enabled = Some(true);
    for id in ["acme", "beta"] {
        app.config.plugins_active.insert(id.into(), true);
        app.state.approve_plugin(id, "1.0.0", &[]);
    }
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));

    let doc = app.editor.active().unwrap();
    let id = doc.id;
    assert_eq!(doc.highlighter.language().id, "mylang");
    assert_eq!(app.editor.active_tab_width(), 2);
    assert_eq!(doc.indent(), Indent::Tabs);
    assert_eq!(crate::app::rulers(&app.config, doc), [72, 100]);
    assert!(app.word_wrap_on() && doc.is_wrapping());
    assert!(app.prepares_on_save(id));
    app.config.format_on_save_exclude = vec!["mylang".into()];
    assert!(!app.prepares_on_save(id));
    app.config.format_on_save_exclude.clear();

    let label = t!("settings-plugin-provides-editor", count = 2);
    let separator = t!("settings-list-separator");
    let languages = ["MyLang", "YAML"].join(separator);
    assert_eq!(provided(&app, 0, &label), Some(languages));
    let languages = ["MyLang", "Python"].join(separator);
    assert_eq!(provided(&app, 1, &label), Some(languages));
    for key in ["tabWidth", "wordWrap"] {
        let field = format!("editor.{key}");
        let conflict = t!(
            "settings-plugin-conflict",
            field = field.as_str(),
            target = "mylang"
        );
        assert!(
            !app.settings.listed.plugin_details_page[0]
                .problems
                .contains(&conflict)
                && app.settings.listed.plugin_details_page[1]
                    .problems
                    .contains(&conflict),
            "{key}"
        );
    }

    app.use_language(app.editor.find_language("python").unwrap());
    let doc = app.editor.active().unwrap();
    assert_eq!(crate::app::rulers(&app.config, doc), [79]);
    assert_eq!(app.editor.active_tab_width(), 4);
    assert!(!app.word_wrap_on() && !doc.is_wrapping());
    assert!(!app.prepares_on_save(id));
    app.use_language(app.editor.find_language("yaml").unwrap());
    assert_eq!(app.editor.active().unwrap().indent(), Indent::Spaces(2));
    app.use_language(app.editor.find_language("mylang").unwrap());
    assert_eq!(app.editor.active_tab_width(), 2);

    let mut config = app.config.clone();
    config.tab_width = Some(5);
    config.word_wrap = Some(false);
    config.editor_rulers = vec![90];
    config.format_on_save = Some(false);
    app.adopt_config(config);
    let doc = app.editor.active().unwrap();
    assert_eq!(app.editor.active_tab_width(), 5);
    assert_eq!(doc.indent(), Indent::Tabs);
    assert_eq!(crate::app::rulers(&app.config, doc), [90]);
    assert!(!app.word_wrap_on() && !doc.is_wrapping());
    assert!(!app.prepares_on_save(id));
    delete_for_test(&dir).unwrap();
}

#[test]
fn toggling_word_wrap_keeps_plugin_defaults_of_other_languages() {
    let dir = search_folder("plugin-editor-wrap-toggle");
    let root = dir.join("plugins");
    manifest(
        &root,
        "acme",
        r#"{
            "id":"acme","name":"Acme","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"languages":[{"language":"markdown","editor":{"wordWrap":true}}]}
        }"#,
    );
    let file = dir.join("a.md");
    winc_backend::fs::write(&file, b"word\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme".into(), true);
    app.state.approve_plugin("acme", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    let wraps = |app: &mut App, language: &str| {
        app.use_language(app.editor.find_language(language).unwrap());
        app.word_wrap_on()
    };

    assert!(!wraps(&mut app, "python"));
    app.toggle_word_wrap();
    assert!(app.word_wrap_on());
    assert!(wraps(&mut app, "markdown"));
    app.toggle_word_wrap();
    assert!(!app.word_wrap_on() && !app.editor.active().unwrap().is_wrapping());
    assert!(wraps(&mut app, "python"));
    assert!(!wraps(&mut app, "markdown"));
    assert_eq!(app.config.word_wrap, None);
    delete_for_test(&dir).unwrap();
}

#[test]
fn a_formatter_entry_turns_on_format_on_save_for_its_language() {
    let dir = search_folder("plugin-formatter-on-save");
    let root = dir.join("plugins");
    manifest(
        &root,
        "acme",
        r#"{
            "id":"acme","name":"Acme","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{
                "formatters":[{"language":"python","command":"black -","formatOnSave":true}],
                "fixers":[{"language":"python","command":"ruff -","formatOnSave":true}]
            }
        }"#,
    );
    let file = dir.join("a.py");
    winc_backend::fs::write(&file, b"x = 1\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme".into(), true);
    let process = [winc_config::plugin::Permission::Process];
    app.state.approve_plugin("acme", "1.0.0", &process);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));

    let id = app.editor.active().unwrap().id;
    assert!(app.prepares_on_save(id));
    let label = t!("settings-plugin-provides-format-on-save", count = 1);
    assert_eq!(provided(&app, 0, &label), Some("Python".to_owned()));
    assert!(plugin_has_problem(&app, 0, "fixers"));
    delete_for_test(&dir).unwrap();
}

#[test]
fn format_on_save_follows_only_the_formatter_that_runs() {
    let dir = search_folder("plugin-formatter-on-save-winner");
    let root = dir.join("plugins");
    for (id, flag) in [("a", ""), ("b", r#","formatOnSave":true"#)] {
        let formatters = format!(r#"[{{"language":"python","command":"black -"{flag}}}]"#);
        manifest(
            &root,
            id,
            &format!(
                r#"{{"id":"{id}","name":"{id}","version":"1.0.0","winc":">=0.2.0",
                "permissions":["process"],"contributes":{{"formatters":{formatters}}}}}"#
            ),
        );
    }
    let file = dir.join("a.py");
    winc_backend::fs::write(&file, b"x = 1\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.plugins_enabled = Some(true);
    let process = [winc_config::plugin::Permission::Process];
    for id in ["a", "b"] {
        app.config.plugins_active.insert(id.into(), true);
        app.state.approve_plugin(id, "1.0.0", &process);
    }
    let catalog = Arc::new(PluginCatalog::load(root.clone(), &[], || true));
    app.receive_plugins(Some(catalog));
    let id = app.editor.active().unwrap().id;
    // 「a」的格式化命令生效，「b」的 formatOnSave 不生效。
    assert!(!app.prepares_on_save(id));

    // 只有「b」时生效，用户为该语言设置了格式化命令后不再生效。
    app.config.plugins_active.insert("a".into(), false);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    assert!(app.prepares_on_save(id));
    app.config
        .format_commands
        .insert("python".into(), "yapf".into());
    assert!(!app.prepares_on_save(id));
    delete_for_test(&dir).unwrap();
}

#[test]
fn the_format_on_save_switch_shows_what_plugins_turn_on() {
    let dir = search_folder("plugin-formatter-on-save-switch");
    let root = dir.join("plugins");
    manifest(
        &root,
        "acme",
        r#"{
            "id":"acme","name":"Acme","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{
                "formatters":[{"language":"python","command":"black -","formatOnSave":true}]
            }
        }"#,
    );
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme".into(), true);
    let process = [winc_config::plugin::Permission::Process];
    app.state.approve_plugin("acme", "1.0.0", &process);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app.refresh_changed_settings();
    let note = |app: &App| {
        (app.settings.listed.description(Setting::FormatOnSave)).map(std::borrow::Cow::into_owned)
    };
    assert!(app.switch_on(Setting::FormatOnSave));
    let on = t!("settings-format-on-save-plugins", languages = "Python");
    assert_eq!(note(&app), Some(on));
    assert!(!app.settings.changed.contains(&Setting::FormatOnSave));

    // 关闭写入 false，说明指出插件的默认值不再生效，并可恢复默认。
    app.settings_toggle(Setting::FormatOnSave);
    app.refresh_changed_settings();
    assert_eq!(app.config.format_on_save, Some(false));
    let off = t!("settings-format-on-save-plugins-off", languages = "Python");
    assert_eq!(note(&app), Some(off));
    assert!(app.settings.changed.contains(&Setting::FormatOnSave));
    app.settings_reset(Setting::FormatOnSave);
    assert_eq!(app.config.format_on_save, None);
    assert!(app.switch_on(Setting::FormatOnSave));
    delete_for_test(&dir).unwrap();
}

/// 第 `index` 个插件的「提供」中标签为 `label` 的一行的内容。
fn provided(app: &App, index: usize, label: &str) -> Option<String> {
    let lines = &app.settings.listed.plugin_provides[index];
    let line = lines.iter().find(|line| line.label == label);
    line.map(|line| line.value.clone())
}
