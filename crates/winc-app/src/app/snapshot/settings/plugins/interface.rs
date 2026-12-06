//! 插件菜单和栏按钮的呈现及操作。

use winc_config::plugin::ButtonLocation;

use super::*;
use crate::app::input::context_menu::{MenuEntry, MenuTarget};

fn centre(rect: cpui_render::Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

#[test]
fn plugin_buttons_draw_click_and_follow_project_and_document() {
    let dir = search_folder("plugin-buttons");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "bars",
        r#"{
            "id":"bars","name":"Toolbar","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"buttons":[
                {"command":"selectAll","where":"tabBar","title":"Select All",
                 "icon":"icons/select.svg","when":{"languages":["rust"],"extensions":["RS"]}},
                {"command":"selectAll","where":"statusBar","title":"Select Source",
                 "when":{"fileNames":["short.rs"],"projectFiles":[".idea"]}}
            ]}
        }"#,
    );
    let icons = plugins.join("bars/icons");
    winc_backend::fs::create_dir_all(&icons).unwrap();
    winc_backend::fs::write(
        icons.join("select.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
              <path d="M2 2H14V14H2Z"/>
            </svg>"#,
    )
    .unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("bars".into(), true);
    app.state.approve_plugin("bars", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    paint(&mut app);
    assert_eq!(app.plugin_tab_rects().len(), 1);
    assert!(
        app.visible_plugin_buttons(ButtonLocation::TabBar)[0]
            .pixels
            .is_some()
    );
    assert!(app.hits.plugin_status.is_empty());

    let marker = dir.join(".idea");
    winc_backend::fs::create_dir_all(&marker).unwrap();
    app.apply_changes(winc_editor::Changes {
        paths: vec![marker.clone()],
        ..Default::default()
    });
    shoot_if_asked(&mut app, "plugin-buttons-both-bars");
    assert_eq!(app.hits.plugin_status.len(), 1);
    for rect in [app.plugin_tab_rects()[0].0, app.hits.plugin_status[0].0] {
        let doc = app.editor.active_mut().unwrap();
        doc.selection = winc_core::Selection::point(0);
        click(&mut app, centre(rect));
        assert!(!app.editor.active().unwrap().selection.is_empty());
        assert_eq!(
            app.history.commands.first(),
            Some(&crate::keymap::Action::SelectAll)
        );
    }

    app.editor
        .choose_active_language(winc_syntax::by_id("text").unwrap());
    paint(&mut app);
    assert!(app.plugin_tab_rects().is_empty());
    assert_eq!(app.hits.plugin_status.len(), 1);
    app.open_path(&dir.join("a.txt"));
    shoot_if_asked(&mut app, "plugin-buttons-unmatched");
    assert!(app.plugin_tab_rects().is_empty());
    assert!(app.hits.plugin_status.is_empty());
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_menus_follow_locations_selection_and_platform() {
    let dir = search_folder("plugin-menus");
    let plugins = dir.join("plugins");
    let foreign = if cfg!(windows) { "macos" } else { "windows" };
    manifest(
        &plugins,
        "menus",
        &format!(
            r#"{{
            "id":"menus","name":"Menus","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{{
                "commands":[{{"id":"foreign","title":"Foreign","command":"echo hidden",
                              "platforms":["{foreign}"],"in":"background"}}],
                "snippets":[{{"language":"*","path":"snippets.json"}}],
                "menus":[
                    {{"command":"selectAll","where":["file","tab","editor"],"title":"One"}},
                    {{"command":"snippet:menus.Wrap Selection","where":["selection"]}},
                    {{"command":"selectAll","where":["selection"],"title":"Three"}},
                    {{"command":"selectAll","where":["editor","selection"],"title":"Four"}},
                    {{"command":"menus.foreign","where":["editor"]}},
                    {{"command":"doesNotExist","where":["editor"]}},
                    {{"command":"selectAll","where":["folder"],"title":"Project root"}}
                ],
                "buttons":[
                    {{"command":"menus.foreign","where":"statusBar","title":"Foreign"}},
                    {{"command":"selectAll","where":"statusBar","title":"First"}},
                    {{"command":"selectAll","where":"statusBar","title":"Second"}},
                    {{"command":"selectAll","where":"statusBar","title":"Third"}},
                    {{"command":"selectAll","where":"statusBar","title":"Fourth"}},
                    {{"command":"selectAll","where":"statusBar","title":"Fifth"}},
                    {{"command":"unknownButton","where":"tabBar","title":"Unknown"}}
                ]
            }}
        }}"#
        ),
    );
    winc_backend::fs::write(
        plugins.join("menus/snippets.json"),
        br#"{"Wrap Selection":{"prefix":"wrap","body":"[$TM_SELECTED_TEXT]"}}"#,
    )
    .unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("menus".into(), true);
    app.state.approve_plugin(
        "menus",
        "1.0.0",
        &[winc_config::plugin::Permission::Process],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    let doc = app.editor.active().unwrap().id;

    let mut entries = vec![MenuEntry::Item(MenuCommand::Copy, true)];
    app.add_plugin_menu(&MenuTarget::Editor(doc), &mut entries);
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[1], MenuEntry::Separator);
    assert!(entries[2..].iter().all(|entry| matches!(
        entry,
        MenuEntry::Item(MenuCommand::PluginContribution(_), true)
    )));

    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(0, 2);
    let mut entries = vec![MenuEntry::Item(MenuCommand::Copy, true)];
    app.add_plugin_menu(&MenuTarget::Editor(doc), &mut entries);
    assert!(matches!(&entries[2], MenuEntry::Submenu(label, items)
        if label == t!("settings-plugins-module") && items.len() == 4));

    for at in [
        MenuTarget::Tree(None),
        MenuTarget::Tree(Some(dir.join("short.rs"))),
        MenuTarget::Tab(doc),
    ] {
        let mut entries = Vec::new();
        app.add_plugin_menu(&at, &mut entries);
        assert_eq!(entries.len(), 1);
    }

    let workspace = app.editor.workspace.as_mut().unwrap();
    workspace.select_paths(&[dir.join("short.rs"), dir.join("a.txt")]);
    let mut entries = Vec::new();
    app.add_plugin_menu(&MenuTarget::Tree(Some(dir.join("short.rs"))), &mut entries);
    assert!(entries.is_empty());

    paint(&mut app);
    let buttons: Vec<_> = app
        .visible_plugin_buttons(ButtonLocation::StatusBar)
        .iter()
        .map(|button| button.title.as_str())
        .collect();
    assert_eq!(buttons, ["First", "Second", "Third", "Fourth"]);
    assert!(
        app.visible_plugin_buttons(ButtonLocation::TabBar)
            .is_empty()
    );

    app.open_context_menu(MenuTarget::Editor(doc), (400.0, 160.0));
    let menu = app.overlays.context_menu.as_ref().unwrap();
    let MenuEntry::Submenu(_, entries) = menu.entries.last().unwrap() else {
        panic!("缺少插件子菜单");
    };
    let command = entries
        .iter()
        .find_map(|item| match item {
            MenuEntry::Item(command, true)
                if app.menu_label(*command).title == "Wrap Selection" =>
            {
                Some(*command)
            }
            _ => None,
        })
        .unwrap();
    app.run_menu_command(command);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .starts_with("[fn]")
    );

    let details = &app.settings.listed.plugin_expanded_details[0];
    assert!(details.contains("doesNotExist"));
    assert!(details.contains("unknownButton"));
    assert!(details.contains("Fifth"));
    assert!(!details.contains("menus.foreign"));
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_tree_menus_check_each_selected_target() {
    let dir = search_folder("plugin-tree-selection");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "targets",
        r#"{
            "id":"targets","name":"Targets","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{
                "commands":[
                    {"id":"many","title":"Many","command":"echo ${files:paths}",
                     "in":"background"},
                    {"id":"mixed","title":"Mixed","command":"echo ${files:names} ${file:dir}",
                     "in":"background"},
                    {"id":"simple","title":"Simple","command":"echo simple",
                     "in":"background"}
                ],
                "menus":[
                    {"command":"targets.many","where":["file","folder"]},
                    {"command":"targets.many","where":["file"]},
                    {"command":"targets.many","where":["file","folder"],
                     "when":{"extensions":["rs"]}},
                    {"command":"targets.mixed","where":["file","folder"]},
                    {"command":"targets.simple","where":["file","folder"]},
                    {"command":"selectAll","where":["file","folder"]}
                ]
            }
        }"#,
    );
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("targets".into(), true);
    app.state.approve_plugin(
        "targets",
        "1.0.0",
        &[winc_config::plugin::Permission::Process],
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));

    let file = dir.join("short.rs");
    let menu = MenuTarget::Tree(Some(file.clone()));
    for (other, expected) in [
        (dir.join("a.txt"), &[0, 1][..]),
        (dir.join("src"), &[0][..]),
    ] {
        app.editor
            .workspace
            .as_mut()
            .unwrap()
            .select_paths(&[file.clone(), other]);
        let mut entries = Vec::new();
        app.add_plugin_menu(&menu, &mut entries);
        assert_eq!(
            entries,
            expected
                .iter()
                .map(|&index| MenuEntry::Item(MenuCommand::PluginContribution(index), true))
                .collect::<Vec<_>>()
        );
    }
    delete_for_test(&dir).unwrap();
}
