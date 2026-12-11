//! 插件 `when` 条件：设置取值、远端项目、运行主机的系统、嵌套的项目路径、仓库远程的主机、命令条件
//! 与对话框行条件。

use std::collections::BTreeMap;

use winc_config::plugin::{ButtonLocation, Permission, Platform};
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::plugins::PluginTarget;
use crate::keymap::parse_spec;
use crate::layout::PluginInputPart;

fn load(app: &mut App, plugins: &Path, id: &str, permissions: &[Permission]) {
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert(id.into(), true);
    app.state.approve_plugin(id, "1.0.0", permissions);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        plugins.to_path_buf(),
        &[],
        || true,
    ))));
}

fn titles(app: &mut App, bar: ButtonLocation) -> Vec<String> {
    paint(app);
    app.visible_plugin_buttons(bar)
        .iter()
        .map(|button| button.title.clone())
        .collect()
}

fn status_titles(app: &mut App) -> Vec<String> {
    titles(app, ButtonLocation::StatusBar)
}

#[test]
fn plugin_when_follows_settings_remote_platforms_nested_project_files_and_commands() {
    let dir = search_folder("plugin-when-conditions");
    let plugins = dir.join("plugins");
    let elsewhere = match Platform::LOCAL {
        Platform::Linux => "macos",
        _ => "linux",
    };
    let text = r#"{
            "id":"acme.when","name":"When","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{
                "settings":[{"key":"mode","title":"Mode","type":"choice",
                             "options":["debug","release"],"default":"debug"}],
                "commands":[{"id":"ship","title":"When: Ship","command":"echo ship",
                             "in":"background","when":{"settings":{"mode":"release"}}},
                            {"id":"host","title":"When: Host","command":"echo",
                             "args":["${host:os}-${host:arch}"],"in":"background"}],
                "buttons":[
                    {"command":"selectAll","where":"statusBar","title":"Release",
                     "when":{"settings":{"mode":["release"]}}},
                    {"command":"selectAll","where":"statusBar","title":"Local",
                     "when":{"remote":false}},
                    {"command":"selectAll","where":"statusBar","title":"Remote",
                     "when":{"remote":true}},
                    {"command":"selectAll","where":"statusBar","title":"Workflow",
                     "when":{"projectFiles":[".github/workflows/*.yml"]}},
                    {"command":"selectAll","where":"tabBar","title":"Here",
                     "when":{"platforms":["@HERE@"]}},
                    {"command":"selectAll","where":"tabBar","title":"Elsewhere",
                     "when":{"platforms":["@ELSEWHERE@"]}},
                    {"command":"acme.when.ship","where":"tabBar","title":"Ship"}
                ]
            }
        }"#;
    let text = text
        .replace("@HERE@", Platform::LOCAL.key())
        .replace("@ELSEWHERE@", elsewhere);
    manifest(&plugins, "when", &text);
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    load(&mut app, &plugins, "acme.when", &[Permission::Process]);
    assert_eq!(status_titles(&mut app), ["Local"]);
    assert_eq!(titles(&mut app, ButtonLocation::TabBar), ["Here"]);
    let ship = &app.plugin_commands()[0];
    assert!(!app.plugin_command_context().available(ship));

    // 本机项目的主机变量取本机的系统和架构。
    assert!(app.run_plugin_command(1));
    let run = app.plugin_command_runs.background.pop_front().unwrap();
    let host = format!("{}-{}", Platform::LOCAL.key(), std::env::consts::ARCH);
    assert_eq!(run.entry.config.args, [host]);

    // 嵌套路径按段匹配，新建的目录在根目录下，变化通知根目录中的一项即重新检查。
    let workflows = dir.join(".github/workflows");
    winc_backend::fs::create_dir_all(&workflows).unwrap();
    winc_backend::fs::write(workflows.join("notes.txt"), b"").unwrap();
    app.apply_changes(winc_editor::Changes {
        paths: vec![dir.join(".github")],
        ..Default::default()
    });
    assert_eq!(status_titles(&mut app), ["Local"]);

    // 上次检查列出过 `.github/workflows`，其中文件的变化同样触发重新检查。
    winc_backend::fs::write(workflows.join("ci.yml"), b"").unwrap();
    app.apply_changes(winc_editor::Changes {
        paths: vec![workflows.join("ci.yml")],
        ..Default::default()
    });
    assert_eq!(status_titles(&mut app), ["Local", "Workflow"]);

    // 设置改变后贡献重建，按新的取值显示条目并放行命令。
    app.config.plugins_settings.insert(
        "acme.when".into(),
        BTreeMap::from([("mode".into(), Json::String("release".into()))]),
    );
    app.refresh_plugins();
    assert_eq!(status_titles(&mut app), ["Release", "Local", "Workflow"]);
    assert_eq!(titles(&mut app, ButtonLocation::TabBar), ["Here", "Ship"]);
    let ship = &app.plugin_commands()[0];
    assert!(app.plugin_command_context().available(ship));
    delete_for_test(&dir).unwrap();
}

/// `gitHosts` 按仓库配置中 `origin` 的主机判断，配置改变后重新读取，设置引用按设置的当前值比较。
#[test]
fn plugin_when_follows_git_hosts_of_the_origin() {
    let dir = search_folder("plugin-when-git-hosts");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "hosts",
        r#"{
            "id":"acme.hosts","name":"Hosts","version":"1.0.0","winc":">=0.2.0",
            "contributes":{
                "settings":[{"key":"instanceUrl","title":"Instance","type":"string",
                             "default":""}],
                "buttons":[
                    {"command":"selectAll","where":"statusBar","title":"GitHub",
                     "when":{"gitHosts":["github.com"]}},
                    {"command":"selectAll","where":"statusBar","title":"GitLab",
                     "when":{"gitHosts":["gitlab.com","${setting:instanceUrl}"]}}
                ]
            }
        }"#,
    );
    let git = dir.join(".git");
    winc_backend::fs::create_dir_all(&git).unwrap();
    winc_backend::fs::write(git.join("HEAD"), b"ref: refs/heads/main\n").unwrap();
    let config = |origin: &str| {
        let text = format!(
            "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = \"{origin}\" # origin\n\
             [remote \"upstream\"]\n\turl = https://gitlab.com/acme/tool.git\n"
        );
        winc_backend::fs::write(git.join("config"), text.as_bytes()).unwrap();
    };
    config("git@github.com:acme/tool.git");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    load(&mut app, &plugins, "acme.hosts", &[]);
    assert_eq!(status_titles(&mut app), ["GitHub"]);

    config("https://git.example.com:8443/acme/tool.git");
    app.apply_changes(winc_editor::Changes {
        git: true,
        ..Default::default()
    });
    assert!(status_titles(&mut app).is_empty());

    app.config.plugins_settings.insert(
        "acme.hosts".into(),
        BTreeMap::from([(
            "instanceUrl".into(),
            Json::String("https://Git.Example.com/".into()),
        )]),
    );
    app.refresh_plugins();
    assert_eq!(status_titles(&mut app), ["GitLab"]);
    delete_for_test(&dir).unwrap();
}

#[test]
fn shared_command_shortcut_follows_the_compiler_setting() {
    const ID: &str = "acme.compiler";
    const TARGET: &str = "acme.compiler.compile";
    const SHORTCUT: &str = "ctrl+alt+shift+f6";
    let dir = search_folder("plugin-when-command-variants");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "compiler",
        r#"{
            "id":"acme.compiler","name":"Compiler","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{
                "settings":[{"key":"cCompiler","title":"Compiler","type":"choice",
                             "options":["gcc","clang"],"default":"gcc"}],
                "commands":[
                    {"id":"compile","title":"Compile File","command":"gcc","in":"background",
                     "when":{"settings":{"cCompiler":"gcc"}}},
                    {"id":"compile","title":"Compile File","command":"clang","in":"background",
                     "when":{"settings":{"cCompiler":"clang"}}}
                ]
            }
        }"#,
    );
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.config
        .shortcuts
        .insert(TARGET.into(), vec![SHORTCUT.into()]);
    load(&mut app, &plugins, ID, &[Permission::Process]);
    app.close_settings();

    let stroke = parse_spec(SHORTCUT).unwrap().0;
    let check = |app: &mut App, program| {
        let rows = app.plugin_key_rows().rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].target.as_deref(), Some(TARGET));
        assert!(rows[0].title.ends_with("Compile File"));
        assert!(app.on_shortcut(stroke));
        let run = app.plugin_command_runs.background.pop_front().unwrap();
        assert_eq!(run.entry.plugin.unwrap().command.run.command, program);
    };
    check(&mut app, "gcc");
    app.choose_plugin_value(Setting::PluginValue(0, 0, SettingType::Choice), 1);
    check(&mut app, "clang");

    app.config.plugins_active.insert(ID.into(), false);
    app.refresh_plugins();
    let (off, rows) = app.plugin_page_key_rows(0);
    assert!(off);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1.target.as_deref(), Some(TARGET));
    assert!(rows[0].1.title.ends_with("Compile File"));
    delete_for_test(&dir).unwrap();
}

fn set_text(app: &mut App, index: usize, value: &str) {
    let dialog = app.overlays.plugin_input.as_mut().unwrap();
    dialog.focus = PluginInputPart::Field(index);
    dialog.fields[index].text.set_text(value);
    app.plugin_input_field_changed();
}

fn hidden(app: &App) -> Vec<bool> {
    let dialog = app.overlays.plugin_input.as_ref().unwrap();
    dialog.fields.iter().map(|field| field.hidden).collect()
}

#[test]
fn plugin_dialog_rows_follow_shown_values_live() {
    let dir = search_folder("plugin-when-dialog");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "rows",
        r#"{
            "id":"acme.rows","name":"Rows","version":"1.0.0","winc":">=0.2.0",
            "contributes":{
                "settings":[
                    {"key":"mode","title":"Mode","type":"choice",
                     "options":["debug","release"],"default":"debug"},
                    {"key":"level","title":"Level","type":"number","default":1},
                    {"key":"notes","title":"Release notes","type":"string","multiline":true,
                     "default":"First line\nSecond line"}
                ],
                "inputs":[
                    {"key":"jobs","title":"Jobs","type":"number","default":2,"min":1,"max":8},
                    {"key":"target","title":"Target","type":"text","default":"app"}
                ],
                "dialogs":[{"id":"main","title":"Rows","fields":[
                    "mode",
                    "level",
                    {"key":"notes","when":{"values":{"mode":"release"}}},
                    {"key":"jobs","when":{"values":{"mode":"release","level":[1,2]}}},
                    {"title":"Tune","label":"Open","command":"selectAll",
                     "when":{"values":{"mode":"release"}}},
                    "target"
                ]}]
            }
        }"#,
    );
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    load(&mut app, &plugins, "acme.rows", &[]);
    assert!(app.open_plugin_dialog(0, PluginTarget::Active));
    assert_eq!(hidden(&app), [false, false, true, true, true, false]);

    // Tab 跳过隐藏的行。
    app.overlays.plugin_input.as_mut().unwrap().focus = PluginInputPart::Field(1);
    app.plugin_input_key(&Key::Named(NamedKey::Tab));
    let focus = app.overlays.plugin_input.as_ref().unwrap().focus;
    assert_eq!(focus, PluginInputPart::Field(5));

    // 隐藏的行保留无效值，不参与校验，也不阻止应用。
    set_text(&mut app, 3, "0");
    assert_eq!(
        app.overlays.plugin_input.as_ref().unwrap().focus,
        PluginInputPart::Field(5)
    );
    set_text(&mut app, 1, "2");
    app.trigger_plugin_dialog_footer(0);
    let saved = &app.config.plugins_settings["acme.rows"];
    assert_eq!(saved.get("level"), Some(&Json::Number(2.0)));

    // 选中 release 后相关行随即显示，无效值开始阻止应用。
    app.choose_plugin_input_option(0, 1);
    assert_eq!(hidden(&app), [false, false, false, false, false, false]);
    let dialog = app.overlays.plugin_input.as_ref().unwrap();
    assert_eq!(dialog.fields[3].text.text(), "0");
    assert!(!dialog.all_valid());
    app.trigger_plugin_dialog_footer(0);
    assert!(!app.config.plugins_settings["acme.rows"].contains_key("mode"));
    shoot_if_asked(&mut app, "plugin-dialog-when-light");

    // 显示的数值离开取值范围时行再次隐藏。
    set_text(&mut app, 1, "3");
    assert_eq!(hidden(&app), [false, false, false, true, false, false]);
    app.trigger_plugin_dialog_footer(0);
    let saved = &app.config.plugins_settings["acme.rows"];
    assert_eq!(saved.get("mode"), Some(&Json::String("release".into())));
    assert_eq!(saved.get("level"), Some(&Json::Number(3.0)));
    delete_for_test(&dir).unwrap();
}
