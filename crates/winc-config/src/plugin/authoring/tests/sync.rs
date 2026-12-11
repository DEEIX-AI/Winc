//! 结构说明与清单解析的一致性。

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::Json;
use crate::json::reads;
use crate::plugin::Plugin;
use crate::plugin::issue::Report;
use crate::plugin::keys::*;

use super::super::schema::{self, all_alts, alt_allows};
use super::super::tree::Kind;

/// 覆盖每种对象、每种设置与输入类型和每种命令输出写法的清单，解析时不产生问题。
const SAMPLE: &str = r##"{
  "$schema": "https://niox1337.github.io/winc-plugin-docs/schema/plugin.schema.json",
  "id": "acme.tools", "name": "%name%", "version": "1.0.0", "winc": ">=0.2.0",
  "description": "%description%", "platforms": ["macos", "linux", "windows"],
  "requires": [{"program": "cargo", "message": "%requires.cargo%", "url": "https://rustup.rs/"},
    {"program": "${setting:config}", "fallback": "acme"},
    {"program": "${setting:python}", "fallback": {"windows": "py", "default": "python3"}}],
  "permissions": ["process", {"kind": "process", "command": "cargo"},
    {"kind": "process", "command": "sh", "args": ["${plugin:dir}/run.sh"]}],
  "problemPatterns": {"short": {"regexp": "^(.+):(\\d+): (.+)$", "file": 1, "line": 2,
    "message": 3}},
  "contributes": {
    "themes": ["themes/night.json"],
    "grammarFragments": ["grammars/common.json"],
    "languages": [
      {"language": "rust", "extensions": ["rsx"], "fileNames": ["Rustfile"], "editor": {
        "tabWidth": 4, "insertSpaces": true, "wordWrap": false, "rulers": [80, 100],
        "formatOnSave": true}},
      {"id": "acmelang", "name": "Acme", "extensions": ["acme"], "fileNames": ["Acmefile"],
        "editor": {"tabWidth": 2}, "lineComments": ["#"], "blockComments": [["/*", "*/"]],
        "nestedComments": true, "indentUnit": "  ", "indentAfter": ["{"],
        "singleQuotes": true, "backticks": false, "tripleQuotes": false, "surround": ["("],
        "nameChars": ["-"]},
      {"id": "acmegrammar", "grammar": "grammars/acme.json"}
    ],
    "settings": [
      {"key": "mode", "title": "%setting.mode%", "description": "d", "type": "choice",
        "default": "fast", "options": ["fast", "slow"], "optionLabels": ["Fast", "Slow"]},
      {"key": "path", "title": "Path", "type": "string", "default": "zig", "placeholder": "p",
        "multiline": false, "pattern": "^[a-z]+$", "patternMessage": "m"},
      {"key": "check", "title": "Check", "type": "boolean", "default": true, "flag": "--check",
        "offFlag": ["--no-check"]},
      {"key": "level", "title": "Level", "type": "number", "default": 2, "min": 1, "max": 5,
        "integer": true},
      {"key": "config", "title": "Config", "type": "file", "default": "", "placeholder": "p",
        "extensions": ["toml"]},
      {"key": "out", "title": "Out", "type": "folder", "default": "", "placeholder": "p"},
      {"key": "warn", "title": "Warn", "type": "flags", "default": ["-Wall"],
        "options": ["-Wall", "-Wextra"], "optionLabels": ["All", "Extra"]},
      {"key": "token", "title": "Token", "type": "secret", "placeholder": "p",
        "pattern": "^.+$", "patternMessage": "m"},
      {"key": "python", "title": "Python", "type": "choice", "discover": {
        "files": [".venv/bin/python"], "path": {"windows": ["python.exe"], "default": ["py*"]},
        "browse": "file", "auto": {"windows": "py", "default": "~/.local/bin/python3"},
        "command": {"command": "pyenv", "args": ["root"], "shell": false,
          "cwd": "${project:root}", "env": {"A": "1"}, "platforms": ["macos", "linux"]}}}
    ],
    "inputs": [
      {"key": "target", "title": "Target", "description": "d", "type": "text", "default": "all",
        "required": true, "remember": true, "placeholder": "p", "pattern": "^\\w+$",
        "patternMessage": "m"},
      {"key": "count", "title": "Count", "type": "number", "default": 1, "min": 0, "max": 9,
        "integer": true},
      {"key": "verbose", "title": "Verbose", "type": "boolean", "default": false,
        "flag": ["-v"]},
      {"key": "flavor", "title": "Flavor", "type": "choice", "default": "a",
        "options": ["a", "b"], "optionLabels": ["A", "B"]},
      {"key": "source", "title": "Source", "type": "file", "extensions": ["rs"],
        "default": ["src/main.rs", "src/bin/*.rs"], "required": false},
      {"key": "dir", "title": "Dir", "type": "folder"},
      {"key": "extra", "title": "Extra", "type": "flags", "default": "${setting:warn}",
        "options": ["-Wall", "-Wextra"], "optionLabels": ["All", "Extra"]},
      {"key": "dest", "title": "Dest", "type": "saveFile", "extensions": ["txt"]},
      {"key": "password", "title": "Password", "type": "secret", "remember": false,
        "placeholder": "p", "pattern": "^.+$", "patternMessage": "m"},
      {"key": "node", "title": "Node", "type": "choice", "options": ["node"], "required": true,
        "discover": {"path": ["node*"], "browse": "folder", "auto": "node"}}
    ],
    "languageServers": [
      {"language": "acmelang", "command": "acme-ls --level ${setting:level}",
        "platforms": ["linux"]}
    ],
    "formatters": [
      {"language": "acmelang", "command": "acmefmt", "localBin": ["node_modules/.bin"]}
    ],
    "fixers": [{"language": "acmelang", "command": "acmefix"}],
    "snippets": [
      {"language": "*", "path": "snippets/all.json"},
      {"language": "rust", "path": "snippets/rust.json"}
    ],
    "keybindings": [
      {"command": "build", "key": "cmd+shift+b", "language": ["rust"], "platforms": ["macos"]},
      {"snippet": ["fn $1()"], "key": "ctrl+alt+f", "language": "rust"}
    ],
    "commands": [
      {"id": "build", "title": "%command.build%", "command": "cargo build",
        "args": ["--release"], "cwd": "${project:root}", "env": {"RUST_LOG": "info"},
        "in": "terminal", "save": "all", "platforms": ["macos", "linux", "windows"],
        "confirm": "%command.confirm%",
        "when": {"languages": ["rust"], "extensions": ["rs"], "fileNames": ["Cargo.toml"],
          "projectFiles": ["Cargo.toml"], "settings": {"mode": ["fast", "slow"]},
          "remote": false}},
      {"id": "render", "title": "Render", "command": "render ${file:path}", "cwd": null,
        "in": "background", "stdin": "selection",
        "output": {"to": "open", "path": "out/result.html"}},
      {"id": "draft", "title": "Draft", "command": "draft", "in": "background",
        "output": {"to": "newDocument", "language": "markdown"}},
      {"id": "reveal", "title": "Reveal", "shell": false, "in": "background",
        "command": {"macos": "open", "windows": "explorer.exe", "default": "xdg-open"},
        "args": {"default": ["${file:dir}"]}, "cwd": {"default": null},
        "env": {"windows": {"A": "1"}, "default": {"A": "2"}},
        "problemPattern": ["short", "winc:gcc"]},
      {"id": "lint", "title": "Lint", "command": "lint", "in": "background",
        "stdin": "document", "output": "notify", "runOnSave": {"languages": ["rust"]},
        "requires": [{"program": "cargo", "message": "m"}, {"program": "clippy-driver"}],
        "problemPattern": [{"regexp": "^(.+):(\\d+):(\\d+):(\\d+):(\\d+): (\\w+): (.+) \\[(\\w+)\\]$",
          "file": 1, "line": 2, "column": 3, "endLine": 4, "endColumn": 5, "severity": 6,
          "message": 7, "code": 8}]}
    ],
    "menus": [
      {"command": "build", "where": ["editor", "selection"], "title": "%menu.build%",
        "icon": "winc:build", "when": {"settings": {"mode": "fast"}}}
    ],
    "buttons": [
      {"command": "build", "where": "statusBar", "title": "Build", "icon": "icons/build.svg",
        "when": {"remote": false}},
      {"command": "render", "where": "toolbar", "title": "Render", "icon": "winc:preview"}
    ],
    "dialogs": [
      {"id": "setup", "title": "Setup", "description": "d",
        "platforms": ["macos", "linux", "windows"],
        "fields": ["mode", {"key": "target", "when": {"values": {"mode": "fast"}}},
          {"title": "Run", "description": "x", "label": "Go", "command": "build",
            "when": {"settings": {"mode": "fast"}}}],
        "footer": {"left": {"action": "apply", "title": "Save"},
          "right": [{"title": "Build", "command": "build"}]}}
    ]
  }
}"##;

fn sorted(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

fn defs() -> &'static BTreeMap<String, Json> {
    schema::root()
        .get("$defs")
        .and_then(Json::as_object)
        .expect("结构说明有 $defs")
}

/// 定义本身及其直接写出的 `anyOf`、`oneOf` 分支，不沿 `$ref` 展开。
fn parts(def: &Json) -> Vec<&Json> {
    let branches = ["anyOf", "oneOf"]
        .iter()
        .filter_map(|key| def.get(key)?.as_array())
        .flatten();
    std::iter::once(def).chain(branches).collect()
}

fn property_names(def: &Json) -> BTreeSet<String> {
    parts(def)
        .iter()
        .filter_map(|part| part.get("properties")?.as_object())
        .flatten()
        .filter(|(_, schema)| **schema != Json::Bool(false))
        .map(|(name, _)| name.clone())
        .collect()
}

fn is_closed(def: &Json) -> bool {
    let objects: Vec<&Json> = if def.get("properties").is_some() {
        vec![def]
    } else {
        parts(def)
            .into_iter()
            .filter(|part| part.get("properties").is_some())
            .collect()
    };
    objects
        .iter()
        .all(|part| part.get("additionalProperties") == Some(&Json::Bool(false)))
}

fn input_fields() -> BTreeSet<String> {
    let mut fields = sorted(INPUT_COMMON_FIELDS);
    for (_, more) in INPUT_TYPE_FIELDS {
        fields.extend(sorted(more));
    }
    fields
}

#[test]
fn schema_objects_list_exactly_the_keys_the_parser_accepts() {
    let objects: Vec<(&str, BTreeSet<String>, bool)> = vec![
        ("permission", sorted(PERMISSION_FIELDS), true),
        ("contributes", sorted(CONTRIBUTION_FIELDS), true),
        ("languageFiles", sorted(LANGUAGE_FILE_FIELDS), false),
        (
            "languageDefinition",
            sorted(LANGUAGE_DEFINITION_FIELDS),
            false,
        ),
        ("editor", sorted(EDITOR_FIELDS), true),
        ("tool", sorted(TOOL_FIELDS), false),
        ("formatter", sorted(FORMATTER_FIELDS), false),
        ("snippetFile", sorted(SNIPPET_FILE_FIELDS), false),
        ("keybinding", sorted(KEYBINDING_FIELDS), false),
        ("command", sorted(COMMAND_FIELDS), false),
        ("requirement", sorted(REQUIREMENT_FIELDS), true),
        ("platformProgram", sorted(PLATFORM_VALUE_KEYS), true),
        ("platformAuto", sorted(PLATFORM_VALUE_KEYS), true),
        ("platformCommand", sorted(PLATFORM_VALUE_KEYS), true),
        ("platformArgs", sorted(PLATFORM_VALUE_KEYS), true),
        ("platformCwd", sorted(PLATFORM_VALUE_KEYS), true),
        ("platformEnv", sorted(PLATFORM_VALUE_KEYS), true),
        ("platformPatterns", sorted(PLATFORM_VALUE_KEYS), true),
        ("discover", sorted(DISCOVER_FIELDS), true),
        ("discoverCommand", sorted(DISCOVER_COMMAND_FIELDS), true),
        ("commandOutput", sorted(OUTPUT_FIELDS), true),
        ("problemPattern", sorted(PROBLEM_PATTERN_FIELDS), true),
        ("when", sorted(WHEN_FIELDS), true),
        ("rowWhen", sorted(ROW_WHEN_FIELDS), true),
        ("menu", sorted(MENU_FIELDS), false),
        ("button", sorted(BUTTON_FIELDS), false),
        ("setting", sorted(SETTING_FIELDS), false),
        ("input", input_fields(), true),
        ("dialog", sorted(DIALOG_FIELDS), true),
        ("dialogKeyRow", sorted(DIALOG_KEY_ROW_FIELDS), true),
        ("dialogButtonRow", sorted(DIALOG_BUTTON_ROW_FIELDS), true),
        ("dialogFooter", sorted(DIALOG_FOOTER_FIELDS), true),
        (
            "dialogFooterButton",
            sorted(DIALOG_FOOTER_BUTTON_FIELDS),
            true,
        ),
    ];
    let root = schema::root();
    assert_eq!(property_names(root), sorted(ROOT_FIELDS), "顶层");
    assert!(!is_closed(root), "顶层忽略未知键");
    let mapped: BTreeSet<&str> = objects.iter().map(|(name, ..)| *name).collect();
    for (name, def) in defs() {
        assert!(
            property_names(def).is_empty() || mapped.contains(name.as_str()),
            "定义 {name} 列出了键，但没有对应的解析键表"
        );
    }
    for (name, keys, closed) in objects {
        let def = &defs()[name];
        assert_eq!(property_names(def), keys, "定义 {name} 的键");
        assert_eq!(is_closed(def), closed, "定义 {name} 是否拒绝未知键");
    }
}

/// 在定义的各部分及其属性中收集字符串 `enum` 与 `const`，按（定义，属性）分组。
fn enums() -> BTreeMap<(String, Option<String>), BTreeSet<String>> {
    fn strings(schema: &Json, out: &mut BTreeSet<String>) {
        let listed = schema
            .get("enum")
            .and_then(Json::as_array)
            .into_iter()
            .flatten();
        out.extend(
            listed
                .chain(schema.get("const"))
                .filter_map(Json::as_str)
                .map(str::to_owned),
        );
        let nested = ["anyOf", "oneOf"]
            .iter()
            .filter_map(|key| schema.get(key)?.as_array())
            .flatten()
            .chain(schema.get("items"));
        for schema in nested {
            strings(schema, out);
        }
    }
    let mut out: BTreeMap<_, BTreeSet<String>> = BTreeMap::new();
    let all = std::iter::once(("#", schema::root()))
        .chain(defs().iter().map(|(name, def)| (name.as_str(), def)));
    for (name, def) in all {
        let mut own = BTreeSet::new();
        strings(def, &mut own);
        for part in parts(def) {
            let properties = part.get("properties").and_then(Json::as_object);
            for (key, schema) in properties.into_iter().flatten() {
                let mut found = BTreeSet::new();
                strings(schema, &mut found);
                if !found.is_empty() {
                    let entry = out.entry((name.to_owned(), Some(key.clone())));
                    entry.or_default().extend(found);
                }
            }
        }
        if !own.is_empty() {
            out.insert((name.to_owned(), None), own);
        }
    }
    out
}

#[test]
fn schema_enums_list_exactly_the_values_the_parser_accepts() {
    let input_types: Vec<&str> = INPUT_TYPE_FIELDS.iter().map(|(name, _)| *name).collect();
    let icons: Vec<String> = (crate::plugin::BUILTIN_ICONS.iter())
        .map(|name| format!("winc:{name}"))
        .collect();
    let icons: Vec<&str> = icons.iter().map(String::as_str).collect();
    let expected: Vec<(&str, Option<&str>, &[&str])> = vec![
        ("platforms", None, PLATFORM_NAMES),
        ("permission", None, PERMISSION_KINDS),
        ("permission", Some("kind"), PERMISSION_KINDS),
        ("snippetFile", Some("language"), SNIPPET_ANY_LANGUAGE),
        ("command", Some("in"), COMMAND_LOCATIONS),
        ("command", Some("stdin"), COMMAND_STDIN),
        ("command", Some("save"), COMMAND_SAVE),
        ("commandOutput", None, OUTPUT_TARGETS),
        ("commandOutput", Some("to"), OUTPUT_TARGETS),
        ("menu", Some("where"), MENU_LOCATIONS),
        ("button", Some("where"), BUTTON_LOCATIONS),
        ("setting", Some("type"), SETTING_TYPES),
        ("discover", Some("browse"), DISCOVER_BROWSE),
        ("input", Some("type"), &input_types),
        ("dialogFooterButton", Some("action"), DIALOG_FOOTER_ACTIONS),
        ("builtinIcon", None, &icons),
    ];
    let expected: BTreeMap<(String, Option<String>), BTreeSet<String>> = expected
        .into_iter()
        .map(|(def, key, values)| ((def.to_owned(), key.map(str::to_owned)), sorted(values)))
        .collect();
    assert_eq!(enums(), expected);
}

#[test]
fn schema_input_branches_follow_the_parser_type_table() {
    let def = &defs()["input"];
    let all = property_names(def);
    let branches = def
        .get("oneOf")
        .and_then(Json::as_array)
        .expect("输入按类型分支");
    let mut seen = BTreeSet::new();
    for branch in branches {
        let properties = branch.get("properties").and_then(Json::as_object).unwrap();
        let kind = properties["type"]
            .get("const")
            .and_then(Json::as_str)
            .unwrap();
        let forbidden: BTreeSet<String> = (properties.iter())
            .filter(|(_, schema)| **schema == Json::Bool(false))
            .map(|(name, _)| name.clone())
            .collect();
        let allowed: BTreeSet<String> = all.difference(&forbidden).cloned().collect();
        let accepted: BTreeSet<String> = all
            .iter()
            .filter(|field| keys_accept(kind, field))
            .cloned()
            .collect();
        // 机密输入的 `default` 由取值规则拒绝，不在键表中排除。
        let by_value: BTreeSet<String> = (kind == "secret")
            .then(|| "default".to_owned())
            .into_iter()
            .collect();
        let expected: BTreeSet<String> = accepted.difference(&by_value).cloned().collect();
        assert_eq!(allowed, expected, "输入类型 {kind}");
        seen.insert(kind.to_owned());
    }
    let types: BTreeSet<String> = INPUT_TYPE_FIELDS
        .iter()
        .map(|(name, _)| (*name).to_owned())
        .collect();
    assert_eq!(seen, types);
}

fn keys_accept(kind: &str, field: &str) -> bool {
    crate::plugin::keys::input_accepts(kind, field)
}

fn kind(value: &Json) -> Kind {
    match value {
        Json::Object(_) => Kind::Object,
        Json::Array(_) => Kind::Array,
        Json::String(_) => Kind::String,
        Json::Number(_) => Kind::Number,
        Json::Bool(_) => Kind::Boolean,
        Json::Null => Kind::Null,
    }
}

/// 按结构说明遍历 `value`，记下每个对象在结构说明中出现的全部键名，包括被禁止的键。
fn walk(value: &Json, schemas: &[&'static Json], names: &mut HashMap<usize, BTreeSet<String>>) {
    let alts: Vec<_> = all_alts(schemas)
        .into_iter()
        .filter(|alt| alt_allows(alt, kind(value)))
        .collect();
    match value {
        Json::Object(members) => {
            let entry = names.entry(std::ptr::from_ref(value).addr()).or_default();
            for schema in alts.iter().flatten() {
                let properties = schema.get("properties").and_then(Json::as_object);
                entry.extend(
                    properties
                        .into_iter()
                        .flatten()
                        .map(|(name, _)| name.clone()),
                );
            }
            for (key, child) in members {
                let schemas: Vec<&'static Json> = alts
                    .iter()
                    .flatten()
                    .filter_map(|schema| {
                        let property = schema.get("properties").and_then(|p| p.get(key));
                        property
                            .or_else(|| schema.get("additionalProperties"))
                            .filter(|schema| schema.as_object().is_some())
                    })
                    .collect();
                walk(child, &schemas, names);
            }
        }
        Json::Array(items) => {
            let schemas = schema::items(schemas);
            for item in items {
                walk(item, &schemas, names);
            }
        }
        _ => {}
    }
}

fn objects(value: &Json, out: &mut BTreeSet<usize>) {
    match value {
        Json::Object(members) => {
            out.insert(std::ptr::from_ref(value).addr());
            for child in members.values() {
                objects(child, out);
            }
        }
        Json::Array(items) => {
            for item in items {
                objects(item, out);
            }
        }
        _ => {}
    }
}

#[test]
fn every_key_the_parser_reads_is_in_the_schema() {
    let (root, _) = Json::parse_jsonc(SAMPLE).expect("样例是有效的 JSONC");
    let mut report = Report::default();
    let (plugin, reads) = reads::record(|| Plugin::from_json(&root, "0.2.441", &mut report));
    plugin.expect("样例清单有效");
    let problems: Vec<&str> = report
        .found
        .iter()
        .map(|found| found.message.as_str())
        .collect();
    assert_eq!(problems, Vec::<&str>::new());
    let mut names = HashMap::new();
    walk(&root, &[schema::root()], &mut names);
    let mut all = BTreeSet::new();
    objects(&root, &mut all);
    let mut unknown = BTreeSet::new();
    for (address, key) in reads {
        if !all.contains(&address) {
            continue;
        }
        if !names
            .get(&address)
            .is_some_and(|names| names.contains(&key))
        {
            unknown.insert(key);
        }
    }
    assert_eq!(unknown, BTreeSet::new(), "解析读取了结构说明中没有的键");
}
