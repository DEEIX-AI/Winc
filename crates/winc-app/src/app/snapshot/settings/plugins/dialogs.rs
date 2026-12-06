//! 插件声明式模态对话框的交互、保存、命令执行、生命周期与快照测试。

use std::collections::BTreeMap;
use std::sync::Arc;

use winc_config::Json;
use winc_config::plugin::{ButtonLocation, Permission};
use winc_i18n::t;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::plugins::PluginCatalog;
use crate::app::plugins::inputs::{PluginFieldKind, PluginInputMode};
use crate::layout::PluginInputPart;

fn dialog_manifest() -> &'static str {
    r#"{
        "id": "acme.builder",
        "name": "Acme Builder",
        "version": "1.0.0",
        "winc": ">=0.2.0",
        "permissions": [{"kind": "process", "command": "clang++"}],
        "contributes": {
            "settings": [
                {"key": "optimize", "title": "Optimize", "type": "choice", "options": ["Debug", "ReleaseSafe", "ReleaseFast"], "default": "Debug"},
                {"key": "jobs", "title": "Parallel jobs", "type": "number", "default": 4},
                {"key": "verbose", "title": "Verbose output", "type": "boolean", "default": false}
            ],
            "inputs": [
                {"key": "target", "title": "Target name", "type": "text", "default": "app"},
                {"key": "threads", "title": "Build threads", "type": "number", "default": "${setting:jobs}", "min": 1, "max": 32},
                {"key": "extra", "title": "Extra flag", "type": "text", "default": "-Wall"}
            ],
            "commands": [
                {
                    "id": "build",
                    "title": "Builder: Build",
                    "command": "clang++",
                    "args": ["-O=${setting:optimize}", "-j${input:threads}", "-DTARGET=${input:target}", "-V=${setting:verbose}"],
                    "in": "terminal"
                },
                {
                    "id": "clean",
                    "title": "Builder: Clean",
                    "command": "clang++",
                    "args": ["--clean", "${input:target}"],
                    "in": "terminal"
                }
            ],
            "dialogs": [
                {
                    "id": "default-footer",
                    "title": "Default Footer",
                    "description": "Adjust build defaults",
                    "fields": ["optimize", "jobs", "verbose", "target", "threads"]
                },
                {
                    "id": "build-panel",
                    "title": "Build Panel",
                    "description": "Configure and run the project build",
                    "fields": [
                        "optimize",
                        {"title": "Clean workspace", "description": "Remove previous output", "label": "Clean Now", "command": "acme.builder.clean"},
                        "jobs",
                        "target",
                        "threads"
                    ],
                    "footer": {
                        "left": {"title": "Select All", "command": "selectAll"},
                        "right": [
                            {"action": "apply"},
                            {"title": "Build", "command": "acme.builder.build"}
                        ]
                    }
                },
                {
                    "id": "broken-cmd",
                    "title": "Broken",
                    "fields": ["optimize"],
                    "footer": {
                        "right": [{"title": "Missing", "command": "acme.builder.nope"}]
                    }
                }
            ],
            "buttons": [
                {"command": "dialog:acme.builder.default-footer", "where": "statusBar", "title": "Defaults"},
                {"command": "dialog:acme.builder.build-panel", "where": "statusBar", "title": "Build Panel"},
                {"command": "dialog:acme.builder.missing", "where": "statusBar", "title": "Missing"}
            ]
        }
    }"#
}

fn setup_builder_app(dir: &Path, dark: bool) -> App {
    let plugins = dir.join("plugins");
    manifest(&plugins, "builder", dialog_manifest());
    let main_cpp = dir.join("main.cpp");
    winc_backend::fs::write(&main_cpp, b"int main() { return 0; }\n").unwrap();

    let mut app = app_with(dir, dark);
    app.open_path(&main_cpp);
    app.config.plugins_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config
        .plugins_active
        .insert("acme.builder".into(), true);
    app.state.approve_plugin(
        "acme.builder",
        "1.0.0",
        &[Permission::Program("clang++".into())],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    app
}

fn center(rect: cpui_render::Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn set_field_text(app: &mut App, key: &str, value: &str) {
    let index = app
        .overlays
        .plugin_input
        .as_ref()
        .unwrap()
        .fields
        .iter()
        .position(|field| field.spec.key == key)
        .unwrap();
    let dialog = app.overlays.plugin_input.as_mut().unwrap();
    dialog.focus = PluginInputPart::Field(index);
    dialog.fields[index].text.set_text(value);
    app.plugin_input_field_changed();
}

#[test]
fn plugin_dialog_open_apply_validation_escape_and_commands() {
    let dir = search_folder("plugin-dialogs-flow");
    let mut app = setup_builder_app(&dir, false);
    let root = app.editor.root().unwrap().to_path_buf();

    // 不存在的命令与缺失的 dialog: 引用都在插件详情中报告问题。
    let details = &app.settings.listed.plugin_expanded_details[0];
    assert!(details.contains("acme.builder.nope"));
    assert!(details.contains("dialog:acme.builder.missing"));

    // 预先写入 config.json 设置值与 state.json 记住值（含不在对话框内的 extra）。
    app.config.plugins_settings.insert(
        "acme.builder".into(),
        BTreeMap::from([
            ("optimize".into(), Json::String("ReleaseSafe".into())),
            ("jobs".into(), Json::Number(8.0)),
        ]),
    );
    app.state.remember_plugin_inputs(
        Some(&root),
        "acme.builder",
        BTreeMap::from([
            ("target".into(), Json::String("saved-app".into())),
            ("extra".into(), Json::String("-Werror".into())),
        ]),
        true,
    );
    app.refresh_plugins();

    // 通过状态栏的 dialog: 按钮打开默认底部对话框，并验证初值与分组。
    paint(&mut app);
    assert_eq!(app.hits.plugin_status.len(), 2);
    let defaults_rect = app.hits.plugin_status[0].0;
    app.pointer.mouse = center(defaults_rect);
    app.press_plugin_button(ButtonLocation::StatusBar, 0);
    assert!(app.release_plugin_button());
    assert!(app.overlays.plugin_input.is_some());
    {
        let dialog = app.overlays.plugin_input.as_ref().unwrap();
        assert_eq!(dialog.fields[0].choice, "ReleaseSafe");
        assert_eq!(dialog.fields[1].text.text(), "8");
        assert!(!dialog.fields[2].checked);
        assert_eq!(dialog.fields[3].text.text(), "saved-app");
        assert_eq!(dialog.fields[4].text.text(), "8");
        let PluginInputMode::Dialog(state) = &dialog.mode else {
            panic!("预期声明式对话框模式");
        };
        assert_eq!(state.groups.len(), 2);
        assert_eq!(state.groups[0].title, t!("settings-plugin-global"));
        assert_eq!(state.groups[1].title, t!("settings-plugin-dialog-project"));
        assert!(!state.footer_has_left);
        assert_eq!(state.footer.len(), 1);
        assert_eq!(state.footer[0].title, t!("settings-plugin-dialog-apply"));
        assert!(state.footer[0].primary);
    }
    let layout = app.plugin_input_layout();
    assert!(layout.cancel.x < layout.footer_buttons[0].x);
    assert_eq!(layout.footer_buttons.len(), 1);

    // 修改字段后按 Escape，关闭对话框且丢弃修改。
    set_field_text(&mut app, "target", "discarded");
    set_field_text(&mut app, "jobs", "12");
    app.plugin_input_key(&Key::Named(NamedKey::Escape));
    assert!(app.overlays.plugin_input.is_none());
    assert_eq!(
        app.config
            .plugins_settings
            .get("acme.builder")
            .and_then(|m| m.get("jobs")),
        Some(&Json::Number(8.0))
    );
    assert_eq!(
        app.state
            .plugin_inputs(Some(&root), "acme.builder")
            .and_then(|m| m.get("target")),
        Some(&Json::String("saved-app".into()))
    );

    // 打开带自定义底部的 Build Panel，验证非法值同时阻止应用与命令按钮。
    let panel_rect = app.hits.plugin_status[1].0;
    app.pointer.mouse = center(panel_rect);
    app.press_plugin_button(ButtonLocation::StatusBar, 1);
    assert!(app.release_plugin_button());
    assert!(app.overlays.plugin_input.is_some());
    set_field_text(&mut app, "threads", "99");
    let layout = app.plugin_input_layout();
    click(&mut app, center(layout.footer_buttons[1]));
    assert!(app.overlays.plugin_input.is_some());
    click(&mut app, center(layout.footer_buttons[2]));
    assert!(app.overlays.plugin_input.is_some());
    assert!(app.terminal.queued_run_configs().is_empty());

    // 填写有效值并点击应用：改回默认值的设置被移除，项目记住值按覆盖规则写入并保留 extra，
    // 且对话框保持打开。
    app.choose_plugin_input_option(0, 0);
    set_field_text(&mut app, "jobs", "6");
    set_field_text(&mut app, "target", "app");
    set_field_text(&mut app, "threads", "6");
    let layout = app.plugin_input_layout();
    click(&mut app, center(layout.footer_buttons[1]));
    assert!(app.overlays.plugin_input.is_some());
    let saved_settings = app.config.plugins_settings.get("acme.builder").unwrap();
    assert!(!saved_settings.contains_key("optimize"));
    assert_eq!(saved_settings.get("jobs"), Some(&Json::Number(6.0)));
    let saved_inputs = app
        .state
        .plugin_inputs(Some(&root), "acme.builder")
        .unwrap();
    assert!(!saved_inputs.contains_key("target"));
    assert!(!saved_inputs.contains_key("threads"));
    assert_eq!(
        saved_inputs.get("extra"),
        Some(&Json::String("-Werror".into()))
    );

    // 点击底部命令按钮 Build：应用新值、关闭对话框并排队执行命令。
    app.choose_plugin_input_option(0, 2);
    set_field_text(&mut app, "target", "release-bin");
    set_field_text(&mut app, "threads", "10");
    let layout = app.plugin_input_layout();
    click(&mut app, center(layout.footer_buttons[2]));
    assert!(app.overlays.plugin_input.is_none());
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].args,
        ["-O=ReleaseFast", "-j10", "-DTARGET=release-bin", "-V=false"]
    );
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_dialog_button_row_tab_palette_and_removal() {
    let dir = search_folder("plugin-dialogs-palette");
    let mut app = setup_builder_app(&dir, false);
    let root = app.editor.root().unwrap().to_path_buf();

    // 命令面板列出「<插件名>: <对话框标题>」，选中后打开对话框。
    app.open_palette();
    app.overlays
        .picker
        .input
        .set_text(">Acme Builder: Build Panel");
    app.palette_refresh();
    let expected = t!(
        "settings-plugin-dialog-palette",
        name = "Acme Builder",
        title = "Build Panel"
    );
    let pos = app
        .overlays
        .picker
        .hits
        .iter()
        .position(|&hit| {
            app.palette_plugin_row(hit)
                .is_some_and(|(title, _)| title == expected)
        })
        .unwrap();
    app.overlays.picker.selected = pos;
    app.palette_accept();
    assert!(app.overlays.plugin_input.is_some());

    // 修改输入值，再按 Tab 移到位于分组中间的按钮行，按 Enter 应用、关闭并执行对应命令。
    set_field_text(&mut app, "target", "clean-target");
    let button_row = app
        .overlays
        .plugin_input
        .as_ref()
        .unwrap()
        .fields
        .iter()
        .position(|field| matches!(field.kind, PluginFieldKind::Button { .. }))
        .unwrap();
    app.overlays.plugin_input.as_mut().unwrap().focus = PluginInputPart::Field(0);
    for _ in 0..button_row {
        app.plugin_input_key(&Key::Named(NamedKey::Tab));
    }
    assert_eq!(
        app.overlays.plugin_input.as_ref().unwrap().focus,
        PluginInputPart::Field(button_row)
    );
    app.plugin_input_key(&Key::Named(NamedKey::Enter));
    assert!(app.overlays.plugin_input.is_none());
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, ["--clean", "clean-target"]);
    assert_eq!(
        app.state
            .plugin_inputs(Some(&root), "acme.builder")
            .and_then(|m| m.get("target")),
        Some(&Json::String("clean-target".into()))
    );

    // 再次打开对话框后移除插件，对话框应立即关闭。
    app.open_palette();
    app.overlays
        .picker
        .input
        .set_text(">Acme Builder: Build Panel");
    app.palette_refresh();
    let pos = app
        .overlays
        .picker
        .hits
        .iter()
        .position(|&hit| {
            app.palette_plugin_row(hit)
                .is_some_and(|(title, _)| title == expected)
        })
        .unwrap();
    app.overlays.picker.selected = pos;
    app.palette_accept();
    assert!(app.overlays.plugin_input.is_some());

    // 底部左侧内置关闭按钮始终存在且可关闭对话框。
    let close_rect = app.plugin_input_layout().cancel;
    click(&mut app, center(close_rect));
    assert!(app.overlays.plugin_input.is_none());

    app.open_plugin_dialog(1, crate::app::plugins::PluginTarget::Active);
    assert!(app.overlays.plugin_input.is_some());
    let empty_plugins = dir.join("empty-plugins");
    winc_backend::fs::create_dir_all(&empty_plugins).unwrap();
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        empty_plugins,
        &[],
        || true,
    ))));
    assert!(app.overlays.plugin_input.is_none());

    delete_for_test(&dir).unwrap();
}

fn full_snapshot_manifest() -> &'static str {
    r#"{
        "id": "acme.studio",
        "name": "Build Studio",
        "version": "1.0.0",
        "winc": ">=0.2.0",
        "permissions": [{"kind": "process", "command": "clang++"}],
        "contributes": {
            "settings": [
                {"key": "compiler", "title": "Compiler", "description": "Executable name", "type": "string", "default": "clang++"},
                {"key": "jobs", "title": "Parallel jobs", "type": "number", "default": 8},
                {"key": "ccache", "title": "Use ccache", "type": "boolean", "default": true},
                {"key": "profile", "title": "Profile", "type": "choice", "options": ["Debug", "Release", "RelWithDebInfo"], "default": "RelWithDebInfo"}
            ],
            "inputs": [
                {"key": "target", "title": "Target name", "type": "text", "placeholder": "app", "default": "demo"},
                {"key": "level", "title": "Opt level", "type": "number", "default": 2, "min": 0, "max": 3},
                {"key": "strip", "title": "Strip symbols", "type": "boolean", "default": false},
                {"key": "std", "title": "Standard", "type": "choice", "options": ["c++17", "c++20", "c++23"], "default": "c++20"},
                {"key": "output", "title": "Output path", "type": "saveFile", "default": "build/demo"}
            ],
            "commands": [
                {"id": "check", "title": "Check", "command": "clang++", "args": ["--version"], "in": "terminal"},
                {"id": "clean", "title": "Clean", "command": "clang++", "args": ["--clean"], "in": "terminal"},
                {"id": "test", "title": "Test", "command": "clang++", "args": ["--test"], "in": "terminal"},
                {"id": "build", "title": "Build", "command": "clang++", "args": ["--build"], "in": "terminal"}
            ],
            "dialogs": [
                {
                    "id": "studio",
                    "title": "Build Configuration",
                    "description": "Manage global toolchain settings and project build options",
                    "fields": [
                        "compiler",
                        "jobs",
                        "ccache",
                        "profile",
                        {"title": "Toolchain check", "description": "Verify compiler availability", "label": "Check", "command": "acme.studio.check"},
                        "target",
                        "level",
                        "strip",
                        "std",
                        "output",
                        {"title": "Clean output", "description": "Remove build directory", "label": "Clean", "command": "acme.studio.clean"}
                    ],
                    "footer": {
                        "left": {"title": "Clean", "command": "acme.studio.clean"},
                        "right": [
                            {"action": "apply"},
                            {"title": "Test", "command": "acme.studio.test"},
                            {"title": "Build", "command": "acme.studio.build"}
                        ]
                    }
                }
            ]
        }
    }"#
}

#[test]
fn plugin_dialog_full_snapshot() {
    let dir = search_folder("plugin-dialog-snapshot");
    let plugins = dir.join("plugins");
    manifest(&plugins, "studio", full_snapshot_manifest());
    let main_cpp = dir.join("main.cpp");
    winc_backend::fs::write(&main_cpp, b"int main() { return 0; }\n").unwrap();

    for (dark, name) in [
        (false, "plugin-dialog-full-light"),
        (true, "plugin-dialog-full-dark"),
    ] {
        let mut app = app_with(&dir, dark);
        app.open_path(&main_cpp);
        app.config.plugins_enabled = Some(true);
        app.config.terminal_enabled = Some(true);
        app.config.plugins_active.insert("acme.studio".into(), true);
        app.state.approve_plugin(
            "acme.studio",
            "1.0.0",
            &[Permission::Program("clang++".into())],
        );
        app.receive_plugins(Some(Arc::new(PluginCatalog::load(
            plugins.clone(),
            &[],
            || true,
        ))));
        assert!(app.open_plugin_dialog(0, crate::app::plugins::PluginTarget::Active));
        let layout = app.plugin_input_layout();
        assert_eq!(layout.groups.len(), 2);
        assert_eq!(layout.rows.len(), 11);
        assert!(layout.description.is_some());
        assert_eq!(layout.footer_buttons.len(), 4);
        assert!(layout.max_scroll > 0.0);
        shoot_if_asked(&mut app, name);
    }
    delete_for_test(&dir).unwrap();
}
