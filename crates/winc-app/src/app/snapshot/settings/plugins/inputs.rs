//! 插件运行时输入对话框、记住值、入口与快照测试。

use std::collections::BTreeMap;
use std::sync::Arc;

use winc_config::plugin::{ButtonLocation, Permission};
use winc_i18n::t;
use winit::keyboard::ModifiersState;

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::plugins::{PluginCatalog, PluginTarget};
use crate::layout::{PluginInputPart, Setting, SettingsPage};

fn cpp_manifest() -> &'static str {
    r#"{
        "id": "acme.cpp",
        "name": "C++ Tools",
        "version": "1.0.0",
        "winc": ">=0.2.0",
        "permissions": [{"kind": "process", "command": "clang++"}],
        "contributes": {
            "inputs": [
                {"key": "output", "title": "Output file", "type": "saveFile", "default": "build/${file:stem}"},
                {"key": "std", "title": "C++ standard", "type": "choice", "options": ["c++17", "c++20", "c++23"], "default": "c++20"},
                {"key": "include", "title": "Include folder", "type": "folder", "required": false},
                {"key": "source", "title": "Main file", "type": "file", "extensions": ["c", "cpp", "cc"]},
                {"key": "jobs", "title": "Parallel jobs", "type": "number", "default": 4, "min": 1, "max": 64},
                {"key": "debug", "title": "Debug symbols", "type": "boolean", "default": true},
                {"key": "target", "title": "Target name", "type": "text", "placeholder": "app", "description": "Binary target name"},
                {"key": "message", "title": "Message", "type": "text", "remember": false}
            ],
            "commands": [
                {
                    "id": "compile",
                    "title": "C++: Compile",
                    "command": "clang++",
                    "args": [
                        "${input:source}",
                        "-std=${input:std}",
                        "-I${input:include}",
                        "-o", "${input:output}",
                        "-j${input:jobs}",
                        "-DDEBUG=${input:debug}",
                        "-DTARGET=${input:target}"
                    ],
                    "in": "terminal"
                },
                {
                    "id": "compile-all",
                    "title": "C++: Compile All",
                    "command": "clang++",
                    "args": [
                        "${input:source}",
                        "-std=${input:std}",
                        "-I${input:include}",
                        "-o", "${input:output}",
                        "-j${input:jobs}",
                        "-DDEBUG=${input:debug}",
                        "-DTARGET=${input:target}",
                        "-DMSG=${input:message}"
                    ],
                    "in": "terminal"
                },
                {
                    "id": "folder-build",
                    "title": "C++: Build Folder",
                    "command": "clang++",
                    "args": ["${file:path}", "${file:name}", "${input:target}"],
                    "cwd": "${file:dir}",
                    "in": "terminal"
                }
            ],
            "menus": [
                {"command": "acme.cpp.folder-build", "where": ["folder"]}
            ],
            "buttons": [
                {"command": "acme.cpp.compile", "where": "statusBar", "title": "Compile"}
            ]
        }
    }"#
}

fn setup_cpp_app(dir: &Path, dark: bool) -> App {
    let plugins = dir.join("plugins");
    manifest(&plugins, "cpp", cpp_manifest());
    let src_dir = dir.join("src");
    let inc_dir = dir.join("include");
    winc_backend::fs::create_dir_all(&src_dir).unwrap();
    winc_backend::fs::create_dir_all(&inc_dir).unwrap();
    let main_cpp = src_dir.join("main.cpp");
    let note_txt = src_dir.join("note.txt");
    winc_backend::fs::write(&main_cpp, b"int main() { return 0; }\n").unwrap();
    winc_backend::fs::write(&note_txt, b"notes\n").unwrap();

    let mut app = app_with(dir, dark);
    app.open_path(&main_cpp);
    app.config.plugins_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config.plugins_active.insert("acme.cpp".into(), true);
    app.state.approve_plugin(
        "acme.cpp",
        "1.0.0",
        &[Permission::Program("clang++".into())],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    app
}

fn set_dialog_field(app: &mut App, key: &str, value: &str) {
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
fn plugin_inputs_dialog_remember_validation_alt_and_substitution() {
    let dir = search_folder("plugin-inputs-flow");
    let mut app = setup_cpp_app(&dir, false);
    let root = app.editor.root().unwrap().to_path_buf();

    // 运行引用输入的命令打开对话框，且展开默认变量。
    assert!(app.run_plugin_command(0));
    assert!(app.overlays.plugin_input.is_some());
    assert_eq!(app.focus, Focus::PluginInput);
    {
        let dialog = app.overlays.plugin_input.as_ref().unwrap();
        assert_eq!(dialog.fields[0].text.text(), "build/main");
        assert!(!dialog.all_valid());
    }

    // 校验数值越界、文件扩展名不符、目录不存在。
    set_dialog_field(&mut app, "jobs", "99");
    assert!(
        app.overlays.plugin_input.as_ref().unwrap().fields[4]
            .visible_error()
            .is_some()
    );
    set_dialog_field(&mut app, "source", "src/note.txt");
    assert!(
        app.overlays.plugin_input.as_ref().unwrap().fields[3]
            .visible_error()
            .is_some()
    );
    set_dialog_field(&mut app, "include", "missing-dir");
    assert!(
        app.overlays.plugin_input.as_ref().unwrap().fields[2]
            .visible_error()
            .is_some()
    );
    app.submit_plugin_input();
    assert!(app.overlays.plugin_input.is_some());
    assert!(app.terminal.queued_run_configs().is_empty());

    // 填写真实有效值并勾选记住后运行，校验相对路径解析为绝对路径。
    set_dialog_field(&mut app, "include", "include");
    set_dialog_field(&mut app, "source", "src/main.cpp");
    set_dialog_field(&mut app, "jobs", "8");
    set_dialog_field(&mut app, "target", "demo");
    // 底部预览按当前的值代入，路径保持输入框中的写法。
    let preview = app
        .overlays
        .plugin_input
        .as_ref()
        .unwrap()
        .command_preview();
    let expected = "clang++ src/main.cpp -std=c++20 -Iinclude -o build/main -j8 -DDEBUG=true \
                    -DTARGET=demo";
    assert_eq!(preview.as_deref(), Some(expected));
    app.overlays.plugin_input.as_mut().unwrap().remember = true;
    app.submit_plugin_input();
    assert!(app.overlays.plugin_input.is_none());
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 1);
    let ran = runs[0];
    assert_eq!(
        ran.args,
        [
            root.join("src")
                .join("main.cpp")
                .to_string_lossy()
                .into_owned(),
            "-std=c++20".to_owned(),
            format!("-I{}", root.join("include").to_string_lossy()),
            "-o".to_owned(),
            root.join("build")
                .join("main")
                .to_string_lossy()
                .into_owned(),
            "-j8".to_owned(),
            "-DDEBUG=true".to_owned(),
            "-DTARGET=demo".to_owned(),
        ]
    );

    // 再次运行时所有字段均已记住且有效，直接跳过对话框。
    assert!(app.run_plugin_command(0));
    assert!(app.overlays.plugin_input.is_none());
    assert_eq!(app.terminal.queued_run_configs().len(), 2);

    // 按住 ⌥ 在命令面板与按钮上强制打开对话框。
    app.open_palette();
    app.overlays.picker.input.set_text(">C++: Compile");
    app.palette_refresh();
    let compile_pos = app
        .overlays
        .picker
        .hits
        .iter()
        .position(|&hit| {
            app.palette_plugin_row(hit)
                .is_some_and(|(title, _)| title == "C++: Compile")
        })
        .unwrap();
    app.overlays.picker.selected = compile_pos;
    app.pointer.modifiers = ModifiersState::ALT;
    app.palette_accept();
    assert!(app.overlays.plugin_input.is_some());
    assert!(app.overlays.plugin_input.as_ref().unwrap().remember);
    app.close_plugin_input();

    // 按钮按住 ⌥ 同样强制打开对话框。
    paint(&mut app);
    assert!(!app.hits.plugin_status.is_empty());
    let rect = app.hits.plugin_status[0].0;
    app.pointer.mouse = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.press_plugin_button(ButtonLocation::StatusBar, 0);
    assert!(app.release_plugin_button());
    assert!(app.overlays.plugin_input.is_some());
    app.close_plugin_input();
    app.pointer.modifiers = ModifiersState::empty();

    // 含 remember: false 的命令始终弹出对话框。
    assert!(app.run_plugin_command(1));
    assert!(app.overlays.plugin_input.is_some());
    app.close_plugin_input();

    // 记住的目录被删除后，重新打开对话框并标记该字段错误。
    delete_for_test(&root.join("include")).unwrap();
    assert!(app.run_plugin_command(0));
    let dialog = app.overlays.plugin_input.as_ref().unwrap();
    assert!(dialog.fields[2].visible_error().is_some());
    assert!(!dialog.all_valid());
    app.close_plugin_input();

    delete_for_test(&dir).unwrap();
}

fn linked_manifest() -> &'static str {
    r#"{
        "id": "acme.linked",
        "name": "Linked Tools",
        "version": "1.0.0",
        "winc": ">=0.2.0",
        "permissions": [{"kind": "process", "command": "clang++"}],
        "contributes": {
            "settings": [
                {"key": "flags", "title": "Flags", "type": "string", "default": "-O2"},
                {"key": "jobs", "title": "Jobs", "type": "number", "default": 4},
                {"key": "debug", "title": "Debug", "type": "boolean", "default": false},
                {"key": "std", "title": "Standard", "type": "choice", "options": ["c++17", "c++20"], "default": "c++17"}
            ],
            "inputs": [
                {"key": "cflags", "title": "Flags", "type": "text", "default": "${setting:flags}"},
                {"key": "njobs", "title": "Jobs", "type": "number", "default": "${setting:jobs}"},
                {"key": "symbols", "title": "Debug", "type": "boolean", "default": "${setting:debug}"},
                {"key": "standard", "title": "Standard", "type": "choice", "options": ["c++17", "c++20"], "default": "${setting:std}"}
            ],
            "commands": [
                {
                    "id": "build",
                    "title": "Linked: Build",
                    "command": "clang++",
                    "args": ["${input:cflags}", "-j${input:njobs}", "-DDEBUG=${input:symbols}", "-std=${input:standard}"],
                    "in": "terminal"
                }
            ]
        }
    }"#
}

#[test]
fn plugin_inputs_follow_global_settings_until_overridden() {
    let dir = search_folder("plugin-inputs-linked");
    let plugins = dir.join("plugins");
    manifest(&plugins, "linked", linked_manifest());
    let main_cpp = dir.join("main.cpp");
    winc_backend::fs::write(&main_cpp, b"int main() {}\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&main_cpp);
    app.config.plugins_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config.plugins_active.insert("acme.linked".into(), true);
    app.state.approve_plugin(
        "acme.linked",
        "1.0.0",
        &[Permission::Program("clang++".into())],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    let root = app.editor.root().unwrap().to_path_buf();
    let last_args = |app: &App| {
        app.terminal
            .queued_run_configs()
            .last()
            .unwrap()
            .args
            .clone()
    };

    // 首次运行时对话框按全局设置填好各类型字段，确认后只记下已确认，不复制默认值。
    assert!(app.run_plugin_command(0));
    {
        let dialog = app.overlays.plugin_input.as_ref().unwrap();
        assert!(!dialog.remember);
        assert_eq!(dialog.fields[0].text.text(), "-O2");
        assert_eq!(dialog.fields[1].text.text(), "4");
        assert!(!dialog.fields[2].checked);
        assert_eq!(dialog.fields[3].choice, "c++17");
    }
    app.overlays.plugin_input.as_mut().unwrap().remember = true;
    app.submit_plugin_input();
    assert_eq!(
        last_args(&app),
        ["-O2", "-j4", "-DDEBUG=false", "-std=c++17"]
    );
    assert_eq!(
        app.state.plugin_inputs(Some(&root), "acme.linked"),
        Some(&BTreeMap::new())
    );

    // 修改全局设置后，已确认的项目直接运行并采用新的设置值。
    app.config.plugins_settings.insert(
        "acme.linked".into(),
        BTreeMap::from([
            ("jobs".into(), Json::Number(8.0)),
            ("debug".into(), Json::Bool(true)),
            ("std".into(), Json::String("c++20".into())),
        ]),
    );
    app.refresh_plugins();
    assert!(app.run_plugin_command(0));
    assert!(app.overlays.plugin_input.is_none());
    assert_eq!(
        last_args(&app),
        ["-O2", "-j8", "-DDEBUG=true", "-std=c++20"]
    );

    // 只有与默认值不同的字段被记住，其余字段继续跟随全局设置。
    assert!(app.run_plugin_command_with(0, PluginTarget::Active, true));
    assert!(app.overlays.plugin_input.as_ref().unwrap().remember);
    set_dialog_field(&mut app, "njobs", "2");
    app.submit_plugin_input();
    assert_eq!(
        app.state.plugin_inputs(Some(&root), "acme.linked"),
        Some(&BTreeMap::from([("njobs".into(), Json::Number(2.0))]))
    );
    app.config
        .plugins_settings
        .get_mut("acme.linked")
        .unwrap()
        .insert("flags".into(), Json::String("-O3".into()));
    app.refresh_plugins();
    assert!(app.run_plugin_command(0));
    assert_eq!(
        last_args(&app),
        ["-O3", "-j2", "-DDEBUG=true", "-std=c++20"]
    );

    // 改回默认值后不再记住该字段，再次跟随全局设置。
    assert!(app.run_plugin_command_with(0, PluginTarget::Active, true));
    set_dialog_field(&mut app, "njobs", "8");
    app.submit_plugin_input();
    assert_eq!(
        app.state.plugin_inputs(Some(&root), "acme.linked"),
        Some(&BTreeMap::new())
    );
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_inputs_settings_palette_menu_folder_and_disable() {
    let dir = search_folder("plugin-inputs-entries");
    let mut app = setup_cpp_app(&dir, false);
    let root = app.editor.root().unwrap().to_path_buf();

    // 记住的值只在独立设置页中显示，搜索仍可命中原分组标题。
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    assert!(
        app.settings_layout()
            .row(Setting::PluginRememberedEmpty(0))
            .is_none()
    );
    app.focus_settings_search();
    app.edit_field(|field| {
        field.set_text(t!("settings-plugin-remembered-title"));
        true
    });
    let empty = Setting::PluginRememberedEmpty(0);
    assert!(app.settings_layout().row(empty).is_some());
    click_part(&mut app, SettingsPart::PluginSearchHit(empty));
    assert_eq!(app.settings.listed.plugin_page, Some(0));
    let layout = app.settings_layout();
    assert!(layout.row(empty).is_some());
    assert!(layout.row(Setting::PluginEditInputs(0)).is_some());
    assert!(layout.row(Setting::PluginForgetInputs(0)).is_none());

    // 从设置页点「编辑…」打开保存模式对话框，保存不运行任何命令。
    app.settings.selected = Setting::PluginEditInputs(0);
    app.settings_scroll_into_view();
    click_part(&mut app, SettingsPart::Action(Setting::PluginEditInputs(0)));
    let dialog = app.overlays.plugin_input.as_ref().unwrap();
    assert_eq!(dialog.confirm_label(), t!("settings-plugin-input-save"));
    assert!(dialog.remember);
    // remember: false 的 message 不在保存对话框中。
    assert!(dialog.fields.iter().all(|field| field.spec.remember));
    set_dialog_field(&mut app, "include", "include");
    set_dialog_field(&mut app, "source", "src/main.cpp");
    set_dialog_field(&mut app, "target", "saved-app");
    app.submit_plugin_input();
    assert!(app.overlays.plugin_input.is_none());
    assert!(app.terminal.queued_run_configs().is_empty());
    assert!(app.settings.open);
    assert_eq!(app.settings.listed.plugin_page, Some(0));
    assert!(
        app.settings_layout()
            .row(Setting::PluginRememberedValue(0, 0))
            .is_some()
    );
    assert!(
        app.settings_layout()
            .row(Setting::PluginForgetInputs(0))
            .is_some()
    );

    // 清除当前项目的记住值时，保留另一项目和全局设置的值。
    let other = dir.join("src");
    let other_values = std::collections::BTreeMap::from([(
        "target".to_owned(),
        winc_config::Json::String("other-app".into()),
    )]);
    app.state
        .remember_plugin_inputs(Some(&other), "acme.cpp", other_values.clone(), true);
    app.config
        .plugins_settings
        .insert("acme.cpp".into(), other_values.clone());
    show_row(&mut app, Setting::PluginForgetInputs(0));
    click_part(
        &mut app,
        SettingsPart::Action(Setting::PluginForgetInputs(0)),
    );
    assert!(
        app.settings_layout()
            .row(Setting::PluginRememberedEmpty(0))
            .is_some()
    );
    assert_eq!(
        app.state.plugin_inputs(Some(&other), "acme.cpp"),
        Some(&other_values)
    );
    assert_eq!(
        app.config.plugins_settings.get("acme.cpp"),
        Some(&other_values)
    );
    app.close_settings();

    // 命令面板列出「<插件名>: Edit Remembered Values」，选中后打开保存对话框。
    app.open_palette();
    app.overlays
        .picker
        .input
        .set_text(">Edit Remembered Values");
    app.palette_refresh();
    let expected = t!("settings-plugin-remembered-palette", name = "C++ Tools");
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
    assert_eq!(
        app.overlays.plugin_input.as_ref().unwrap().confirm_label(),
        t!("settings-plugin-input-save")
    );
    app.close_plugin_input();

    // 从目录右键菜单运行带输入的命令，保留点击的目录上下文。
    let folder = root.join("include");
    app.open_context_menu(MenuTarget::Tree(Some(folder.clone())), (20.0, 20.0));
    app.run_menu_command(MenuCommand::PluginContribution(0));
    assert!(app.overlays.plugin_input.is_some());
    set_dialog_field(&mut app, "target", "inc-target");
    app.submit_plugin_input();
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 1);
    let ran = runs[0];
    assert_eq!(
        ran.args,
        [
            folder.to_string_lossy().into_owned(),
            "include".to_owned(),
            "inc-target".to_owned(),
        ]
    );
    assert_eq!(ran.cwd.as_deref(), folder.to_str());

    // 停用插件立即关闭已打开的输入对话框。
    assert!(app.run_plugin_command(1));
    assert!(app.overlays.plugin_input.is_some());
    app.config.plugins_active.insert("acme.cpp".into(), false);
    app.refresh_plugins();
    assert!(app.overlays.plugin_input.is_none());

    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_inputs_dialog_cpp_snapshot() {
    let dir = search_folder("plugin-inputs-cpp-snapshot");
    for (dark, name) in [
        (false, "plugin-inputs-cpp-light"),
        (true, "plugin-inputs-cpp-dark"),
    ] {
        let mut app = setup_cpp_app(&dir, dark);
        assert!(app.run_plugin_command(1));
        set_dialog_field(&mut app, "include", "include");
        set_dialog_field(&mut app, "source", "src/main.cpp");
        set_dialog_field(&mut app, "jobs", "99");
        set_dialog_field(&mut app, "message", "debug build");
        {
            let dialog = app.overlays.plugin_input.as_mut().unwrap();
            let message = &mut dialog.fields[7].text;
            let end = message.text().len();
            message.set_caret(end, false);
        }
        let dialog = app.overlays.plugin_input.as_ref().unwrap();
        assert_eq!(dialog.fields.len(), 8);
        assert!(dialog.fields[4].visible_error().is_some());
        assert!(dialog.fields[6].text.text().is_empty());
        assert_eq!(dialog.fields[6].spec.placeholder, "app");
        assert!(!dialog.all_valid());
        let layout = app.plugin_input_layout();
        assert_eq!(layout.rows.len(), 8);
        assert!(layout.rows[4].error.is_some());
        shoot_if_asked(&mut app, name);

        // 校验焦点输入框中的光标、选区与超长文本横向滚动，以及超过 8 项时的纵向滚动。
        assert!(app.ime.cursor.is_some());
        {
            let dialog = app.overlays.plugin_input.as_mut().unwrap();
            dialog.fields[7].text.select_all();
        }
        paint(&mut app);
        let long = "very-long-build-message-".repeat(6);
        set_dialog_field(&mut app, "message", &long);
        {
            let dialog = app.overlays.plugin_input.as_mut().unwrap();
            let message = &mut dialog.fields[7].text;
            let end = message.text().len();
            message.set_caret(end, false);
        }
        paint(&mut app);
        assert!(
            app.overlays.plugin_input.as_ref().unwrap().fields[7]
                .text
                .view
                .scroll
                > 0.0
        );
        {
            let dialog = app.overlays.plugin_input.as_mut().unwrap();
            let extra = dialog.fields[7].spec.clone();
            for i in 0..3 {
                let mut spec = extra.clone();
                spec.key = format!("extra_{i}");
                spec.title = format!("Extra {i}");
                dialog
                    .fields
                    .push(crate::app::plugins::inputs::PluginInputField::new(
                        crate::app::plugins::inputs::PluginFieldKind::Input,
                        spec,
                        None,
                        None,
                        false,
                    ));
            }
        }
        let scrolled = app.plugin_input_layout();
        assert!(scrolled.max_scroll > 0.0);
        app.wheel_plugin_input(-40.0);
        assert!(app.overlays.plugin_input.as_ref().unwrap().scroll > 0.0);
        paint(&mut app);
    }
    delete_for_test(&dir).unwrap();
}
