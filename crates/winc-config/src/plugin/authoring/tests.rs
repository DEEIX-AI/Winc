use super::*;

mod sync;

/// 返回问题的起始行列与是否为错误，行列从 1 开始，便于对照文字。
fn located(text: &str) -> Vec<(usize, usize, bool)> {
    check(text, "0.2.441")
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
fn manifest_problems_point_at_the_offending_key_or_value() {
    let valid = r#"{
  "id": "acme.tools", "name": "Acme", "version": "1.0.0", "winc": ">=0.2.0",
  "permissions": ["process"],
  "contributes": {
    "settings": [{"key": "level", "title": "Level", "type": "number", "default": 1}],
    "languageServers": [{"language": "acme", "command": "acme-ls ${setting:level}"}],
    "commands": [{
      "id": "build", "title": "Build", "command": "make",
      "in": "terminal"
    }]
  }
}"#;
    assert_eq!(located(valid), []);
    for (from, to, expected) in [
        // 枚举之外的取值：命令无效，位置在该值上。
        (
            "\"in\": \"terminal\"",
            "\"in\": \"elsewhere\"",
            vec![(9, 13, true)],
        ),
        // 拼错的键被忽略并给出警告，缺少的 `title` 使设置无效，位置在条目开头。设置无效后，
        // 引用它的语言服务器也无效。
        (
            "\"title\": \"Level\"",
            "\"titel\": \"Level\"",
            vec![(5, 18, true), (5, 35, false), (6, 66, true)],
        ),
        // 设置之外的引用：位置在 `${` 上。
        ("${setting:level}", "${setting:lvl}", vec![(6, 66, true)]),
        // `contributes` 中未知的键被忽略。
        (
            "\"settings\"",
            "\"colors\": [], \"settings\"",
            vec![(5, 5, false)],
        ),
        // 公共字段无效时整份清单无效，位置在该值上。
        ("\"1.0.0\"", "\"1.02.0\"", vec![(2, 50, true)]),
        // 文字无法解析时报告解析停下的位置。
        ("\"make\",", "\"make\"", vec![(9, 7, true)]),
    ] {
        let text = valid.replacen(from, to, 1);
        assert_eq!(located(&text), expected, "{to}");
    }
}

/// 在 `|` 处补全，返回候选项的显示文字。
fn labels(text: &str) -> Vec<String> {
    let offset = text.find('|').expect("文字中有光标");
    let text = text.replacen('|', "", 1);
    complete(&text, offset).map_or_else(Vec::new, |completion| {
        completion
            .items
            .into_iter()
            .map(|item| item.label)
            .collect()
    })
}

#[test]
fn completion_offers_only_what_is_valid_at_the_caret() {
    let manifest = |command: &str, setting: &str, input: &str| {
        format!(
            r#"{{"id": "a.b", "contributes": {{
  "commands": [{{"id": "x", "title": "X", {command}}}],
  "settings": [{{"key": "k", "type": "number", {setting}}}],
  "inputs": [{{"type": "boolean", {input}}}]
}}}}"#
        )
    };
    let command = labels(&manifest("|", "", ""));
    for key in [
        "command",
        "in",
        "output",
        "problemPattern",
        "runOnSave",
        "when",
    ] {
        assert!(command.contains(&key.to_owned()), "{key}: {command:?}");
    }
    let foreign = ["id", "title", "key", "tabWidth"];
    assert!(!command.iter().any(|key| foreign.contains(&key.as_str())));
    let setting = labels(&manifest("", "|", ""));
    assert_eq!(
        setting,
        ["default", "description", "integer", "max", "min", "title"]
    );
    let input = labels(&manifest("", "", "|"));
    assert_eq!(
        input,
        [
            "default",
            "description",
            "flag",
            "key",
            "offFlag",
            "remember",
            "required",
            "title"
        ]
    );
    let location = labels(&manifest(r#""in": "t|""#, "", ""));
    assert_eq!(location, ["terminal", "background"]);
    assert_eq!(
        labels(r#"{"contributes": {"menus": [{"where": ["|"]}]}}"#),
        ["file", "folder", "tab", "editor", "selection", "project"]
    );
    let when = labels(r#"{"contributes": {"buttons": [{"when": {|}}]}}"#);
    assert!(when.contains(&"platforms".to_owned()), "{when:?}");
    assert_eq!(
        labels(r#"{"contributes": {"menus": [{"when": {"platforms": ["|"]}}]}}"#),
        ["macos", "linux", "windows"]
    );
    let root = complete(r#"{"id": "a", }"#, 11).expect("顶层有可补全的键");
    let schema = root
        .items
        .iter()
        .find(|item| item.label == "$schema")
        .unwrap();
    assert_eq!(schema.insert, "\"\\$schema\": $0");
    assert!(!root.items.iter().any(|item| item.label == "id"));
    let renamed = complete(r#"{"nam": 1}"#, 3).expect("键上可以补全");
    assert_eq!(renamed.range, 1..6);
    let name = renamed
        .items
        .iter()
        .find(|item| item.label == "name")
        .unwrap();
    assert_eq!(name.insert, "\"name\"");
    let open = complete("{\"id\": \"a\", \"na }\n", 15).expect("未闭合的键上可以补全");
    assert_eq!(open.range, 12..15);
}

#[test]
fn references_to_an_invalid_entry_point_at_that_entry() {
    let text = r#"{
  "id": "acme.tools", "name": "Acme", "version": "1.0.0", "winc": ">=0.2.0",
  "permissions": ["process"],
  "requires": [{"program": "${setting:tool}", "fallback": "tool"}],
  "contributes": {
    "settings": [{"key": "tool", "title": "Tool", "type": "choise", "options": ["a"]}],
    "commands": [{"id": "run", "title": "Run", "command": "${setting:tool}", "in": "terminal"}],
    "menus": [{"command": "run", "where": ["editor"]}],
    "buttons": [{"command": "run", "where": "toolbar", "title": "Run"}],
    "keybindings": [{"key": "ctrl+alt+r", "command": "run"}],
    "dialogs": [{"id": "pick", "title": "Pick", "fields": [{"key": "tool"}]}]
  }
}"#;
    let problems = check_with(text, "0.2.441", &|_| false);
    let messages: Vec<&str> = problems.iter().map(|p| p.message.as_str()).collect();
    // 每个引用只报告一次，并指向无效的条目，而不是说没有声明。
    for (entry, target) in [
        ("requires[1]", "settings[1]"),
        ("commands[1]", "settings[1]"),
        ("menus[1]", "commands[1]"),
        ("buttons[1]", "commands[1]"),
        ("keybindings[1]", "commands[1]"),
        ("dialogs[1]", "settings[1]"),
    ] {
        let found: Vec<&&str> = messages.iter().filter(|m| m.starts_with(entry)).collect();
        assert_eq!(found.len(), 1, "{entry}: {messages:?}");
        assert!(found[0].contains(target), "{entry}: {found:?}");
    }
    assert_eq!(problems.len(), 7, "{messages:?}");
}

#[test]
fn missing_files_are_reported_at_the_field_that_names_them() {
    let text = r#"{
  "contributes": {
    "languages": [{"id": "brew", "extensions": ["brew"], "grammar": "syntax/brew.syntax"}],
    "buttons": [{"command": "x", "where": "toolbar", "title": "X", "icon": "winc:run"}],
    "themes": ["themes/night.json"]
  }
}"#;
    let found = missing_files(text, &|path| path != "themes/night.json");
    let found: Vec<_> = (found.iter())
        .map(|(path, problem)| {
            let at = (problem.start.line + 1, problem.start.column + 1);
            (path.as_str(), at, problem.error)
        })
        .collect();
    assert_eq!(found, [("syntax/brew.syntax", (3, 69), true)]);
}
