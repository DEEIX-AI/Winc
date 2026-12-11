use super::super::issue::{Issue, Reason};
use super::super::tests::expect;
use super::super::{DialogField, Platform, Plugin};
use super::*;

fn text(value: &str) -> Json {
    Json::String(value.to_owned())
}

fn manifest(menus: &str, commands: &str, dialogs: &str) -> String {
    format!(
        r#"{{
        "id":"acme.when","name":"When","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],
        "contributes":{{
            "settings":[
                {{"key":"mode","title":"Mode","type":"choice","options":["debug","release"],"default":"debug"}},
                {{"key":"jobs","title":"Jobs","type":"number","default":4}},
                {{"key":"token","title":"Token","type":"secret"}},
                {{"key":"host","title":"Host","type":"string","default":""}}
            ],
            "inputs":[
                {{"key":"target","title":"Target","type":"text","default":"app"}},
                {{"key":"verbose","title":"Verbose","type":"boolean","default":false}}
            ],
            "commands":[{commands}],
            "menus":[{menus}],
            "dialogs":[{dialogs}]
        }}
    }}"#
    )
}

#[test]
fn menu_when_parses_settings_remote_platforms_and_nested_project_files() {
    let menus = r#"
        {"command":"copy","where":["editor"],"when":{
            "settings":{"mode":["debug","release"],"jobs":4},
            "remote":true,
            "platforms":["windows","linux"],
            "projectFiles":[".github/workflows","src/*.csproj","a/b/c/d/e/f/g/h"],
            "gitHosts":["github.com","*.gitlab*","${setting:host}"]
        }},
        {"command":"copy","where":["editor"],"when":{"settings":{"missing":"x"}}},
        {"command":"copy","where":["editor"],"when":{"settings":{"jobs":"4"}}},
        {"command":"copy","where":["editor"],"when":{"settings":{"token":""}}},
        {"command":"copy","where":["editor"],"when":{"settings":{"mode":[]}}},
        {"command":"copy","where":["editor"],"when":{"remote":"yes"}},
        {"command":"copy","where":["editor"],"when":{"values":{"mode":"debug"}}},
        {"command":"copy","where":["editor"],"when":{"projectFiles":["/abs"]}},
        {"command":"copy","where":["editor"],"when":{"projectFiles":["a/../b"]}},
        {"command":"copy","where":["editor"],"when":{"projectFiles":["a/./b"]}},
        {"command":"copy","where":["editor"],"when":{"projectFiles":["a\\b"]}},
        {"command":"copy","where":["editor"],"when":{"projectFiles":["a//b"]}},
        {"command":"copy","where":["editor"],"when":{"projectFiles":["a/"]}},
        {"command":"copy","where":["editor"],"when":{"projectFiles":["a/b/c/d/e/f/g/h/i"]}},
        {"command":"copy","where":["editor"],"when":{"platforms":[]}},
        {"command":"copy","where":["editor"],"when":{"platforms":["linux","linux"]}},
        {"command":"copy","where":["editor"],"when":{"platforms":["freebsd"]}},
        {"command":"copy","where":["editor"],"when":{"platforms":"linux"}},
        {"command":"copy","where":["editor"],"when":{"gitHosts":["GitHub.com"]}},
        {"command":"copy","where":["editor"],"when":{"gitHosts":["${setting:token}"]}}
    "#;
    let plugin = Plugin::parse(&manifest(menus, "", ""), "0.2.500").unwrap();
    assert_eq!(plugin.menus.len(), 1);
    let when = &plugin.menus[0].when;
    assert_eq!(when.remote, Some(true));
    let platforms = when.platforms.unwrap();
    assert_eq!(
        platforms.iter().collect::<Vec<_>>(),
        [Platform::Linux, Platform::Windows]
    );
    assert_eq!(
        when.project_files.as_deref().unwrap(),
        [".github/workflows", "src/*.csproj", "a/b/c/d/e/f/g/h"]
    );
    let settings = when.settings.as_ref().unwrap();
    assert_eq!(settings["mode"], [text("debug"), text("release")]);
    assert_eq!(settings["jobs"], [Json::Number(4.0)]);
    assert_eq!(
        when.git_hosts.as_deref().unwrap(),
        ["github.com", "*.gitlab*", "${setting:host}"]
    );
    assert_eq!(plugin.problems.len(), 19);
}

#[test]
fn command_when_rejects_values_and_unknown_settings() {
    let commands = r#"
        {"id":"ok","title":"Ok","command":"make","in":"terminal","when":{"remote":false,"settings":{"mode":"release"}}},
        {"id":"values","title":"Values","command":"make","in":"terminal","when":{"values":{"mode":"debug"}}},
        {"id":"unknown","title":"Unknown","command":"make","in":"terminal","when":{"settings":{"nope":1}}},
        {"id":"save","title":"Save","command":"make","in":"background","runOnSave":{"settings":{"jobs":true}}}
    "#;
    let plugin = Plugin::parse(&manifest("", commands, ""), "0.2.500").unwrap();
    let ids: Vec<&str> = plugin.commands.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["ok"]);
    assert_eq!(plugin.commands[0].when.remote, Some(false));
    assert_eq!(plugin.problems.len(), 3);
}

#[test]
fn dialog_rows_accept_key_objects_with_values_and_reject_bad_references() {
    let dialog = |fields: &str| {
        format!(
            r#"{{"id":"main","title":"Main","fields":[{fields}],
                "footer":{{"right":[{{"action":"apply"}}]}}}}"#
        )
    };
    let good = dialog(
        r#""mode",
        {"key":"target","when":{"values":{"mode":"release","verbose":[true]},"remote":false}},
        "verbose",
        {"title":"Clean","label":"Run","command":"copy","when":{"settings":{"jobs":[1,2]}}}"#,
    );
    let plugin = Plugin::parse(&manifest("", "", &good), "0.2.500").unwrap();
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    let fields = &plugin.dialogs[0].fields;
    let DialogField::Input(key, when) = &fields[1] else {
        panic!("{fields:?}");
    };
    assert_eq!(key, "target");
    assert_eq!(when.values.as_ref().unwrap()["verbose"], [Json::Bool(true)]);
    assert_eq!(fields[3].when().settings.as_ref().unwrap().len(), 1);
    assert_eq!(fields[0].when(), &When::default());

    for bad in [
        r#""mode",{"key":"target","when":{"values":{"jobs":4}}}"#,
        r#""mode",{"key":"target","when":{"values":{"mode":true}}}"#,
        r#""mode",{"key":"target","when":{"values":{"missing":"x"}}}"#,
        r#""mode",{"key":"target","when":{"settings":{"mode":1}}}"#,
        r#""mode",{"key":"target","when":{"projectFiles":["../x"]}}"#,
        r#""mode",{"title":"T","label":"L","command":"copy","when":{"values":{"jobs":1}}}"#,
    ] {
        let plugin = Plugin::parse(&manifest("", "", &dialog(bad)), "0.2.500").unwrap();
        assert!(plugin.dialogs.is_empty(), "{bad}");
        assert_eq!(plugin.problems.len(), 1, "{bad}");
    }
}

#[test]
fn keybinding_when_drops_bad_entries_and_points_at_the_condition() {
    let text = r#"{
        "id":"acme.keys","name":"Keys","version":"1.0.0","winc":">=0.2.0",
        "contributes":{
            "settings":[{"key":"mode","title":"Mode","type":"choice","options":["a","b"],"default":"a"}],
            "keybindings":[
                {"key":"ctrl+alt+1","command":"copy","language":"rust",
                 "when":{"extensions":["rs"],"settings":{"mode":"b"},"projectFiles":["Cargo.toml"]}},
                {"key":"ctrl+alt+2","command":"copy","when":{"values":{"mode":"a"}}},
                {"key":"ctrl+alt+3","snippet":"x","when":{"settings":{"missing":"x"}}}
            ]
        }
    }"#;
    let plugin = Plugin::parse(text, "0.2.500").unwrap();
    assert_eq!(plugin.keybindings.len(), 1);
    let binding = &plugin.keybindings[0];
    assert_eq!(binding.languages.as_deref(), Some(&["rust".to_owned()][..]));
    assert_eq!(
        binding.when.extensions.as_deref(),
        Some(&["rs".to_owned()][..])
    );
    assert_eq!(
        binding.when.project_files.as_deref(),
        Some(&["Cargo.toml".to_owned()][..])
    );
    let values = Issue::from(Reason::RowOnly).at("values").at("when");
    let missing = Issue::from(Reason::UnknownSetting("missing".to_owned()));
    let missing = missing.at("missing").at("settings").at("when");
    assert_eq!(
        plugin.problems,
        [
            expect::named("keybindings", 2, "ctrl+alt+2", values),
            expect::named("keybindings", 3, "ctrl+alt+3", missing),
        ]
    );

    // 清单诊断与 `winc plugin check` 把两个问题分别定位到 `values` 键和未声明的设置键。
    let column = |line: usize, part: &str| text.lines().nth(line).unwrap().find(part).unwrap();
    let located: Vec<_> = crate::plugin::authoring::check(text, "0.2.500")
        .iter()
        .map(|problem| (problem.start.line, problem.start.column, problem.error))
        .collect();
    assert_eq!(
        located,
        [
            (7, column(7, "\"values\""), true),
            (8, column(8, "\"missing\""), true),
        ]
    );
}

#[test]
fn settings_and_values_hold_against_current_values() {
    let when = When {
        settings: Some(BTreeMap::from([(
            "mode".to_owned(),
            vec![text("debug"), text("test")],
        )])),
        values: Some(BTreeMap::from([(
            "jobs".to_owned(),
            vec![Json::Number(2.0)],
        )])),
        ..When::default()
    };
    let debug = text("debug");
    let release = text("release");
    assert!(when.settings_hold(|key| (key == "mode").then_some(&debug)));
    assert!(!when.settings_hold(|key| (key == "mode").then_some(&release)));
    assert!(!when.settings_hold(|_| None));
    assert!(when.values_hold(|key| (key == "jobs").then_some(Json::Number(2.0))));
    assert!(!when.values_hold(|_| Some(Json::Number(3.0))));
    assert!(!when.values_hold(|_| None));
    assert!(When::default().settings_hold(|_| None));
    assert!(When::default().values_hold(|_| None));
}

#[test]
fn segment_wildcards_match_within_one_segment() {
    for (pattern, name) in [
        ("*.csproj", "App.csproj"),
        ("Cargo.toml", "Cargo.toml"),
        ("*", ".github"),
        ("a*b*c", "abc"),
        ("a*b*c", "a-b-b-c"),
        ("*rc*", ".eslintrc.json"),
    ] {
        assert!(segment_matches(pattern, name), "{pattern} {name}");
    }
    for (pattern, name) in [
        ("*.csproj", "App.csproj.bak"),
        ("Cargo.toml", "cargo.toml"),
        ("a*a", "a"),
        ("a*b", "ba"),
        ("x*", "yx"),
    ] {
        assert!(!segment_matches(pattern, name), "{pattern} {name}");
    }
}
