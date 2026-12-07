//! 清单问题的说明文字、位置与几类取值的校验。

use super::super::authoring::{check, check_with};
use super::super::issue::{Expected, Issue, Reason};
use super::super::keys::{COMMAND_LOCATIONS, TOOL_FIELDS};
use super::super::*;
use super::expect;

/// 用 `contributes` 的内容拼出清单。
fn manifest(contributes: &str) -> String {
    format!(
        r#"{{"id":"acme.lua","name":"Lua","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],"contributes":{contributes}}}"#
    )
}

fn parse(contributes: &str) -> Plugin {
    Plugin::parse(&manifest(contributes), "0.2.500").unwrap()
}

/// 返回问题的起始行列（从 1 开始）与是否为错误。
fn located(text: &str) -> Vec<(usize, usize, bool)> {
    check(text, "0.2.500")
        .iter()
        .map(|problem| {
            (
                problem.start.line + 1,
                problem.start.column + 1,
                problem.error,
            )
        })
        .collect()
}

#[test]
fn problems_name_the_entry_and_say_what_is_expected() {
    let plugin = parse(r#"{"commands":[{"id":"build","title":"Build","command":"make"}]}"#);
    let issue = Issue::from(Reason::MissingOneOf("in", COMMAND_LOCATIONS));
    assert_eq!(
        plugin.problems,
        [expect::named("commands", 1, "build", issue)]
    );

    let plugin =
        parse(r#"{"commands":[{"id":"a.b","title":"B","command":"make","in":"terminal"}]}"#);
    let issue = Issue::from(Reason::DottedId("a.b".to_owned())).at("id");
    assert_eq!(
        plugin.problems,
        [expect::named("commands", 1, "a.b", issue)]
    );

    // 拼错的键只报告，条目照常使用。
    let plugin =
        parse(r#"{"languageServers":[{"language":"lua","command":"lua-ls","platform":[]}]}"#);
    assert_eq!(plugin.language_servers.len(), 1);
    let issue = Issue::from(Reason::UnknownKey(Some("platforms"), TOOL_FIELDS)).at("platform");
    assert_eq!(
        plugin.problems,
        [expect::named("languageServers", 1, "lua", issue)]
    );

    let plugin = parse(r#"{"themes":[1]}"#);
    let issue = Issue::from(Reason::Type(Expected::String));
    assert_eq!(plugin.problems, [expect::unnamed("themes", 1, issue)]);
}

#[test]
fn each_problem_is_located_at_its_own_entry_with_its_severity() {
    let text = manifest(
        r#"{"commands":[
  {"id":"a","title":"A","command":"make","in":"background","confirm":"Sure?","runOnSave":true},
  {"id":"b","title":"B","command":"make","in":"background","confirm":"Sure?","runOnSave":true}
]}"#,
    );
    let column = text.lines().nth(2).unwrap().find("\"runOnSave\"").unwrap() + 1;
    assert_eq!(located(&text), [(3, column, false), (4, column, false)]);
}

#[test]
fn repeated_keys_are_reported_where_they_are_ignored() {
    let text = manifest(
        r#"{
  "commands": [{"id":"a","title":"A","command":"make","in":"terminal"}],
  "commands": []
}"#,
    );
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert!(plugin.commands.is_empty());
    assert_eq!(plugin.problems.len(), 1);
    assert_eq!(located(&text), [(3, 3, false)]);
}

#[test]
fn run_on_save_false_and_default_terminal_options_are_accepted() {
    let plugin = parse(
        r#"{"commands":[
            {"id":"a","title":"A","command":"make","in":"background","runOnSave":false},
            {"id":"b","title":"B","command":"make","in":"terminal","stdin":"none","output":"notify"},
            {"id":"c","title":"C","command":"make","in":"background","runOnSave":false,"confirm":"Sure?"}
        ]}"#,
    );
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    assert_eq!(plugin.commands.len(), 3);
    assert!(
        plugin
            .commands
            .iter()
            .all(|command| command.run_on_save.is_none())
    );
}

#[test]
fn extensions_and_ids_named_like_windows_devices_are_valid() {
    let plugin = parse(
        r#"{
            "languages":[{"language":"latex","extensions":["aux","nul"]}],
            "inputs":[{"key":"log","title":"Log","type":"file","extensions":["aux"]}],
            "commands":[{"id":"con","title":"C","command":"make","in":"terminal",
                "when":{"extensions":["aux"]}}]
        }"#,
    );
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    assert_eq!(plugin.languages[0].extensions, ["aux", "nul"]);
    assert_eq!(plugin.commands[0].id, "con");
}

#[test]
fn a_pattern_cannot_escape_the_whole_text_match() {
    let setting = |pattern: &str, default: &str| {
        let text = format!(
            r#"{{"settings":[{{"key":"p","title":"P","type":"string","pattern":{},"default":{}}}]}}"#,
            Json::String(pattern.to_owned()).compact(),
            Json::String(default.to_owned()).compact()
        );
        parse(&text).settings.len()
    };
    assert_eq!(setting("a|b", "a"), 1);
    assert_eq!(setting("a)|(b", "axyz"), 0);
    assert_eq!(setting("a)|(b", "a"), 0);
}

#[test]
fn condition_values_must_be_possible_values_of_the_setting() {
    let plugin = parse(
        r#"{
            "settings":[
                {"key":"cc","title":"C","type":"choice","options":["gcc","clang"],"default":"gcc"},
                {"key":"jobs","title":"J","type":"number","min":1,"max":8,"default":2}
            ],
            "menus":[
                {"command":"copy","where":["editor"],"when":{"settings":{"cc":"clang","jobs":8}}},
                {"command":"copy","where":["editor"],"when":{"settings":{"cc":"GCC"}}},
                {"command":"copy","where":["editor"],"when":{"settings":{"jobs":9}}}
            ]
        }"#,
    );
    assert_eq!(plugin.menus.len(), 1);
    assert_eq!(plugin.problems.len(), 2);
}

#[test]
fn formatter_commands_accept_the_command_file_variable() {
    let plugin = parse(
        r#"{"formatters":[{"language":"lua","command":"stylua --stdin-filepath ${file:path} -"}]}"#,
    );
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    assert_eq!(
        plugin.formatters[0].command,
        "stylua --stdin-filepath {file} -"
    );
}

#[test]
fn targets_must_name_existing_commands_and_dialogs() {
    let text = manifest(
        r#"{
  "commands": [{"id":"build","title":"B","command":"make","in":"terminal"}],
  "buttons": [
    {"command":"acme.lua.build","where":"toolbar","title":"Build"},
    {"command":"acme.lua.biuld","where":"toolbar","title":"Build"},
    {"command":"other.plugin.run","where":"toolbar","title":"Run"},
    {"command":"copyy","where":"toolbar","title":"Copy"}
  ],
  "menus": [{"command":"dialog:acme.lua.missing","where":["editor"]}]
}"#,
    );
    let builtin = |id: &str| id == "copy";
    let problems: Vec<_> = check_with(&text, "0.2.500", &builtin)
        .iter()
        .map(|problem| (problem.start.line + 1, problem.error))
        .collect();
    assert_eq!(problems, [(6, true), (8, true), (10, true)]);
    // 不知道内置命令时不报告不带点号的名称。
    assert_eq!(located(&text).len(), 2);
}

#[test]
fn bare_targets_name_commands_of_the_same_plugin() {
    let text = manifest(
        r#"{
  "commands": [
    {"id":"build","title":"B","command":"make","in":"terminal"},
    {"id":"copy","title":"C","command":"make","in":"terminal"}
  ],
  "keybindings": [{"key":"ctrl+alt+b","command":"build"}],
  "menus": [{"command":"copy","where":["editor"]}],
  "buttons": [{"command":"paste","where":"toolbar","title":"Paste"}],
  "dialogs": [{"id":"setup","title":"Setup","footer":{
    "left":{"title":"Copy","command":"copy"},"right":[{"title":"Build","command":"build"}]
  }}]
}"#,
    );
    let builtin = |id: &str| ["copy", "paste"].contains(&id);
    // 与内置命令同名的本插件命令遮住内置命令，不带点号的这类目标报告为警告。
    let problems: Vec<_> = check_with(&text, "0.2.500", &builtin)
        .iter()
        .map(|problem| (problem.start.line + 1, problem.error))
        .collect();
    assert_eq!(problems, [(8, false), (11, false)]);
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert_eq!(plugin.keybindings[0].target.id(), "acme.lua.build");
    assert_eq!(plugin.menus[0].target.id(), "acme.lua.copy");
    assert_eq!(plugin.buttons[0].target.id(), "paste");
    let footer = &plugin.dialogs[0].footer;
    let command = |button: &DialogFooterButton| match button {
        DialogFooterButton::Command { command, .. } => command.clone(),
        DialogFooterButton::Apply { .. } => String::new(),
    };
    assert_eq!(command(footer.left.as_ref().unwrap()), "acme.lua.copy");
    assert_eq!(command(&footer.right[0]), "acme.lua.build");
}

#[test]
fn translations_keep_the_reference_when_blank_and_prefer_the_same_script() {
    let mut plugin =
        parse(r#"{"commands":[{"id":"a","title":"%t%","command":"make","in":"terminal"}]}"#);
    let mut tables = LocaleTables::default();
    assert!(tables.insert("en-US", parse_locale_table(r#"{"t":"  "}"#).unwrap()));
    plugin.apply_locales(&tables, winc_i18n::Locale::EnUs);
    assert_eq!(plugin.commands[0].run.name, "%t%");
    assert_eq!(plugin.problems.len(), 1);

    let mut tables = LocaleTables::default();
    assert!(tables.insert("zh-HK", parse_locale_table(r#"{"t":"繁體"}"#).unwrap()));
    assert!(tables.insert("zh-Hans", parse_locale_table(r#"{"t":"简体"}"#).unwrap()));
    assert_eq!(tables.lookup(winc_i18n::Locale::ZhCn, "t"), Some("简体"));
}
