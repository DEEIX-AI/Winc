//! 用户在 `keyboard.shortcuts` 中为插件目标指定的键，「快捷键」页的「插件」一组，以及插件设置页
//! 的「快捷键」一组。

use winc_config::plugin::Permission;

use super::*;
use crate::app::plugins::PluginKey;
use crate::keymap::{Action, KeyCode, Mods, RowId, Stroke, parse_spec};

const ID: &str = "acme.keys";

fn stroke(spec: &str) -> Stroke {
    parse_spec(spec).unwrap().0
}

/// 主修饰键加 `/`：默认的「切换注释」。
fn comment_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd+/"
    } else {
        "ctrl+/"
    }
}

/// 写入插件 `acme.keys`：Build 只在 Rust 文档中可用，各命令和「切换注释」都有插件指定的键，
/// Docs 的键另有不成立的 `when`。
fn write_plugin(dir: &Path) {
    let text = r#"{
        "id":"acme.keys","name":"Acme Keys","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],
        "contributes":{
            "settings":[{"key":"mode","title":"Mode","type":"choice",
                         "options":["off","on"],"default":"off"}],
            "commands":[
                {"id":"build","title":"Build","command":"true","in":"background",
                 "when":{"extensions":["rs"]}},
                {"id":"lint","title":"Lint","command":"true","in":"background"},
                {"id":"docs","title":"Docs","command":"true","in":"background"}
            ],
            "keybindings":[
                {"key":"@COMMENT@","command":"acme.keys.build"},
                {"key":"ctrl+alt+shift+f7","command":"acme.keys.lint"},
                {"key":"ctrl+alt+shift+f8","command":"acme.keys.docs",
                 "when":{"settings":{"mode":"on"}}},
                {"key":"ctrl+alt+shift+f9","command":"toggleComment"}
            ]
        }
    }"#
    .replace("@COMMENT@", comment_key());
    manifest(&dir.join("plugins"), "keys", &text);
}

/// 打开 `file`，开启并批准插件，按 `shortcuts` 设置 `keyboard.shortcuts`。
fn keys_app(dir: &Path, file: &Path, shortcuts: &[(&str, &[&str])], dark: bool) -> App {
    let mut app = app_with(dir, dark);
    app.open_path(file);
    for (id, keys) in shortcuts {
        let keys = keys.iter().map(|key| (*key).to_owned()).collect();
        app.config.shortcuts.insert((*id).to_owned(), keys);
    }
    crate::keymap::install_from(&app.config);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert(ID.into(), true);
    app.state
        .approve_plugin(ID, "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        dir.join("plugins"),
        &[],
        || true,
    ))));
    app
}

/// 返回插件快捷键行中标题以 `suffix` 结尾的一行。
fn plugin_row(app: &App, suffix: &str) -> RowId {
    let rows = app.plugin_key_rows().rows;
    let index = rows.iter().position(|row| row.title.ends_with(suffix));
    RowId::Plugin(index.unwrap_or_else(|| panic!("没有「{suffix}」一行")))
}

fn doc_text(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    doc.text().rope().unwrap().to_string()
}

/// 用户条目整组取代插件为该命令指定的键，原来的键交回默认快捷键。空数组去掉插件的键。用户的键
/// 不受插件条目 `when` 的限制，但仍受命令自身 `when` 的限制。未安装插件的条目原样保留且不报告，
/// 已开启的插件没有提供的目标在该插件的问题中报告。
#[test]
fn user_keys_on_plugin_targets_replace_the_plugin_keys() {
    let dir = search_folder("plugin-user-keys");
    write_plugin(&dir);
    let code = dir.join("code.rs");
    winc_backend::fs::write(&code, b"let x = 1;").unwrap();
    let text = dir.join("notes.txt");
    winc_backend::fs::write(&text, b"plain").unwrap();
    let shortcuts: &[(&str, &[&str])] = &[
        ("acme.keys.build", &["ctrl+alt+shift+f6"]),
        ("acme.keys.lint", &[]),
        ("acme.keys.docs", &["ctrl+alt+shift+f10"]),
        ("other.plugin.run", &["Ctrl+Alt+Shift+F11"]),
        ("acme.keys.missing", &["ctrl+alt+shift+f12"]),
    ];
    let mut app = keys_app(&dir, &code, shortcuts, false);
    app.close_settings();

    assert_eq!(
        app.plugin_key(stroke("ctrl+alt+shift+f6"), None),
        Some(PluginKey::Command(0))
    );
    assert_eq!(app.plugin_key(stroke(comment_key()), None), None);
    assert!(app.on_shortcut(stroke(comment_key())));
    assert_eq!(doc_text(&app), "// let x = 1;");
    assert_eq!(app.plugin_key(stroke("ctrl+alt+shift+f7"), None), None);
    assert_eq!(app.plugin_key(stroke("ctrl+alt+shift+f8"), None), None);
    assert_eq!(
        app.plugin_key(stroke("ctrl+alt+shift+f10"), None),
        Some(PluginKey::Command(2))
    );
    // Build 自身的 `when` 只允许 Rust 文档。
    app.open_path(&text);
    assert_eq!(app.plugin_key(stroke("ctrl+alt+shift+f6"), None), None);

    let problems = &app.settings.listed.plugin_details_page[0].problems;
    let missing = t!(
        "config-shortcut-unknown-command",
        name = "acme.keys.missing"
    );
    assert!(problems.contains(&missing), "{problems:?}");
    assert!(
        !problems
            .iter()
            .any(|problem| problem.contains("other.plugin"))
    );

    app.reset_shortcuts(RowId::Action(Action::Format));
    app.remove_shortcuts(RowId::Action(Action::Format));
    assert_eq!(
        app.config.shortcuts["other.plugin.run"],
        ["Ctrl+Alt+Shift+F11"]
    );
    assert_eq!(app.config.shortcuts["acme.keys.lint"], Vec::<String>::new());
    delete_for_test(&dir).unwrap();
}

/// 「插件」一组中修改一行写入 `keyboard.shortcuts`，恢复默认去掉该条目。插件为内置命令指定的
/// 行不能修改。插件设置页的「快捷键」一组跳到「快捷键」页中的这一行。关闭插件后行不再列出，
/// 条目保留，插件设置页按清单列出各行且不能点击。
#[test]
fn plugin_rows_on_the_shortcuts_page() {
    let dir = search_folder("plugin-key-rows");
    write_plugin(&dir);
    let code = dir.join("code.rs");
    winc_backend::fs::write(&code, b"let x = 1;").unwrap();
    let mut app = keys_app(&dir, &code, &[], false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Keys);
    let headings = app.keys_layout().headings;
    assert!(
        headings
            .iter()
            .any(|(_, title)| *title == t!("cmd-group-plugins"))
    );

    let lint = plugin_row(&app, "Lint");
    let f6 = stroke("ctrl+alt+shift+f6");
    app.start_key_edit(lint, true);
    app.key_edit_stroke(f6);
    app.key_edit_stroke(Stroke {
        key: KeyCode::Enter,
        mods: Mods::NONE,
    });
    assert_eq!(
        app.config.shortcuts["acme.keys.lint"],
        ["ctrl+shift+alt+f7", "ctrl+shift+alt+f6"]
    );
    assert!(app.row_customized(lint));
    assert_eq!(app.plugin_key(f6, None), Some(PluginKey::Command(1)));
    app.reset_shortcuts(lint);
    assert!(!app.config.shortcuts.contains_key("acme.keys.lint"));
    assert_eq!(app.plugin_key(f6, None), None);

    let fixed = plugin_row(&app, Action::ToggleComment.title());
    assert!(app.row_fixed(fixed));
    app.start_key_edit(fixed, true);
    assert!(app.settings.key_edit.is_none());

    app.open_plugin_settings(0);
    let RowId::Plugin(lint_index) = lint else {
        unreachable!();
    };
    let setting = (0..app.settings.listed.plugin_keys[0].lines.len())
        .map(|line| Setting::PluginKey(0, line))
        .find(|&s| app.settings.listed.plugin_key(s).unwrap().row == Some(lint_index))
        .unwrap();
    assert!(app.settings_layout().row(setting).is_some());
    app.settings.selected = setting;
    app.settings_activate();
    assert_eq!(app.settings.selected.page(), SettingsPage::Keys);
    assert_eq!(app.settings.key_spot, Some(lint));
    let keys = app.keys_layout();
    let (rect, _) = keys.rows().find(|(_, row)| row.id == lint).unwrap();
    assert!(rect.y >= keys.list.y && rect.bottom() <= keys.list.bottom());

    app.change_shortcuts(|custom| {
        custom.set_plugin(
            "acme.keys.lint",
            &[parse_spec("ctrl+alt+shift+f6").unwrap()],
            crate::keymap::Os::CURRENT,
        );
    });
    app.config.plugins_active.insert(ID.into(), false);
    app.refresh_plugins();
    assert!(app.keys_layout().plugins.is_empty());
    assert_eq!(
        app.config.shortcuts["acme.keys.lint"],
        ["ctrl+shift+alt+f6"]
    );
    let listed = &app.settings.listed.plugin_keys[0];
    assert!(listed.off);
    assert!(listed.lines.iter().all(|line| line.row.is_none()));
    let lint_line = listed
        .lines
        .iter()
        .find(|l| l.title.ends_with("Lint"))
        .unwrap();
    assert_eq!(lint_line.keys.len(), 1);
    delete_for_test(&dir).unwrap();
}

/// 「快捷键」页的「插件」一组（一行改过的键，一行插件指定、不能修改的键）和插件设置页的
/// 「快捷键」一组，浅色与深色。
#[test]
fn plugin_key_snapshots() {
    let dir = search_folder("plugin-key-snapshots");
    write_plugin(&dir);
    let code = dir.join("code.rs");
    winc_backend::fs::write(&code, b"let x = 1;").unwrap();
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        let shortcuts: &[(&str, &[&str])] = &[("acme.keys.lint", &["ctrl+alt+shift+l"])];
        let mut app = keys_app(&dir, &code, shortcuts, dark);
        app.open_settings();
        app.settings_show_page(SettingsPage::Keys);
        let keys = app.keys_layout();
        app.settings.scroll = keys.max_scroll();
        let fixed = plugin_row(&app, Action::ToggleComment.title());
        let point = settings_point(&app, SettingsPart::KeyRow(fixed));
        app.on_mouse_move(point.0, point.1);
        shoot_if_asked(&mut app, &format!("settings-keys-plugins-{theme}"));
        assert_eq!(app.settings.hover, Some(SettingsPart::KeyRow(fixed)));

        app.open_plugin_settings(0);
        let first = app
            .settings_layout()
            .row(Setting::PluginKey(0, 0))
            .unwrap()
            .row;
        let layout = app.settings_layout();
        app.settings_scroll_by(layout.body.y + 40.0 - first.y);
        shoot_if_asked(&mut app, &format!("settings-plugin-keys-{theme}"));
    }
    delete_for_test(&dir).unwrap();
}
