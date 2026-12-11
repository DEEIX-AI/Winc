//! 插件快捷键的 `when`：按当前文档与项目生效，不成立时交给下一个绑定和默认快捷键。

use std::collections::BTreeMap;

use crate::app::plugins::PluginKey;
use crate::keymap::{Stroke, parse_spec};

use super::*;

fn stroke(spec: &str) -> Stroke {
    parse_spec(spec).unwrap().0
}

fn doc_text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

#[test]
fn plugin_key_when_follows_document_focus_settings_project_and_language() {
    let dir = search_folder("plugin-key-when");
    let plugins = dir.join("plugins");
    let comment = if cfg!(target_os = "macos") {
        "cmd+/"
    } else {
        "ctrl+/"
    };
    let text = r#"{
        "id":"acme.keys","name":"Keys","version":"1.0.0","winc":">=0.2.0",
        "contributes":{
            "settings":[{"key":"mode","title":"Mode","type":"choice",
                         "options":["off","on"],"default":"off"}],
            "dialogs":[{"id":"main","title":"Main","fields":["mode"]}],
            "keybindings":[
                {"key":"@COMMENT@","snippet":"TXT","when":{"extensions":["txt"]}},
                {"key":"@COMMENT@","snippet":"MD","when":{"extensions":["md"]}},
                {"key":"ctrl+alt+shift+f1","command":"dialog:acme.keys.main",
                 "when":{"settings":{"mode":"on"}}},
                {"key":"ctrl+alt+shift+f2","command":"dialog:acme.keys.main",
                 "when":{"projectFiles":["build/*.cfg"]}},
                {"key":"ctrl+alt+shift+f3 ctrl+alt+shift+f4","command":"dialog:acme.keys.main",
                 "when":{"extensions":["txt"]}},
                {"key":"ctrl+alt+shift+f5","command":"dialog:acme.keys.main",
                 "language":"rust","when":{"settings":{"mode":"on"}}}
            ]
        }
    }"#
    .replace("@COMMENT@", comment);
    manifest(&plugins, "keys", &text);
    for (name, body) in [("a.txt", ""), ("b.md", ""), ("c.rs", "let x = 1;")] {
        winc_backend::fs::write(dir.join(name), body.as_bytes()).unwrap();
    }
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("a.txt"));
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme.keys".into(), true);
    app.state.approve_plugin("acme.keys", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        plugins.clone(),
        &[],
        || true,
    ))));
    app.close_settings();
    let dialog = Some(PluginKey::Dialog(0));
    let (chord, second) = parse_spec("ctrl+alt+shift+f3 ctrl+alt+shift+f4").unwrap();
    let second = second.unwrap();

    // 同一插件中同一按键的两个条目按扩展名各自生效，其他文档中保留默认的注释切换。
    assert!(app.on_shortcut(stroke(comment)));
    assert_eq!(doc_text(&app), "TXT");
    app.open_path(&dir.join("b.md"));
    assert!(app.on_shortcut(stroke(comment)));
    assert_eq!(doc_text(&app), "MD");
    app.open_path(&dir.join("c.rs"));
    assert!(app.on_shortcut(stroke(comment)));
    assert_eq!(doc_text(&app), "// let x = 1;");

    // 条件不成立的两段组合键不开始等待第二段。
    assert_eq!(app.plugin_key(chord, None), None);
    app.on_shortcut(chord);
    assert!(app.pending_chord.is_none());
    app.open_path(&dir.join("a.txt"));
    assert_eq!(app.plugin_key(chord, None), Some(PluginKey::Chord));
    assert_eq!(app.plugin_key(second, Some(chord)), dialog);

    // 焦点不在编辑区时文件条件不成立，设置条件照常判断。
    app.config.plugins_settings.insert(
        "acme.keys".into(),
        BTreeMap::from([("mode".into(), Json::String("on".into()))]),
    );
    app.refresh_plugins();
    app.focus = Focus::Tree;
    assert_eq!(app.plugin_key(chord, None), None);
    assert_eq!(app.plugin_key(stroke("ctrl+alt+shift+f1"), None), dialog);
    app.focus = Focus::Editor;

    // `language` 与 `when` 须同时成立。
    let rust_only = stroke("ctrl+alt+shift+f5");
    assert_eq!(app.plugin_key(rust_only, None), None);
    app.open_path(&dir.join("c.rs"));
    assert_eq!(app.plugin_key(rust_only, None), dialog);
    app.config.plugins_settings.remove("acme.keys");
    app.refresh_plugins();
    assert_eq!(app.plugin_key(rust_only, None), None);

    // 项目路径出现且检查结果送达后快捷键开始生效。
    let project = stroke("ctrl+alt+shift+f2");
    assert_eq!(app.plugin_key(project, None), None);
    let build = dir.join("build");
    winc_backend::fs::create_dir_all(&build).unwrap();
    winc_backend::fs::write(build.join("app.cfg"), b"").unwrap();
    app.apply_changes(winc_editor::Changes {
        paths: vec![build],
        ..Default::default()
    });
    assert_eq!(app.plugin_key(project, None), dialog);
    delete_for_test(&dir).unwrap();
}

/// 只在部分语言中与其他插件冲突的键在其余语言中生效，设置中的行列出该键，问题只写冲突的语言。
#[test]
fn plugin_keys_that_clash_in_some_languages_stay_listed() {
    let dir = search_folder("plugin-key-partial");
    let plugins = dir.join("plugins");
    for (id, languages) in [("acme.a", r#""rust""#), ("acme.b", r#"["python","rust"]"#)] {
        let text = format!(
            r#"{{
            "id":"{id}","name":"{id}","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{{
                "commands":[{{"id":"run","title":"Run","command":"true","in":"background"}}],
                "keybindings":[{{"key":"ctrl+alt+shift+f6","command":"{id}.run",
                                 "language":{languages}}}]
            }}
        }}"#
        );
        manifest(&plugins, id, &text);
    }
    winc_backend::fs::write(dir.join("a.py"), b"").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("a.py"));
    app.config.plugins_enabled = Some(true);
    for id in ["acme.a", "acme.b"] {
        app.config.plugins_active.insert(id.into(), true);
        app.state
            .approve_plugin(id, "1.0.0", &[winc_config::plugin::Permission::Process]);
    }
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));

    let key = stroke("ctrl+alt+shift+f6");
    assert_eq!(app.plugin_key(key, None), Some(PluginKey::Command(1)));
    let rows = app.plugin_key_rows().rows;
    let row = rows
        .iter()
        .find(|row| row.title.starts_with("acme.b"))
        .unwrap();
    assert_eq!(row.keys, [parse_spec("ctrl+alt+shift+f6").unwrap()]);
    let page = &app.settings.listed.plugin_details_page;
    let b = page.iter().find(|row| row.name == "acme.b").unwrap();
    assert!(b.problems.iter().any(|problem| problem.contains("Rust")));
    assert!(!b.problems.iter().any(|problem| problem.contains("Python")));
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_keys_that_type_text_are_refused() {
    let dir = search_folder("plugin-key-typing");
    let plugins = dir.join("plugins");
    let text = r#"{
        "id":"acme.keys","name":"Keys","version":"1.0.0","winc":">=0.2.0",
        "contributes":{"keybindings":[
            {"key":"a","snippet":"A"},{"key":"shift+space","snippet":"S"},
            {"key":"ctrl+alt+shift+f1 b","snippet":"B"}
        ]}
    }"#;
    manifest(&plugins, "keys", text);
    winc_backend::fs::write(dir.join("a.txt"), b"").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("a.txt"));
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme.keys".into(), true);
    app.state.approve_plugin("acme.keys", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    app.close_settings();

    assert_eq!(app.plugin_key(stroke("a"), None), None);
    assert_eq!(app.plugin_key(stroke("shift+space"), None), None);
    assert_eq!(
        app.plugin_key(stroke("ctrl+alt+shift+f1"), None),
        Some(PluginKey::Chord)
    );
    let snippet = t!("completion-kind-snippet");
    let refused = |key: &str| {
        t!(
            "settings-plugin-typing-binding",
            key = key,
            command = snippet
        )
    };
    let problems = &app.settings.listed.plugin_details_page[0].problems;
    assert_eq!(problems, &[refused("a"), refused("shift+space")]);
    delete_for_test(&dir).unwrap();
}
