//! 插件设置页「按钮与命令」一组说明每个按钮和命令为何不显示。

use winc_config::plugin::{Permission, Platform};

use super::*;
use crate::keymap::Action;

/// 返回插件目录中所在目录名为 `folder` 的插件的序号。
fn plugin_index(app: &App, folder: &str) -> usize {
    (0..app.settings.listed.plugins)
        .position(|index| {
            app.plugin_folder_at(index)
                .is_some_and(|path| path.ends_with(folder))
        })
        .unwrap()
}

/// 打开目录名为 `folder` 的插件的设置页，返回「按钮与命令」各行的标题、是否显示和说明。
fn shown(app: &mut App, folder: &str) -> Vec<(String, Option<bool>, String)> {
    paint(app);
    app.open_plugin_settings(plugin_index(app, folder));
    (app.settings.listed.plugin_shown.iter())
        .map(|line| (line.title.clone(), line.shown, line.detail.clone()))
        .collect()
}

fn row(title: &str, shown: bool, detail: &str) -> (String, Option<bool>, String) {
    (title.to_owned(), Some(shown), detail.to_owned())
}

/// 每个不显示的按钮和命令说明原因：权限、重复、目标、系统、数量上限，显示条件中不成立的
/// 一项，命令缺少的东西，栏已满，状态栏隐藏，以及没有文档。显示的按钮说明是否收在「更多」
/// 菜单中。插件未开启、未批准或被同一标识的插件覆盖时，原因只在组标题下方说明一次。
#[test]
fn the_plugin_page_says_why_each_button_and_command_is_hidden() {
    let dir = search_folder("plugin-shown-reasons");
    let plugins = dir.join("plugins");
    let elsewhere = match Platform::LOCAL {
        Platform::Linux => Platform::Macos,
        _ => Platform::Linux,
    };
    let text = r#"{
        "id":"acme.why","name":"Why","version":"1.0.0","winc":">=0.2.0",
        "permissions":[{"kind":"process","command":"tool"},{"kind":"process","command":"other"}],
        "contributes":{
            "settings":[{"key":"mode","title":"Mode","type":"choice",
                         "options":["debug","release"],"default":"debug"}],
            "commands":[
                {"id":"go","title":"Go","command":"tool","in":"background"},
                {"id":"far","title":"Far","command":"tool","in":"background",
                 "platforms":["@ELSEWHERE@"]},
                {"id":"sel","title":"Sel","command":"tool","in":"background","stdin":"selection"},
                {"id":"other","title":"Other","command":"other","in":"background"},
                {"id":"go","title":"Go Again","command":"tool","in":"background"},
                {"id":"lang","title":"Lang","command":"tool","in":"background",
                 "when":{"languages":["python"]}},
                {"id":"ext","title":"Ext","command":"tool","in":"background",
                 "when":{"extensions":["py"]}},
                {"id":"names","title":"Names","command":"tool","in":"background",
                 "when":{"fileNames":["Makefile"]}},
                {"id":"files","title":"Files","command":"tool","in":"background",
                 "when":{"projectFiles":["missing.txt"]}},
                {"id":"mode","title":"Mode","command":"tool","in":"background",
                 "when":{"settings":{"mode":"release"}}},
                {"id":"remote","title":"Remote","command":"tool","in":"background",
                 "when":{"remote":true}},
                {"id":"os","title":"Os","command":"tool","in":"background",
                 "when":{"platforms":["@ELSEWHERE@"]}},
                {"id":"git","title":"Git","command":"tool","in":"background",
                 "when":{"gitHosts":["github.com"]}}
            ],
            "buttons":[
                {"command":"go","where":"toolbar","title":"Go"},
                {"command":"far","where":"toolbar","title":"Far"},
                {"command":"other","where":"toolbar","title":"Other"},
                {"command":"missing","where":"toolbar","title":"Missing"},
                {"command":"sel","where":"toolbar","title":"Sel"},
                {"command":"selectAll","where":"toolbar","title":"Lang",
                 "when":{"languages":["python"]}},
                {"command":"nextPane","where":"toolbar","title":"Pane"},
                {"command":"selectAll","where":"toolbar","title":"Extra"},
                {"command":"selectAll","where":"tabBar","title":"Tab"},
                {"command":"selectAll","where":"statusBar","title":"Status"}
            ]
        }
    }"#;
    manifest(
        &plugins,
        "why",
        &text.replace("@ELSEWHERE@", elsewhere.key()),
    );
    // 排在前面的插件占满标签栏，工具栏按钮多于四个，排在最后的收进「更多」菜单。
    let buttons: Vec<String> = ["toolbar", "tabBar"]
        .iter()
        .flat_map(|bar| {
            (1..=4).map(move |n| {
                format!(r#"{{"command":"selectAll","where":"{bar}","title":"{bar} {n}"}}"#)
            })
        })
        .collect();
    let other = format!(
        r#"{{"id":"a.other","name":"Other","version":"1.0.0","winc":">=0.2.0",
            "contributes":{{"buttons":[{}]}}}}"#,
        buttons.join(",")
    );
    manifest(&plugins, "other", &other);
    let command = |id: &str| {
        format!(
            r#"{{"id":"{id}","name":"{id}","version":"1.0.0","winc":">=0.2.0",
                "permissions":["process"],"contributes":{{"commands":[
                {{"id":"x","title":"X","command":"tool","in":"background"}}]}}}}"#
        )
    };
    manifest(&plugins, "off", &command("acme.off"));
    manifest(&plugins, "new", &command("acme.new"));
    manifest(&plugins, "dup1", &command("acme.dup"));
    manifest(&plugins, "dup2", &command("acme.dup"));
    manifest(&plugins, "over", &command("acme.over"));
    let dev = dir.join("dev");
    manifest(&dev, "over", &command("acme.over"));

    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.config.plugins_enabled = Some(true);
    let process = [Permission::Process];
    let why = [
        Permission::Program("other".into()),
        Permission::Program("tool".into()),
    ];
    for (id, active, permissions) in [
        ("acme.why", true, &why[..]),
        ("a.other", true, &[]),
        ("acme.off", false, &process),
        ("acme.new", true, &[]),
        ("acme.dup", true, &process),
        ("acme.over", true, &process),
    ] {
        app.config.plugins_active.insert(id.into(), active);
        if id != "acme.new" {
            app.state.approve_plugin(id, "1.0.0", permissions);
        }
    }
    // 撤销运行 `other` 的权限，运行它的命令不再收集。
    let revoked = Permission::Program("other".into());
    app.state
        .set_plugin_grant("acme.why", "1.0.0", &why, &revoked, false);
    let catalog = PluginCatalog::load(plugins.clone(), &[dev.join("over")], || true);
    app.receive_plugins(Some(Arc::new(catalog)));

    let platform = |platforms: &str| t!("settings-plugin-hidden-platform", platforms = platforms);
    let list = |values: &str| values.to_owned();
    let pane = t!(
        "settings-plugin-hidden-action",
        title = Action::NextPane.title()
    );
    let palette = t!("settings-plugin-shown-palette");
    let more = t!("settings-plugin-shown-more");
    assert_eq!(
        shown(&mut app, "why"),
        [
            row("Go", true, more),
            row("Far", false, &platform(elsewhere.name())),
            row("Other", false, t!("settings-plugin-hidden-permission")),
            row("Missing", false, t!("settings-plugin-hidden-target")),
            row("Sel", false, t!("settings-plugin-hidden-selection")),
            row(
                "Lang",
                false,
                &t!("settings-plugin-hidden-languages", values = list("Python"))
            ),
            row("Pane", false, &pane),
            row(
                "Extra",
                false,
                &t!("settings-plugin-hidden-limit", limit = 4)
            ),
            row("Tab", false, &t!("settings-plugin-hidden-full", limit = 4)),
            row("Status", true, ""),
            row("Go", true, palette),
            row("Far", false, &platform(elsewhere.name())),
            row("Sel", false, t!("settings-plugin-hidden-selection")),
            row("Other", false, t!("settings-plugin-hidden-permission")),
            row("Go Again", false, t!("settings-plugin-hidden-repeated")),
            row(
                "Lang",
                false,
                &t!("settings-plugin-hidden-languages", values = list("Python"))
            ),
            row(
                "Ext",
                false,
                &t!("settings-plugin-hidden-extensions", values = list(".py"))
            ),
            row(
                "Names",
                false,
                &t!(
                    "settings-plugin-hidden-file-names",
                    values = list("Makefile")
                )
            ),
            row(
                "Files",
                false,
                &t!(
                    "settings-plugin-hidden-project-files",
                    values = list("missing.txt")
                )
            ),
            row(
                "Mode",
                false,
                &t!("settings-plugin-hidden-settings", keys = list("mode"))
            ),
            row("Remote", false, t!("settings-plugin-hidden-remote")),
            row(
                "Os",
                false,
                &t!(
                    "settings-plugin-hidden-platforms",
                    platforms = elsewhere.name()
                )
            ),
            row(
                "Git",
                false,
                &t!(
                    "settings-plugin-hidden-git-hosts",
                    values = list("github.com")
                )
            ),
        ]
    );
    assert_eq!(shown(&mut app, "other")[0], row("toolbar 1", true, ""));
    let installed = format!("plugins{}over", std::path::MAIN_SEPARATOR);
    for (folder, reason) in [
        ("off", t!("settings-plugin-hidden-off")),
        ("new", t!("settings-plugin-hidden-not-approved")),
        ("dup2", t!("settings-plugin-hidden-duplicate")),
        (installed.as_str(), t!("settings-plugin-hidden-overridden")),
    ] {
        assert_eq!(shown(&mut app, folder), [("X".into(), None, String::new())]);
        let note = t!("settings-plugin-shown-blocked", reason = reason);
        assert_eq!(app.settings.listed.plugin_shown_note, Some(note));
    }

    // 隐藏状态栏后其中的按钮随之说明，没有文档时按钮都不显示。
    app.config.status_bar = Some(false);
    let status = row("Status", false, t!("settings-plugin-hidden-status-bar"));
    assert_eq!(shown(&mut app, "why")[9], status);
    app.close_settings();
    let mut blank = blank_app(false);
    blank.config = app.config.clone();
    blank.state = app.state.clone();
    blank.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    let no_document = row("Go", false, t!("settings-plugin-hidden-no-document"));
    assert_eq!(shown(&mut blank, "why")[0], no_document);
    delete_for_test(&dir).unwrap();
}

/// 按系统或条件分开写的同名命令在「按钮与命令」中只占一行：有一条显示就算显示，各条合起来
/// 适用的系统少于插件支持的系统时写在种类之后。
#[test]
fn commands_sharing_a_title_are_one_row() {
    let dir = search_folder("plugin-shown-variants");
    let plugins = dir.join("plugins");
    manifest(
        &plugins,
        "open",
        r#"{"id":"acme.open","name":"Open","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],"contributes":{"commands":[
            {"id":"open","title":"Reveal","in":"background",
             "command":{"macos":"open","windows":"explorer.exe","default":"xdg-open"}},
            {"id":"py","title":"Lint","command":"lint","in":"background",
             "when":{"languages":["python"]}},
            {"id":"rs","title":"Lint","command":"lint","in":"background",
             "when":{"languages":["rust"]}},
            {"id":"mac","title":"Mac","command":"open","in":"background",
             "platforms":["macos"]}]}}"#,
    );
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme.open".into(), true);
    app.state
        .approve_plugin("acme.open", "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));

    let palette = t!("settings-plugin-shown-palette");
    let rows = shown(&mut app, "open");
    assert_eq!(
        rows[..2],
        [row("Reveal", true, palette), row("Lint", true, palette)]
    );
    assert_eq!(rows.len(), 3);
    let command = t!("settings-plugin-shown-command");
    let mac = t!(
        "settings-plugin-shown-systems",
        kind = command,
        platforms = Platform::Macos.name()
    );
    let kinds: Vec<_> = (app.settings.listed.plugin_shown.iter())
        .map(|line| line.kind.as_str())
        .collect();
    assert_eq!(kinds, [command, command, mac.as_str()]);
    delete_for_test(&dir).unwrap();
}
