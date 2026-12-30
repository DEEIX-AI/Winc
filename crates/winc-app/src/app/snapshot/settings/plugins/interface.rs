//! 插件菜单和栏按钮的呈现及操作。

use super::*;
use crate::app::input::context_menu::{MenuEntry, MenuTarget};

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
    let run = &app.plugin_runtime.command_runs.background[0];
    assert_eq!(run.entry.config.args, [dir.to_string_lossy()]);
    delete_for_test(&dir).unwrap();
}

/// 右侧工具栏属于窗口：空白首页可以开关面板，切换文档不改变工具位置。
#[test]
fn right_bar_works_on_home_and_stays_beside_the_panel() {
    use winc_config::plugin::{ButtonLocation, Plugin};
    let dir = sample_folder("plugin-right-bar");
    let root = dir.join("plugins");
    let json = r#"{
        "id":"acme.tools","name":"Tools","version":"1.0.0","winc":">=0.4.0",
        "permissions":["process"],"main":{"command":"fixture-tool"},
        "contributes":{
            "pages":[{"id":"agents","title":"智能体","where":"panel"}],
            "buttons":[
                {"command":"page:acme.tools.agents","where":"rightBar","title":"智能体","icon":"winc:layers"},
                {"command":"main:acme.tools.new","where":"rightBar","title":"新建智能体任务","icon":"winc:generate"},
                {"command":"selectAll","where":"tabBar","title":"Select All"}
            ]
        }
    }"#;
    manifest(&root, "tools", json);
    let permissions = Plugin::parse(json, "0.4.0").unwrap().permissions;
    let mut app = blank_app(false);
    let original = app.layout.editor;
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme.tools".into(), true);
    app.state
        .approve_plugin("acme.tools", "1.0.0", &permissions);
    reload_plugins(&mut app, &root);
    app.code_fake_start("acme.tools", "fixture-tool");
    shoot_if_asked(&mut app, "right-bar-home");
    let bar = ButtonLocation::RightBar;
    let buttons = app.plugin_button_rects(bar).to_vec();
    assert!(app.editor.active().is_none());
    assert!(app.plugin_button_rects(ButtonLocation::TabBar).is_empty());
    assert_eq!(buttons.len(), 2);
    let [(list, _), (new, _)] = buttons[..] else {
        unreachable!()
    };
    let id = BarButtonId::Plugin(bar, 0);
    assert_eq!(app.bar_button_tooltip(id), Some((list, "智能体".into())));
    assert!(app.caption_controls().contains(&app.layout.right_bar));
    assert_eq!(list.x, new.x);
    assert!(list.bottom() < new.y);
    assert_eq!(app.layout.editor.right(), app.layout.right_bar.x);
    assert_eq!(app.layout.status.right(), app.layout.window.right());
    let click = |app: &mut App, r: Rect| {
        app.on_mouse_move(r.x + r.w / 2.0, r.y + r.h / 2.0);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        paint(app);
    };
    click(&mut app, list);
    assert!(app.plugin_button_selected(bar, 0));
    assert!(app.shown_panel_page().is_some());
    assert_eq!(app.layout.plugin_panel.right(), app.layout.right_bar.x);
    assert_eq!(app.plugin_button_rects(bar), buttons);
    // 离屏窗口没有进程事件循环，由模拟插件发回面板的空状态。
    let nodes = Json::Array(vec![node(
        "text",
        &[("text", text("请先打开本机文件夹。"))],
    )]);
    let params = Json::object([("page", text("agents")), ("nodes", nodes)]);
    app.code_message("acme.tools", &notification("winc/render", params));
    shoot_if_asked(&mut app, "right-bar-open");
    click(&mut app, list);
    assert!(!app.plugin_button_selected(bar, 0));
    assert!(app.shown_panel_page().is_none());
    click(&mut app, new);
    assert!(
        app.code_fake_sent("acme.tools")
            .iter()
            .any(|s| s.contains("winc/action") && s.contains("new"))
    );
    app.new_file();
    paint(&mut app);
    assert_eq!(app.plugin_button_rects(bar), buttons);
    assert_eq!(app.plugin_button_rects(ButtonLocation::TabBar).len(), 1);
    app.close_tab(0);
    paint(&mut app);
    assert!(app.editor.active().is_none());
    assert_eq!(app.plugin_button_rects(bar), buttons);
    app.open_path(&dir);
    paint(&mut app);
    assert!(app.editor.active().is_none());
    assert_eq!(app.plugin_button_rects(bar), buttons);
    shoot_if_asked(&mut app, "right-bar-workspace");
    app.window.controls = true;
    app.set_window_controls(WindowControls::default());
    paint(&mut app);
    assert!(app.plugin_button_rects(bar)[0].0.y >= app.layout.controls.bottom());
    app.config.plugins_active.insert("acme.tools".into(), false);
    reload_plugins(&mut app, &root);
    paint(&mut app);
    assert!(app.plugin_button_rects(bar).is_empty());
    assert_eq!(app.layout.editor.right(), original.right());
    delete_for_test(&dir).unwrap();
}
