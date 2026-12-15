//! 插件菜单和栏按钮的呈现及操作。

use super::*;
use crate::app::input::context_menu::{MenuEntry, MenuTarget};

#[test]
fn plugin_tip_menu_and_selection_card() {
    use winc_core::Selection;
    use winc_editor::shell::{BackgroundExit, BackgroundOutput};
    let dir = sample_folder("plugin_tip-menu");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "sample.lookup",
        r#"{
        "id":"sample.lookup","name":"翻译","version":"0.2.0","winc":">=0.3.601",
        "permissions":["process"],"contributes":{
            "commands":[
                {"id":"preview","title":"翻译","command":"tool","in":"background","stdin":"selection","output":"hover"},
                {"id":"compare","title":"中英对照","command":"tool","in":"background"},
                {"id":"copy","title":"复制译文","command":"tool","in":"background"},
                {"id":"other","title":"Other","command":"tool","in":"background","output":"notifyPlain"}
            ],
            "menus":[
                {"command":"sample.lookup.other","where":["selection"]},
                {"command":"sample.lookup.preview","where":["selection"],"pinToTop":true,"icon":"winc:globe"},
                {"command":"sample.lookup.compare","where":["selection"],"pinToTop":true,"icon":"winc:document"},
                {"command":"sample.lookup.copy","where":["selection"],"pinToTop":true,"icon":"winc:copy"}
            ]
        }}"#,
    );
    let path = dir.join("code.py");
    let source = "def list_memory_files():\n    records = []\n    if not MEMORY_DIR.exists():\n        return records\n    for path in sorted(MEMORY_DIR.glob('*.md')):\n        records.append(path)\n    return records\n";
    winc_backend::fs::write(&path, source.as_bytes()).unwrap();
    let mut app = app_with(&path, false);
    app.config.plugins_enabled = Some(true);
    app.config
        .plugins_active
        .insert("sample.lookup".into(), true);
    app.state.approve_plugin(
        "sample.lookup",
        "0.2.0",
        &[winc_config::plugin::Permission::Process],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    let at = source.find("MEMORY_DIR").unwrap();
    let doc = app.editor.active_mut().unwrap();
    let id = doc.id;
    doc.selection = Selection::new(at + 10, at);
    paint(&mut app);
    let point = app.anchor_point(at).unwrap();
    app.open_context_menu(MenuTarget::Editor(id), point);
    let entries = &app.overlays.context_menu.as_ref().unwrap().entries;
    for (entry, title) in entries.iter().zip(["翻译", "中英对照", "复制译文"]) {
        let MenuEntry::Item(MenuCommand::PluginContribution(index), true) = entry else {
            panic!("{entry:?}")
        };
        assert_eq!(app.plugin_menu_title(*index), title);
    }
    assert_eq!(entries[3], MenuEntry::Separator);
    assert_eq!(
        entries.last(),
        Some(&MenuEntry::Item(MenuCommand::PluginContribution(0), true))
    );
    shoot_if_asked(&mut app, "plugin_tip-menu");
    app.run_menu_command(MenuCommand::PluginContribution(1));
    let run = app.plugin_command_runs.background.pop_front().unwrap();
    assert_eq!(run.command.input, b"MEMORY_DIR");
    let result = BackgroundOutput {
        stdout: "内存目录".into(),
        cut: false,
        failure: None,
        exit: BackgroundExit::Code(0),
    };
    let done = run
        .command
        .finish("翻译".into(), run.problems.as_ref(), result);
    app.finish_background_plugin_command(done);
    shoot_if_asked(&mut app, "plugin_tip-tip");
    let (anchor, lines) = app.plugin_tip_card().unwrap();
    assert_eq!(anchor, at);
    assert_eq!(lines[0].text, "内存目录");
    assert!(app.hits.lsp_card.is_some());
    assert!(app.notices.is_empty());
    app.begin_plugin_tip(2);
    app.begin_plugin_tip(3);
    app.finish_plugin_tip(2, "旧结果");
    assert!(app.plugin_tip_card().is_none());
    app.editor.active_mut().unwrap().selection = Selection::point(0);
    app.finish_plugin_tip(3, "失效结果");
    assert!(app.plugin_tip_card().is_none());
    let mut empty = Vec::new();
    app.add_plugin_menu(&MenuTarget::Editor(id), &mut empty);
    assert!(empty.is_empty());
    app.editor.active_mut().unwrap().selection = Selection::new(at, at + 10);
    assert!(app.plugin_tip_card().is_none());
    app.begin_plugin_tip(4);
    app.dismiss_lsp_hover();
    app.finish_plugin_tip(4, "已关闭的结果");
    assert!(app.plugin_tip_card().is_none());

    app.open_context_menu(MenuTarget::Editor(id), point);
    app.run_menu_command(MenuCommand::PluginContribution(0));
    let run = app.plugin_command_runs.background.pop_front().unwrap();
    let result = BackgroundOutput {
        stdout: "plain text\n".into(),
        cut: false,
        failure: None,
        exit: BackgroundExit::Code(0),
    };
    let done = run
        .command
        .finish("Other".into(), run.problems.as_ref(), result);
    app.finish_background_plugin_command(done);
    assert_eq!(app.notices.take_text().as_deref(), Some("plain text"));
    assert!(app.plugin_tip_card().is_none());
}

/// 项目菜单中的插件项在「关闭目录」之前单独成组，条件按项目根目录判断，命令的目标是项目根目录。
#[test]
fn plugin_project_menu_items_target_the_project_root() {
    let dir = sample_folder("plugin-project-menu");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "project",
        r#"{
            "id":"project","name":"Project","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{
                "commands":[{"id":"publish","title":"Publish","command":"tool",
                             "args":["${project:root}"],"in":"background"}],
                "menus":[{"command":"project.publish","where":["project"],
                          "when":{"projectFiles":[".git"]}}]
            }
        }"#,
    );
    let mut app = blank_app(false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("project".into(), true);
    app.state.approve_plugin(
        "project",
        "1.0.0",
        &[winc_config::plugin::Permission::Process],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    let plugin_entries = |app: &mut App| {
        app.open_context_menu(MenuTarget::Project, (10.0, 10.0));
        let entries = app.overlays.context_menu.as_ref().unwrap().entries.clone();
        let at = entries.iter().position(|entry| {
            matches!(
                entry,
                MenuEntry::Item(MenuCommand::PluginContribution(_), true)
            )
        });
        (entries, at)
    };
    // 没有打开目录时没有插件一组。
    assert_eq!(plugin_entries(&mut app).1, None);

    app.open_folder_now(&dir);
    assert_eq!(plugin_entries(&mut app).1, None);
    let marker = dir.join(".git");
    winc_backend::fs::create_dir_all(&marker).unwrap();
    app.apply_changes(winc_editor::Changes {
        paths: vec![marker],
        ..Default::default()
    });
    let (entries, at) = plugin_entries(&mut app);
    let at = at.unwrap();
    assert_eq!(entries[at - 1], MenuEntry::Separator);
    assert_eq!(entries[at + 1], MenuEntry::Separator);
    assert_eq!(
        entries[at + 2],
        MenuEntry::Item(MenuCommand::CloseFolder, true)
    );
    let MenuEntry::Item(command, _) = entries[at] else {
        unreachable!()
    };
    assert_eq!(app.menu_label(command).title, "Publish");

    app.run_menu_command(command);
    let run = &app.plugin_command_runs.background[0];
    assert_eq!(run.entry.config.args, [dir.to_string_lossy()]);
    delete_for_test(&dir).unwrap();
}
