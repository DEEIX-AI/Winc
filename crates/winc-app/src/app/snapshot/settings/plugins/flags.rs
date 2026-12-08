//! 作为整个参数引用的设置与输入：预览、运行与快照。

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
    assert_eq!(runs[0].command.replace(['\'', '"'], ""), "cc -O2  -o out");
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
