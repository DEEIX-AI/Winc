//! 作为整个参数引用的设置与输入以及多选：预览、运行与快照。

use std::sync::Arc;

use winc_config::Json;
use winc_config::plugin::Permission;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::plugins::PluginCatalog;
use crate::layout::PluginInputPart;

const MANIFEST: &str = r#"{
    "id": "acme.cc", "name": "CC", "version": "1.0.0", "winc": ">=0.2.0",
    "permissions": [{"kind": "process", "command": "cc"}],
    "contributes": {
        "settings": [
            {"key": "opt", "title": "Optimize", "type": "boolean", "default": true,
             "flag": "-O2", "offFlag": ["-O0", "-g"]}
        ],
        "inputs": [
            {"key": "verbose", "title": "Verbose", "type": "boolean", "default": true,
             "flag": ["-v", "--trace"]},
            {"key": "std", "title": "Standard", "type": "choice", "default": "",
             "options": ["", "c11"], "optionLabels": ["Default", "C11"]},
            {"key": "name", "title": "Name", "type": "text", "default": "a b"}
        ],
        "commands": [
            {"id": "build", "title": "CC: Build", "in": "terminal",
             "command": "cc ${setting:opt} ${input:verbose} -o out",
             "args": ["${input:verbose}", "${input:std}", "${input:name}"]}
        ]
    }
}"#;

/// 打开文件并载入插件，`saved` 为已保存的设置值。
fn setup(dir: &Path, saved: &[(&str, Json)]) -> App {
    let plugins = dir.join("plugins");
    manifest(&plugins, "cc", MANIFEST);
    let main = dir.join("main.c");
    winc_backend::fs::write(&main, b"int main(void) { return 0; }\n").unwrap();
    let mut app = app_with(dir, false);
    app.open_path(&main);
    app.config.plugins_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config.plugins_active.insert("acme.cc".into(), true);
    for (key, value) in saved {
        let values = app.config.plugins_settings.entry("acme.cc".into());
        values.or_default().insert((*key).into(), value.clone());
    }
    app.state
        .approve_plugin("acme.cc", "1.0.0", &[Permission::Program("cc".into())]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    app
}

fn preview(app: &App) -> String {
    let dialog = app.overlays.plugin_input.as_ref().unwrap();
    dialog.command_preview().unwrap()
}

#[test]
fn whole_arguments_expand_in_the_preview_and_the_run() {
    let dir = search_folder("plugin-boolean-flags");
    let mut app = setup(&dir, &[]);
    assert!(app.run_plugin_command(0));
    assert_eq!(
        preview(&app),
        r#"cc -O2 -v --trace -o out -v --trace "a b""#
    );
    let dialog = app.overlays.plugin_input.as_mut().unwrap();
    let verbose = (dialog.fields.iter()).position(|field| field.spec.key == "verbose");
    dialog.focus = PluginInputPart::Field(verbose.unwrap());
    assert!(app.plugin_input_key(&Key::Named(NamedKey::Space)));
    assert_eq!(preview(&app), r#"cc -O2 -o out "a b""#);
    app.submit_plugin_input();
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, ["a b"]);
    let args = program_args(&runs[0].command, "cc").unwrap();
    assert_eq!(args.replace(['\'', '"'], ""), "-O2  -o out");
    delete_for_test(&dir).unwrap();

    let dir = search_folder("plugin-boolean-off-flags");
    let mut app = setup(&dir, &[("opt", Json::Bool(false))]);
    assert!(app.run_plugin_command(0));
    assert_eq!(
        preview(&app),
        r#"cc -O0 -g -v --trace -o out -v --trace "a b""#
    );
    delete_for_test(&dir).unwrap();
}

const LINT: &str = r#"{
    "id": "acme.lint", "name": "Lint", "version": "1.0.0", "winc": ">=0.2.0",
    "permissions": [{"kind": "process", "command": "lint"}],
    "contributes": {
        "settings": [
            {"key": "warn", "title": "Warnings", "type": "flags", "default": ["-Wextra", "-Wall"],
             "options": ["-Wall", "-Wextra", "-Werror"], "optionLabels": ["All", "Extra", "Errors"],
             "description": "Warnings passed to every run."}
        ],
        "inputs": [
            {"key": "extra", "title": "Extra", "type": "flags", "default": "${setting:warn}",
             "options": ["-Wall", "-Wextra", "-Werror"], "optionLabels": ["All", "Extra", "Errors"]}
        ],
        "commands": [
            {"id": "check", "title": "Lint: Check", "in": "terminal",
             "command": "lint ${setting:warn} ${input:extra} ."},
            {"id": "direct", "title": "Lint: Direct", "in": "terminal", "shell": false,
             "command": "lint", "args": ["${input:extra}", "${setting:warn}", "."]}
        ]
    }
}"#;

/// 载入多选插件，`saved` 为已保存的设置值。
fn setup_lint(dir: &Path, dark: bool, saved: &[(&str, Json)]) -> App {
    let plugins = dir.join("plugins");
    manifest(&plugins, "lint", LINT);
    let main = dir.join("main.c");
    winc_backend::fs::write(&main, b"int main(void) { return 0; }\n").unwrap();
    let mut app = app_with(dir, dark);
    app.open_path(&main);
    app.config.plugins_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config.plugins_active.insert("acme.lint".into(), true);
    for (key, value) in saved {
        let values = app.config.plugins_settings.entry("acme.lint".into());
        values.or_default().insert((*key).into(), value.clone());
    }
    app.state
        .approve_plugin("acme.lint", "1.0.0", &[Permission::Program("lint".into())]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    app
}

/// 由字符串组成的 JSON 数组。
fn strings(items: &[&str]) -> Json {
    Json::Array(
        items
            .iter()
            .map(|item| Json::String((*item).into()))
            .collect(),
    )
}

/// 把输入对话框的焦点移到键为 `key` 的字段。
fn focus_field(app: &mut App, key: &str) -> usize {
    let dialog = app.overlays.plugin_input.as_mut().unwrap();
    let index = (dialog.fields.iter()).position(|field| field.spec.key == key);
    dialog.focus = PluginInputPart::Field(index.unwrap());
    index.unwrap()
}

#[test]
fn flags_expand_in_options_order_in_shell_and_direct_runs() {
    let dir = search_folder("plugin-flags-runs");
    let mut app = setup_lint(&dir, false, &[("warn", strings(&["-Werror", "-Wall"]))]);
    assert!(app.run_plugin_command(0));
    assert_eq!(preview(&app), "lint -Wall -Werror -Wall -Werror .");
    focus_field(&mut app, "extra");
    assert!(app.plugin_input_key(&Key::Named(NamedKey::Space)));
    assert_eq!(preview(&app), "lint -Wall -Werror -Werror .");
    app.overlays.plugin_input.as_mut().unwrap().remember = true;
    let root = app.overlays.plugin_input.as_ref().unwrap().project.clone();
    app.submit_plugin_input();
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 1);
    let args = program_args(&runs[0].command, "lint").unwrap();
    assert_eq!(args.replace(['\'', '"'], ""), "-Wall -Werror -Werror .");
    let saved = app
        .state
        .plugin_inputs(root.as_deref(), "acme.lint")
        .unwrap();
    assert_eq!(saved.get("extra"), Some(&strings(&["-Werror"])));

    // 已记住的多选不再打开对话框，直接启动时每个选项是一个参数。
    assert!(app.run_plugin_command(1));
    assert!(app.overlays.plugin_input.is_none());
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 2);
    assert_eq!(program_args(&runs[1].command, "lint"), Some(""));
    assert_eq!(runs[1].args, ["-Werror", "-Wall", "-Werror", "."]);
    delete_for_test(&dir).unwrap();
}

#[test]
fn flags_toggle_as_checkbox_groups_in_the_dialog_and_settings() {
    let dir = search_folder("plugin-flags-checks");
    for (dark, dialog_name, page_name) in [
        (
            false,
            "plugin-flags-dialog-light",
            "plugin-flags-settings-light",
        ),
        (
            true,
            "plugin-flags-dialog-dark",
            "plugin-flags-settings-dark",
        ),
    ] {
        let mut app = setup_lint(&dir, dark, &[]);
        assert!(app.run_plugin_command(0));
        assert_eq!(preview(&app), "lint -Wall -Wextra -Wall -Wextra .");
        let index = focus_field(&mut app, "extra");
        app.focus = Focus::PluginInput;
        // 上下键在选项之间移动，到首尾后停止，空格勾选焦点所在的选项。
        for _ in 0..3 {
            assert!(app.plugin_input_key(&Key::Named(NamedKey::ArrowDown)));
        }
        assert!(app.plugin_input_key(&Key::Named(NamedKey::Space)));
        assert_eq!(preview(&app), "lint -Wall -Wextra -Wall -Wextra -Werror .");
        let control = app.plugin_input_layout().rows[index].control;
        let option = crate::layout::plugin_input_option(control, 1);
        click(&mut app, (option.x + 30.0, option.y + option.h / 2.0));
        assert_eq!(preview(&app), "lint -Wall -Wextra -Wall -Werror .");
        let dialog = app.overlays.plugin_input.as_ref().unwrap();
        assert_eq!(dialog.fields[index].option, 1);
        assert_eq!(dialog.fields[index].picked, ["-Wall", "-Werror"]);
        shoot_if_asked(&mut app, dialog_name);
        app.overlays.plugin_input.as_mut().unwrap().remember = true;
        app.submit_plugin_input();

        // 记住的值在设置页中按选项的标签列出。
        let listed = &app.settings.listed.plugin_inputs[0].remembered;
        let label = ["All", "Errors"].join(t!("settings-list-separator"));
        assert_eq!(listed, &[("Extra".to_owned(), label)]);

        app.open_plugin_settings(0);
        let row = Setting::PluginValue(0, 0, SettingType::Flags);
        let point = settings_point(&app, SettingsPart::Check(row, 2));
        click(&mut app, point);
        assert!(app.settings.changed.contains(&row));
        // 取消再勾选第一个选项后，写入的值仍按选项的顺序排列。
        app.settings.check = 0;
        app.settings_activate();
        app.settings_activate();
        let saved = &app.config.plugins_settings["acme.lint"]["warn"];
        assert_eq!(saved, &strings(&["-Wall", "-Wextra", "-Werror"]));
        app.settings_move(true);
        assert_eq!((app.settings.selected, app.settings.check), (row, 1));
        app.settings_activate();
        let saved = &app.config.plugins_settings["acme.lint"]["warn"];
        assert_eq!(saved, &strings(&["-Wall", "-Werror"]));
        shoot_if_asked(&mut app, page_name);
    }
    delete_for_test(&dir).unwrap();
}

/// 插件更新删去了一个选项：保存的设置和记住的输入只略去这一项，其余勾选的项照常代入。
#[test]
fn a_removed_option_drops_only_itself_from_saved_flags() {
    let dir = search_folder("plugin-flags-removed");
    let saved = strings(&["-Werror", "-Wgone", "-Wall"]);
    let mut app = setup_lint(&dir, false, &[("warn", saved)]);
    let root = app.editor.root().map(Path::to_path_buf);
    let remembered = [("extra".to_owned(), strings(&["-Wgone", "-Wextra"]))];
    (app.state).remember_plugin_inputs(root.as_deref(), "acme.lint", remembered.into(), true);
    assert!(app.run_plugin_command(1));
    assert!(app.overlays.plugin_input.is_none());
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs[0].args, ["-Wextra", "-Wall", "-Werror", "."]);
    delete_for_test(&dir).unwrap();
}
