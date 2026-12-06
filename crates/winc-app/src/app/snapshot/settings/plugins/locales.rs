//! 插件多语言加载、非法语言文件处理、选项标签、实时切换语言与中文化对话框快照。

use std::sync::Arc;

use winc_config::Json;
use winc_config::plugin::{MAX_LOCALE_BYTES, Permission, SettingType};
use winc_i18n::{Locale, LocaleChoice};

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::plugins::PluginCatalog;
use crate::app::plugins::inputs::PluginInputMode;

struct LocaleGuard(Locale);

impl LocaleGuard {
    fn new(locale: Locale) -> Self {
        let prev = crate::current_locale();
        crate::set_locale(locale);
        Self(prev)
    }
}

impl Drop for LocaleGuard {
    fn drop(&mut self) {
        crate::set_locale(self.0);
    }
}

fn write_locale(root: &Path, plugin: &str, name: &str, content: &str) {
    let dir = root.join(plugin).join("locales");
    winc_backend::fs::create_dir_all(&dir).unwrap();
    winc_backend::fs::write(dir.join(name), content.as_bytes()).unwrap();
}

fn center(rect: cpui_render::Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

#[test]
fn invalid_locale_files_are_reported_and_ignored() {
    let _guard = LocaleGuard::new(Locale::ZhCn);
    let dir = search_folder("plugin-locales-invalid");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "broken-l10n",
        r#"{
            "id": "acme.badl10n",
            "name": "%plugin.name%",
            "version": "1.0.0",
            "winc": ">=0.2.0"
        }"#,
    );
    write_locale(
        &plugins,
        "broken-l10n",
        "en-US.json",
        r#"{"plugin.name": "Fallback Name"}"#,
    );
    write_locale(&plugins, "broken-l10n", "zh-CN.json", "{bad");
    write_locale(&plugins, "broken-l10n", "zh.json", r#"{"plugin.name": 42}"#);
    let huge = format!(r#"{{"plugin.name": "{}"}}"#, "a".repeat(MAX_LOCALE_BYTES));
    write_locale(&plugins, "broken-l10n", "zh-Hans.json", &huge);
    // 非语言标签的文件名应静默忽略，不计入问题。
    write_locale(&plugins, "broken-l10n", "README.md", "notes");
    write_locale(&plugins, "broken-l10n", "not_a_tag.json", "{bad");

    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));

    assert_eq!(app.plugin_row(0).unwrap().0, "Fallback Name");
    let problems = &app.settings.listed.plugin_details_page[0].problems;
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("locales/zh-CN.json")));
    assert!(problems.iter().any(|p| p.contains("locales/zh.json")));
    assert!(problems.iter().any(|p| p.contains("locales/zh-Hans.json")));
    assert!(!problems.iter().any(|p| p.contains("README.md")));
    assert!(!problems.iter().any(|p| p.contains("not_a_tag.json")));
    delete_for_test(&dir).unwrap();
}

#[test]
fn option_labels_and_live_language_switch() {
    let _guard = LocaleGuard::new(Locale::EnUs);
    let dir = search_folder("plugin-locales-switch");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "l10n",
        r#"{
            "id": "acme.l10n",
            "name": "%plugin.name%",
            "version": "1.0.0",
            "winc": ">=0.2.0",
            "description": "%plugin.desc%",
            "permissions": [{"kind": "process", "command": "clang++"}],
            "contributes": {
                "settings": [
                    {
                        "key": "optimize",
                        "title": "%opt.title%",
                        "type": "choice",
                        "options": ["debug", "release"],
                        "optionLabels": ["%opt.debug%", "%opt.release%"],
                        "default": "debug"
                    }
                ],
                "inputs": [
                    {
                        "key": "std",
                        "title": "%std.title%",
                        "type": "choice",
                        "options": ["c++17", "c++20"],
                        "optionLabels": ["%std.17%", "%std.20%"],
                        "default": "c++20"
                    }
                ],
                "commands": [
                    {
                        "id": "build",
                        "title": "%cmd.build%",
                        "command": "clang++",
                        "args": ["-O=${setting:optimize}", "-std=${input:std}"],
                        "in": "terminal"
                    }
                ],
                "dialogs": [
                    {
                        "id": "panel",
                        "title": "%dlg.title%",
                        "fields": ["optimize", "std"],
                        "footer": {
                            "right": [
                                {"action": "apply", "title": "%dlg.apply%"},
                                {"title": "%dlg.build%", "command": "acme.l10n.build"}
                            ]
                        }
                    }
                ]
            }
        }"#,
    );
    write_locale(
        &plugins,
        "l10n",
        "en-US.json",
        r#"{
            "plugin.name": "English Builder",
            "plugin.desc": "Build tools in English",
            "opt.title": "Optimize",
            "opt.debug": "Debug Build",
            "opt.release": "Release Build",
            "std.title": "Standard",
            "std.17": "ISO C++17",
            "std.20": "ISO C++20",
            "cmd.build": "Build Project",
            "dlg.title": "Build Options",
            "dlg.apply": "Save",
            "dlg.build": "Run Build"
        }"#,
    );
    write_locale(
        &plugins,
        "l10n",
        "zh-CN.json",
        r#"{
            "plugin.name": "中文构建工具",
            "plugin.desc": "中文构建说明",
            "opt.title": "优化级别",
            "opt.debug": "调试构建",
            "opt.release": "发布构建",
            "std.title": "语言标准",
            "std.17": "标准 C++17",
            "std.20": "标准 C++20",
            "cmd.build": "构建项目",
            "dlg.title": "构建选项",
            "dlg.apply": "保存",
            "dlg.build": "开始构建"
        }"#,
    );

    let mut app = app_with(&dir, false);
    let root = app.editor.root().unwrap().to_path_buf();
    app.config.language = Some(LocaleChoice::Fixed(Locale::EnUs));
    app.config.plugins_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config.plugins_active.insert("acme.l10n".into(), true);
    app.state.approve_plugin(
        "acme.l10n",
        "1.0.0",
        &[Permission::Program("clang++".into())],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));

    // 初始为英文：插件页名称和命令面板标题均为英文。
    assert_eq!(app.plugin_row(0).unwrap().0, "English Builder");
    app.open_palette();
    app.overlays.picker.input.set_text(">Build Project");
    app.palette_refresh();
    assert!(app.overlays.picker.hits.iter().any(|&hit| {
        app.palette_plugin_row(hit)
            .is_some_and(|(title, source)| title == "Build Project" && source == "English Builder")
    }));
    app.close_picker();

    // 打开对话框：选项菜单显示英文标签，选中并执行后保存值和命令参数使用选项值本身。
    assert!(app.open_plugin_dialog(0, crate::app::plugins::PluginTarget::Active));
    let layout = app.plugin_input_layout();
    click(&mut app, center(layout.rows[0].control));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|menu| &menu.target),
        Some(&MenuTarget::PluginInputChoice(0))
    );
    assert_eq!(
        app.menu_label(MenuCommand::PluginChoice(0)).title,
        "Debug Build"
    );
    assert_eq!(
        app.menu_label(MenuCommand::PluginChoice(1)).title,
        "Release Build"
    );
    app.choose_plugin_input_option(0, 1);
    app.overlays.context_menu = None;

    click(&mut app, center(layout.rows[1].control));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|menu| &menu.target),
        Some(&MenuTarget::PluginInputChoice(1))
    );
    assert_eq!(
        app.menu_label(MenuCommand::PluginChoice(0)).title,
        "ISO C++17"
    );
    assert_eq!(
        app.menu_label(MenuCommand::PluginChoice(1)).title,
        "ISO C++20"
    );
    app.choose_plugin_input_option(1, 0);
    app.overlays.context_menu = None;

    let layout = app.plugin_input_layout();
    click(&mut app, center(layout.footer_buttons[1]));
    assert!(app.overlays.plugin_input.is_none());
    assert_eq!(
        app.config
            .plugins_settings
            .get("acme.l10n")
            .and_then(|map| map.get("optimize")),
        Some(&Json::String("release".into()))
    );
    assert_eq!(
        app.state
            .plugin_inputs(Some(&root), "acme.l10n")
            .and_then(|map| map.get("std")),
        Some(&Json::String("c++17".into()))
    );
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, ["-O=release", "-std=c++17"]);

    // 切换到简体中文：不重启、不丢失批准和已保存的值，插件页、设置选项与命令面板立即刷新。
    app.set_locale_choice(LocaleChoice::Fixed(Locale::ZhCn));
    assert!(app.plugin_on(0));
    assert_eq!(app.plugin_row(0).unwrap().0, "中文构建工具");
    assert_eq!(
        app.choice_text(Setting::PluginValue(0, 0, SettingType::Choice))
            .0,
        "发布构建"
    );
    assert_eq!(
        app.config
            .plugins_settings
            .get("acme.l10n")
            .and_then(|map| map.get("optimize")),
        Some(&Json::String("release".into()))
    );

    app.open_palette();
    app.overlays.picker.input.set_text(">构建项目");
    app.palette_refresh();
    assert!(app.overlays.picker.hits.iter().any(|&hit| {
        app.palette_plugin_row(hit)
            .is_some_and(|(title, source)| title == "构建项目" && source == "中文构建工具")
    }));
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_dialog_localized_zh_cn_snapshot() {
    let _guard = LocaleGuard::new(Locale::ZhCn);
    let dir = search_folder("plugin-dialog-localized-zh-cn");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "studio",
        r#"{
            "id": "acme.studio",
            "name": "%plugin.name%",
            "version": "1.0.0",
            "winc": ">=0.2.0",
            "permissions": [{"kind": "process", "command": "clang++"}],
            "contributes": {
                "settings": [
                    {
                        "key": "compiler",
                        "title": "%setting.compiler%",
                        "description": "%setting.compiler.desc%",
                        "type": "string",
                        "default": "clang++"
                    },
                    {
                        "key": "profile",
                        "title": "%setting.profile%",
                        "type": "choice",
                        "options": ["Debug", "Release", "RelWithDebInfo"],
                        "optionLabels": ["%opt.debug%", "%opt.release%", "%opt.reldeb%"],
                        "default": "RelWithDebInfo"
                    }
                ],
                "inputs": [
                    {
                        "key": "target",
                        "title": "%input.target%",
                        "placeholder": "%input.target.placeholder%",
                        "type": "text",
                        "default": "demo"
                    },
                    {
                        "key": "std",
                        "title": "%input.std%",
                        "type": "choice",
                        "options": ["c++17", "c++20", "c++23"],
                        "optionLabels": ["%std.17%", "%std.20%", "%std.23%"],
                        "default": "c++20"
                    }
                ],
                "commands": [
                    {"id": "check", "title": "%cmd.check%", "command": "clang++", "args": ["--version"], "in": "terminal"},
                    {"id": "clean", "title": "%cmd.clean%", "command": "clang++", "args": ["--clean"], "in": "terminal"},
                    {"id": "build", "title": "%cmd.build%", "command": "clang++", "args": ["--build"], "in": "terminal"}
                ],
                "dialogs": [
                    {
                        "id": "studio",
                        "title": "%dlg.title%",
                        "description": "%dlg.desc%",
                        "fields": [
                            "compiler",
                            "profile",
                            {
                                "title": "%row.check.title%",
                                "description": "%row.check.desc%",
                                "label": "%row.check.label%",
                                "command": "acme.studio.check"
                            },
                            "target",
                            "std"
                        ],
                        "footer": {
                            "left": {"title": "%footer.clean%", "command": "acme.studio.clean"},
                            "right": [
                                {"action": "apply", "title": "%footer.apply%"},
                                {"title": "%footer.build%", "command": "acme.studio.build"}
                            ]
                        }
                    }
                ]
            }
        }"#,
    );
    write_locale(
        &plugins,
        "studio",
        "zh-CN.json",
        r#"{
            "plugin.name": "构建工作室",
            "setting.compiler": "编译器",
            "setting.compiler.desc": "用于构建的可执行程序名称",
            "setting.profile": "构建配置",
            "opt.debug": "调试模式",
            "opt.release": "发布模式",
            "opt.reldeb": "带调试信息的发布模式",
            "input.target": "目标名称",
            "input.target.placeholder": "输入目标文件名",
            "input.std": "语言标准",
            "std.17": "C++17 标准",
            "std.20": "C++20 标准",
            "std.23": "C++23 标准",
            "cmd.check": "检查工具链",
            "cmd.clean": "清理构建",
            "cmd.build": "构建项目",
            "dlg.title": "构建配置面板",
            "dlg.desc": "管理全局工具链设置与当前项目构建参数",
            "row.check.title": "工具链检查",
            "row.check.desc": "验证编译器是否可用",
            "row.check.label": "立即检查",
            "footer.clean": "清理输出",
            "footer.apply": "应用配置",
            "footer.build": "开始构建"
        }"#,
    );
    let main_cpp = dir.join("main.cpp");
    winc_backend::fs::write(&main_cpp, b"int main() { return 0; }\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&main_cpp);
    app.config.plugins_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config.plugins_active.insert("acme.studio".into(), true);
    app.state.approve_plugin(
        "acme.studio",
        "1.0.0",
        &[Permission::Program("clang++".into())],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    assert!(app.open_plugin_dialog(0, crate::app::plugins::PluginTarget::Active));

    let dialog = app.overlays.plugin_input.as_ref().unwrap();
    assert_eq!(dialog.title, "构建配置面板");
    assert_eq!(dialog.plugin_name, "构建工作室");
    assert_eq!(dialog.fields[0].spec.title, "编译器");
    assert_eq!(dialog.fields[1].spec.title, "构建配置");
    assert_eq!(
        dialog.fields[1].spec.label_for(&dialog.fields[1].choice),
        "带调试信息的发布模式"
    );
    assert_eq!(dialog.fields[2].spec.title, "工具链检查");
    assert_eq!(dialog.fields[4].spec.title, "语言标准");
    assert_eq!(
        dialog.fields[4].spec.label_for(&dialog.fields[4].choice),
        "C++20 标准"
    );
    let PluginInputMode::Dialog(state) = &dialog.mode else {
        panic!("预期声明式对话框模式");
    };
    assert_eq!(state.description, "管理全局工具链设置与当前项目构建参数");
    assert_eq!(state.groups.len(), 2);
    assert_eq!(state.footer[0].title, "清理输出");
    assert_eq!(state.footer[1].title, "应用配置");
    assert_eq!(state.footer[2].title, "开始构建");

    shoot_if_asked(&mut app, "plugin-dialog-localized-zh-cn-light");
    delete_for_test(&dir).unwrap();
}
