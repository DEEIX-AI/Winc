//! 插件菜单和栏按钮的呈现及操作。

use winc_config::plugin::ButtonLocation;
use winit::window::Theme;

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
    let tab = ButtonLocation::TabBar;
    assert_eq!(app.plugin_button_rects(tab).len(), 1);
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
    for rect in [
        app.plugin_button_rects(tab)[0].0,
        app.hits.plugin_status[0].0,
    ] {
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
    assert!(app.plugin_button_rects(tab).is_empty());
    assert_eq!(app.hits.plugin_status.len(), 1);
    app.open_path(&dir.join("a.txt"));
    shoot_if_asked(&mut app, "plugin-buttons-unmatched");
    assert!(app.plugin_button_rects(tab).is_empty());
    assert!(app.hits.plugin_status.is_empty());
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_toolbar_tracks_the_active_document_and_runs_buttons() {
    use crate::theme::{BUTTON, PLUGIN_TOOLBAR_HEIGHT, TAB_GAP};

    let dir = sample_folder("plugin-toolbar");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "tools",
        r#"{
            "id":"tools","name":"Tools","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"buttons":[
                {"command":"selectAll","where":"toolbar","title":"Select All",
                 "icon":"select.svg","when":{"languages":["rust"]}},
                {"command":"selectAll","where":"toolbar","title":"Select Source",
                 "when":{"languages":["rust"]}}
            ]}
        }"#,
    );
    winc_backend::fs::write(
        plugins.join("tools/select.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
              <path d="M2 2H14V14H2Z"/>
            </svg>"#,
    )
    .unwrap();

    let mut app = app_with(&dir.join("a.txt"), false);
    let unmatched = app.editor.active.unwrap();
    app.open_path(&dir.join("short.rs"));
    let matching = app.editor.active.unwrap();
    paint_once(&mut app);
    let original = app.layout.editor;
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("tools".into(), true);
    app.state.approve_plugin("tools", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    paint_once(&mut app);

    let bar = app.layout.plugin_toolbar;
    let location = ButtonLocation::Toolbar;
    assert_eq!((bar.x, bar.y, bar.w), (original.x, original.y, original.w));
    assert_eq!(bar.y, app.layout.tabs.bottom());
    assert_eq!(bar.h, PLUGIN_TOOLBAR_HEIGHT);
    assert_eq!(app.layout.editor.y, bar.bottom());
    assert_eq!(app.layout.text.y, bar.bottom());
    assert_eq!(app.layout.editor.bottom(), original.bottom());
    let &[(icon, 0), (text, 1)] = app.plugin_button_rects(location) else {
        panic!("插件工具栏缺少按清单顺序排列的按钮");
    };
    assert_eq!(icon.w, BUTTON);
    assert_eq!(icon.right() + TAB_GAP, bar.right());
    assert!(text.right() <= icon.x);
    for (theme, name) in [
        (Theme::Light, "plugin-toolbar-matching"),
        (Theme::Dark, "plugin-toolbar-matching-dark"),
    ] {
        app.set_theme(theme);
        shoot_if_asked(&mut app, name);
        #[cfg(unix)]
        {
            assert!(near(
                pixel(&app, (bar.x + 12.0, centre(bar).1)),
                app.palette.editor_bg
            ));
            assert!(near(pixel(&app, centre(icon)), app.palette.text_muted));
        }
    }
    app.set_theme(Theme::Light);

    let (x, y) = centre(icon);
    app.on_mouse_move(x, y);
    assert_eq!(app.pointer.hover, Hover::PluginButton(location, 0));
    assert!(app.pointer.hover.has_tooltip());
    let tip = Some((icon, "Select All".to_owned()));
    assert_eq!(app.plugin_button_tooltip(location, 0), tip);
    #[cfg(unix)]
    assert_eq!(crate::view::tests::tooltip(&app), tip);
    assert!(app.editor.active().unwrap().selection.is_empty());
    app.on_mouse_down(MouseButton::Left);
    assert!(app.plugin_button_pressed(location, 0));
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.editor.active().unwrap().selection.is_empty());
    assert_eq!(
        app.history.commands.first(),
        Some(&crate::keymap::Action::SelectAll)
    );

    app.activate_tab(unmatched);
    paint_once(&mut app);
    assert_eq!(app.layout.plugin_toolbar.h, 0.0);
    assert_eq!(app.layout.editor, original);
    assert_eq!(app.plugin_button_at(x, y), None);
    shoot_if_asked(&mut app, "plugin-toolbar-unmatched");

    app.activate_tab(matching);
    paint_once(&mut app);
    assert_eq!(app.layout.plugin_toolbar, bar);
    app.editor.show_log("Git Log");
    app.editor
        .choose_active_language(winc_syntax::by_id("rust").unwrap());
    paint_once(&mut app);
    assert_eq!(app.layout.plugin_toolbar.h, 0.0);
    assert!(app.plugin_button_rects(location).is_empty());

    app.activate_tab(matching);
    app.editor
        .choose_active_language(winc_syntax::by_id("text").unwrap());
    paint_once(&mut app);
    assert_eq!(app.layout.plugin_toolbar.h, 0.0);
    assert_eq!(app.layout.editor, original);
    assert!(app.plugin_button_rects(location).is_empty());

    app.editor
        .choose_active_language(winc_syntax::by_id("rust").unwrap());
    app.run_action(crate::keymap::Action::SplitDown);
    paint_once(&mut app);
    let [upper, lower] = app.panes.rects[..] else {
        panic!("缺少上下拆分的窗格");
    };
    assert_eq!(app.layout.plugin_toolbar.y, lower.tabs.bottom());
    assert_eq!(app.layout.editor.y, lower.editor.y + bar.h);
    assert_eq!(app.plugin_button_rects(location).len(), 2);
    app.with_pane(upper.id, |app| {
        assert_eq!(app.layout.plugin_toolbar.h, 0.0);
        assert_eq!(app.layout.editor, upper.editor);
        assert!(app.plugin_button_rects(location).is_empty());
    });
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_bars_show_the_first_four_matching_buttons() {
    let dir = sample_folder("plugin-button-languages");
    let plugins = dir.join("plugins");
    let languages = [
        ("a", "rust", "short.rs"),
        ("b", "python", "main.py"),
        ("c", "go", "main.go"),
        ("d", "ruby", "main.rb"),
        ("e", "php", "index.php"),
        ("f", "javascript", "app.js"),
    ];
    // 除第一个插件外，其余五个插件的按钮在纯文本文档中同时成立。
    for (index, (id, language, file)) in languages.iter().enumerate() {
        let shared = if index == 0 { "" } else { r#","text""# };
        manifest(
            &plugins,
            id,
            &format!(
                r#"{{"id":"lang.{id}","name":"Lang {id}","version":"1.0.0","winc":">=0.2.0",
                    "contributes":{{"buttons":[
                        {{"command":"selectAll","where":"tabBar","title":"Run {id}",
                          "when":{{"languages":["{language}"{shared}]}}}}
                    ]}}}}"#
            ),
        );
        winc_backend::fs::write(dir.join(file), b"x\n").unwrap();
    }
    // 同一插件在状态栏上的前四个按钮只在 Python 文档中成立，第五个按钮没有条件。
    manifest(
        &plugins,
        "g",
        r#"{"id":"lang.g","name":"Lang g","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"buttons":[
                {"command":"selectAll","where":"statusBar","title":"G1",
                 "when":{"languages":["python"]}},
                {"command":"selectAll","where":"statusBar","title":"G2",
                 "when":{"languages":["python"]}},
                {"command":"selectAll","where":"statusBar","title":"G3",
                 "when":{"languages":["python"]}},
                {"command":"selectAll","where":"statusBar","title":"G4",
                 "when":{"languages":["python"]}},
                {"command":"selectAll","where":"statusBar","title":"G5"}
            ]}}"#,
    );

    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("app.js"));
    app.config.plugins_enabled = Some(true);
    for id in ["a", "b", "c", "d", "e", "f", "g"] {
        let id = format!("lang.{id}");
        app.config.plugins_active.insert(id.clone(), true);
        app.state.approve_plugin(&id, "1.0.0", &[]);
    }
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    let titles = |app: &mut App, bar: ButtonLocation| -> Vec<String> {
        paint(app);
        app.visible_plugin_buttons(bar)
            .iter()
            .map(|button| button.title.clone())
            .collect()
    };

    let tab = ButtonLocation::TabBar;
    assert_eq!(titles(&mut app, tab), ["Run f"]);
    let last = app.plugin_button_rects(tab)[0].0;
    app.open_path(&dir.join("short.rs"));
    assert_eq!(titles(&mut app, ButtonLocation::TabBar), ["Run a"]);
    assert!(titles(&mut app, ButtonLocation::StatusBar).is_empty());

    app.open_path(&dir.join("app.js"));
    paint(&mut app);
    // 显示列表已更新而按钮区域尚未重新布局时，隐藏的按钮不响应指针。
    app.editor
        .choose_active_language(winc_syntax::by_id("text").unwrap());
    app.sync_plugin_buttons();
    assert_eq!(app.plugin_button_at(last.x + 1.0, last.y + 1.0), None);
    app.open_path(&dir.join("a.txt"));
    shoot_if_asked(&mut app, "plugin-buttons-first-four");
    assert_eq!(
        titles(&mut app, ButtonLocation::TabBar),
        ["Run b", "Run c", "Run d", "Run e"]
    );
    let shown: Vec<_> = app
        .plugin_button_rects(tab)
        .iter()
        .map(|&(_, i)| i)
        .collect();
    assert_eq!(shown, [1, 2, 3, 4]);
    assert!(app.plugin_button_at(last.x + 1.0, last.y + 1.0) == Some((ButtonLocation::TabBar, 1)));
    assert!(titles(&mut app, ButtonLocation::StatusBar).is_empty());

    app.open_path(&dir.join("main.py"));
    assert_eq!(titles(&mut app, ButtonLocation::TabBar), ["Run b"]);
    assert_eq!(
        titles(&mut app, ButtonLocation::StatusBar),
        ["G1", "G2", "G3", "G4"]
    );

    assert_eq!(app.settings.listed.plugin_details_page.len(), 7);
    assert!((0..6).all(|index| !plugin_has_problem(&app, index, "Run ")));
    assert!(plugin_has_problem(&app, 6, "G5"));
    assert!(!plugin_has_problem(&app, 6, "G4"));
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
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        plugins.clone(),
        &[],
        || true,
    ))));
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
    // 收起的各项来自同一个插件：子菜单用插件名称。
    assert!(matches!(&entries[2], MenuEntry::Submenu(label, items)
        if label == "Menus" && items.len() == 4));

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

    assert!(plugin_has_problem(&app, 0, "doesNotExist"));
    assert!(plugin_has_problem(&app, 0, "unknownButton"));
    assert!(plugin_has_problem(&app, 0, "Fifth"));
    assert!(!plugin_has_problem(&app, 0, "menus.foreign"));

    // 收起的各项来自多个插件：子菜单仍为「插件」。
    manifest(
        &plugins,
        "extra",
        r#"{
            "id":"extra","name":"Extra","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"menus":[{"command":"selectAll","where":["editor"],"title":"Five"}]}
        }"#,
    );
    app.config.plugins_active.insert("extra".into(), true);
    app.state.approve_plugin("extra", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(0, 2);
    let mut entries = Vec::new();
    app.add_plugin_menu(&MenuTarget::Editor(doc), &mut entries);
    assert!(
        matches!(&entries[0], MenuEntry::Submenu(label, items)
        if label == t!("settings-plugins-module") && items.len() == 5),
        "{entries:?}"
    );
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

#[test]
fn plugin_buttons_follow_the_selection_read_as_input() {
    let dir = search_folder("plugin-buttons-selection");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "sel",
        r#"{
            "id":"sel","name":"Selection","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{
                "commands":[{"id":"sort","title":"Sort","command":"sort","in":"background",
                             "stdin":"selection","output":"replaceSelection"}],
                "buttons":[{"command":"sel.sort","where":"tabBar","title":"Sort"}]
            }
        }"#,
    );
    let file = dir.join("lines.txt");
    winc_backend::fs::write(&file, b"b\na\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("sel".into(), true);
    app.state
        .approve_plugin("sel", "1.0.0", &[winc_config::plugin::Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    paint(&mut app);
    assert!(app.plugin_button_rects(ButtonLocation::TabBar).is_empty());

    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(0, 3);
    paint(&mut app);
    assert_eq!(app.plugin_button_rects(ButtonLocation::TabBar).len(), 1);
    delete_for_test(&dir).unwrap();
}
