use super::*;

#[test]
fn manifest_validation() {
    let valid = r#"{
        // 声明式插件
        "id":"acme.zig","name":"Zig tools","version":"1.2.0","winc":">=0.2.400,<0.3.0",
        "permissions":["process"], "contributes":{
            "themes":["themes/night.json"],
            "languages":[{"language":"zig","extensions":["zon"],"fileNames":["build.zig.zon"]}],
            "settings":[{"key":"zigPath","title":"Zig path","type":"string","default":"zig"}],
            "languageServers":[{"language":"zig","command":"zls --zig ${setting:zigPath}"}],
            "commands":[{
                "id":"test","title":"Run tests","command":"zig build test","cwd":null,
                "in":"terminal"
            }],
        },
    }"#;
    for (from, to, compatible, errors, commands) in [
        ("", "", true, 0, 1),
        ("<0.3.0", "<0.2.400", false, 0, 1),
        ("themes/night.json", "../night.json", true, 1, 1),
        (
            "\"zig\",\"extensions",
            "\"INVALID\",\"extensions",
            true,
            1,
            1,
        ),
        ("\"process\"", "", true, 2, 0),
        ("\"cwd\":null", "\"cwd\":\"../work\"", true, 1, 0),
    ] {
        let plugin = Plugin::parse(&valid.replacen(from, to, 1), "0.2.441").unwrap();
        assert_eq!(plugin.settings[0].key, "zigPath");
        assert_eq!(
            (
                plugin.compatible,
                plugin.problems.len(),
                plugin.commands.len()
            ),
            (compatible, errors, commands)
        );
    }
    for (from, to) in [
        ("acme.zig", "ACME.zig"),
        ("acme.zig", ".."),
        ("1.2.0", "1.02.0"),
        ("<0.3.0", "<0.3"),
        ("process", "network"),
    ] {
        assert!(Plugin::parse(&valid.replace(from, to), "0.2.441").is_err());
    }
    for key in [
        "A0.foo-Bar_Baz",
        "",
        "0zigPath",
        ".zigPath",
        "_zigPath",
        "Zig/Path",
        "État",
    ] {
        let plugin = Plugin::parse(&valid.replace("zigPath", key), "0.2.441").unwrap();
        if key == "A0.foo-Bar_Baz" {
            assert_eq!(plugin.settings[0].key, key);
            assert_eq!(plugin.language_servers.len(), 1);
        } else {
            assert!(plugin.settings.is_empty(), "{key}");
            assert!(plugin.language_servers.is_empty(), "{key}");
        }
    }
}

#[test]
fn narrow_process_permissions_follow_the_execution_mode() {
    let grants = [Permission::Program("ruff".to_owned())];
    for (line, windows, shell, tool) in [
        ("ruff format --stdin-filename {file} -", false, false, true),
        ("ruff --range {start-line}:{end-line}", false, false, true),
        ("/opt/bin/ruff 'two words'", false, true, true),
        (r"C:\tools\ruff.EXE check", true, true, true),
        ("ruff.exe check", false, false, false),
        ("ruff check | other", false, false, true),
        ("ruff check > out", false, false, true),
        ("ruff $HOME", false, false, true),
        ("ruff check *.py", false, false, true),
        ("ruff\nother", false, false, true),
        ("ruff check ${setting:config}", false, true, true),
        ("ruff ${file:path}", false, true, true),
        ("${setting:program} check", false, false, false),
    ] {
        assert_eq!(permits(&grants, line, windows), shell, "{line}");
        assert_eq!(permits_tool(&grants, line, windows), tool, "{line}");
        assert!(permits(&[Permission::Process], line, windows));
    }
}

#[test]
fn snippet_file_and_manifest_parsing() {
    let file = r#"{
        // 行注释与末尾逗号
        "Single": {
            "prefix": "fnx",
            "body": "fn ${1:name}() {}",
            "description": "Single line",
            "isFileTemplate": true,
            "extra": 123,
        },
        /* 块注释与数组写法 */
        "Multi": {
            "prefix": ["log", "pr"],
            "body": ["line1($1)", "line2($0)"],
            "description": ["First", "Second"],
            "scope": "rust, markdown , ",
        },
        "MissingPrefix": { "body": "x" },
        "EmptyPrefix": { "prefix": ["  "], "body": "x" },
        "MissingBody": { "prefix": "mb" },
        "EmptyBody": { "prefix": "eb", "body": [] },
        "NotObject": 42,
    }"#;
    let parsed = parse_snippets(file).unwrap();
    let ok: Vec<_> = parsed
        .iter()
        .filter_map(|item| item.as_ref().ok())
        .collect();
    let bad: Vec<_> = parsed
        .iter()
        .filter_map(|item| item.as_ref().err().map(String::as_str))
        .collect();
    assert_eq!(ok.len(), 2);
    assert_eq!(ok[0].name, "Multi");
    assert_eq!(ok[0].prefixes, ["log", "pr"]);
    assert_eq!(ok[0].body, "line1($1)\nline2($0)");
    assert_eq!(ok[0].description, "First\nSecond");
    assert_eq!(ok[0].scope, ["rust", "markdown"]);
    assert_eq!(ok[1].name, "Single");
    assert_eq!(ok[1].prefixes, ["fnx"]);
    assert_eq!(ok[1].body, "fn ${1:name}() {}");
    assert_eq!(ok[1].description, "Single line");
    assert!(ok[1].scope.is_empty());
    assert_eq!(
        bad,
        [
            "EmptyBody",
            "EmptyPrefix",
            "MissingBody",
            "MissingPrefix",
            "NotObject"
        ]
    );

    assert_eq!(
        parse_snippets("{\n  \"a\": {\n    \"prefix\": \"x\"\n    \"body\": \"y\"\n  }\n}"),
        Err(4)
    );
    assert_eq!(parse_snippets("[]"), Err(1));

    let manifest = r#"{
        "id": "acme.md",
        "name": "Markdown",
        "version": "1.0.0",
        "winc": ">=0.2.0",
        "contributes": {
            "snippets": [
                {"language": "markdown", "path": "snippets/md.json"},
                {"language": "*", "path": "snippets/all.json"},
                {"language": "markdown", "path": "../escape.json"},
                {"language": "markdown", "path": "/etc/passwd"}
            ],
            "keybindings": [
                {"key": "cmd+alt+k", "language": "markdown", "snippet": "[${1:text}](${2:link})$0"},
                {"key": "cmd+alt+j", "language": ["markdown", "rust"], "command": "snippet:acme.md.link"},
                {"key": "cmd+alt+b", "command": "snippet:bad"},
                {"key": "cmd+alt+e", "command": "snippet:acme."},
                {"key": "cmd+alt+x", "language": [], "snippet": "x"},
                {"key": "cmd+alt+y", "language": "INVALID", "snippet": "x"}
            ]
        }
    }"#;
    let plugin = Plugin::parse(manifest, "0.2.441").unwrap();
    assert_eq!(plugin.snippets.len(), 2);
    assert_eq!(plugin.snippets[0].language, "markdown");
    assert_eq!(plugin.snippets[1].language, "*");
    assert_eq!(plugin.keybindings.len(), 2);
    assert_eq!(
        plugin.keybindings[0].languages.as_deref(),
        Some(&["markdown".to_owned()][..])
    );
    assert!(matches!(
        plugin.keybindings[0].target,
        KeybindingTarget::InlineSnippet(_)
    ));
    assert_eq!(
        plugin.keybindings[1].languages.as_deref(),
        Some(&["markdown".to_owned(), "rust".to_owned()][..])
    );
    assert!(matches!(
        plugin.keybindings[1].target,
        KeybindingTarget::NamedSnippet(ref id) if id == "snippet:acme.md.link"
    ));
    assert_eq!(plugin.problems.len(), 6);
}

#[test]
fn git_url_validation_accepts_https_with_host_and_rejects_other_forms() {
    for url in [
        "https://example.com/plugin.git",
        "https://github.com/org/plugin",
        "https://git.internal:8443/org/plugin.git",
        "https://127.0.0.1:8080/plugin.git",
        "https://[::1]:8443/plugin.git",
        "https://example.com",
    ] {
        assert_eq!(validate_git_url(url), Ok(()), "{url}");
        assert!(valid_git_url(url), "{url}");
    }

    for url in [
        "",
        "http://example.com/plugin.git",
        "ssh://git@example.com/plugin.git",
        "git@example.com:org/plugin.git",
        "file:///tmp/plugin",
        "ext::sh -c touch% /tmp/x",
        "/tmp/plugin",
        "./plugin",
        r"C:\plugin",
        "https://",
        "https:///plugin.git",
        "https://:443/plugin.git",
        "https://-bad/plugin.git",
        "https://../plugin.git",
        "https://example.com/a b",
    ] {
        assert_eq!(
            validate_git_url(url),
            Err(PluginGitUrlError::HttpsRequired),
            "{url}"
        );
    }

    for url in [
        "https://user:token@example.com/plugin.git",
        "https://token@example.com/plugin.git",
        "https://@example.com/plugin.git",
    ] {
        assert_eq!(
            validate_git_url(url),
            Err(PluginGitUrlError::UserInfoForbidden),
            "{url}"
        );
    }
}
