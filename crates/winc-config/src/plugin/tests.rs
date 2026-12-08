use super::*;

mod discover;
pub(crate) mod expect;
mod flags;
mod formats;
mod manifest;
mod requires;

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
        ("build test", "build ${host:os} ${host:arch}", true, 0, 1),
        ("build test", "build ${host:cpu}", true, 1, 0),
        ("--zig ${setting:zigPath}", "--zig ${host:os}", true, 1, 1),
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
fn command_options_validate_fields_and_combinations() {
    let manifest = |mode: &str, options: &str| {
        Plugin::parse(
            &format!(
                r#"{{
                    "id":"acme.commands","name":"Commands","version":"1.0.0","winc":">=0.2.0",
                    "permissions":["process"],"contributes":{{
                        "inputs":[{{"key":"text","title":"Text","type":"text"}}],
                        "commands":[{{
                            "id":"run","title":"Run","command":"echo ${{files:paths}}",
                            "in":"{mode}"{options}
                        }}]
                    }}
                }}"#
            ),
            "0.2.500",
        )
        .unwrap()
    };
    let pattern = r#"{"regexp":"^([^:]+):([0-9]+):(.+)$","file":1,"line":2,"message":3}"#;
    let plugin = manifest(
        "background",
        &format!(
            r#", "stdin":"document","output":{{"to":"newDocument","language":"rust"}},
                "save":"all","args":["${{files:names}}"],"problemPattern":[{pattern}]"#
        ),
    );
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    let command = &plugin.commands[0];
    assert_eq!(command.stdin, CommandStdin::Document);
    assert_eq!(
        command.output,
        CommandOutput::NewDocument {
            language: Some("rust".to_owned()),
        }
    );
    assert_eq!(command.save, CommandSave::All);
    assert_eq!(command.run.args, ["${files:names}"]);
    let matched = command.problem_patterns[0]
        .captures("src/lib.rs:2:message")
        .unwrap();
    assert_eq!(
        (matched.file, matched.line, matched.message),
        ("src/lib.rs", 2, "message")
    );

    let plugin = manifest(
        "background",
        r#", "runOnSave":{"languages":["rust"]},"output":"notify","save":"file""#,
    );
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    assert_eq!(
        plugin.commands[0]
            .run_on_save
            .as_ref()
            .unwrap()
            .languages
            .as_deref(),
        Some(&["rust".to_owned()][..])
    );
    let plugin = manifest(
        "background",
        r#", "output":{"to":"open","path":"out/${file:stem}.pdf"}"#,
    );
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    assert_eq!(
        plugin.commands[0].output,
        CommandOutput::Open {
            path: "out/${file:stem}.pdf".to_owned(),
        }
    );
    let plugin = manifest("background", r#", "output":"openFolder""#);
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    assert_eq!(plugin.commands[0].output, CommandOutput::OpenFolder);
    let plugin = manifest(
        "terminal",
        &format!(r#", "problemPattern":{pattern},"save":"file""#),
    );
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    assert_eq!(plugin.commands[0].stdin, CommandStdin::None);
    assert_eq!(plugin.commands[0].output, CommandOutput::Notify);
    assert_eq!(plugin.commands[0].problem_patterns.len(), 1);

    for (mode, options) in [
        ("terminal", r#", "runOnSave":true"#),
        ("background", r#", "stdin":true"#),
        ("background", r#", "save":"allFiles""#),
        ("background", r#", "output":"open""#),
        ("terminal", r#", "output":"openFolder""#),
        (
            "background",
            r#", "output":{"to":"openFolder","path":"out"}"#,
        ),
        (
            "background",
            r#", "output":{"to":"open","path":"../escape"}"#,
        ),
        (
            "background",
            r#", "output":{"to":"open","path":"${files:paths}"}"#,
        ),
        (
            "background",
            r#", "output":{"to":"newDocument","language":"Rust"}"#,
        ),
        (
            "background",
            r#", "output":{"to":"notify","language":"rust"}"#,
        ),
        ("background", r#", "cwd":"${files:paths}""#),
        ("background", r#", "env":{"TARGETS":"${files:names}"}"#),
        ("background", r#", "args":["--files=${files:paths}"]"#),
        (
            "background",
            r#", "runOnSave":true,"output":"replaceDocument""#,
        ),
        (
            "background",
            r#", "runOnSave":true,"args":["${input:text}"]"#,
        ),
        (
            "background",
            r#", "runOnSave":true,"env":{"TEXT":"${selection:text}"}"#,
        ),
        ("background", r#", "runOnSave":true,"stdin":"selection""#),
    ] {
        let plugin = manifest(mode, options);
        assert!(plugin.commands.is_empty(), "{mode} {options}");
        assert_eq!(plugin.problems.len(), 1, "{mode} {options}");
    }

    for invalid in [
        pattern.replace("^([^:]+)", "["),
        pattern.replace("^([^:]+)", &"a".repeat(1024)),
        pattern.replace(r#""file":1"#, r#""file":0"#),
        pattern.replace(r#""line":2"#, r#""line":2.5"#),
        pattern.replace(r#""message":3"#, r#""message":9"#),
        pattern.replace(r#","message":3"#, ""),
        format!("[{pattern},{pattern},{pattern},{pattern},{pattern}]"),
    ] {
        let plugin = manifest("background", &format!(r#", "problemPattern":{invalid}"#));
        assert!(plugin.commands.is_empty(), "{invalid}");
        assert_eq!(plugin.problems.len(), 1, "{invalid}");
    }
}

#[test]
fn command_confirm_is_validated_and_replaces_run_on_save() {
    let manifest = |options: &str| {
        Plugin::parse(
            &format!(
                r#"{{
                    "id":"acme.confirm","name":"Confirm","version":"1.0.0","winc":">=0.2.0",
                    "permissions":["process"],"contributes":{{"commands":[{{
                        "id":"clean","title":"Clean","command":"make","in":"background"{options}
                    }}]}}
                }}"#
            ),
            "0.2.500",
        )
        .unwrap()
    };
    let plugin = manifest(r#", "confirm":"Delete the build folder?""#);
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    let confirm = plugin.commands[0].confirm.as_deref();
    assert_eq!(confirm, Some("Delete the build folder?"));

    // 需要确认的命令保留，`runOnSave` 被忽略并报告。
    let plugin = manifest(r#", "confirm":"%clean.confirm%","runOnSave":true"#);
    assert_eq!(plugin.commands.len(), 1);
    assert_eq!(plugin.commands[0].run_on_save, None);
    let issue = Issue::from(Reason::ConfirmIgnoresSave).at("runOnSave");
    assert_eq!(
        plugin.problems,
        [expect::named("commands", 1, "clean", issue)]
    );

    let longest = "a".repeat(MAX_CONFIRM_CHARS);
    let plugin = manifest(&format!(r#", "confirm":"{longest}""#));
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    for value in [
        "true".to_owned(),
        r#""""#.to_owned(),
        r#""  ""#.to_owned(),
        format!(r#""{longest}a""#),
    ] {
        let plugin = manifest(&format!(r#", "confirm":{value}"#));
        assert!(plugin.commands.is_empty(), "{value}");
        assert_eq!(plugin.problems.len(), 1, "{value}");
    }

    // 翻译后的文字同样受上限约束，超出时保留引用。
    let mut plugin = manifest(r#", "confirm":"%clean.confirm%""#);
    let mut tables = LocaleTables::default();
    let table = format!(r#"{{"clean.confirm":"{longest}a"}}"#);
    assert!(tables.insert("en-US", parse_locale_table(&table).unwrap()));
    plugin.apply_locales(&tables, winc_i18n::Locale::EnUs);
    assert_eq!(
        plugin.commands[0].confirm.as_deref(),
        Some("%clean.confirm%")
    );
    let expected = winc_i18n::t!(
        "config-plugin-locale-too-long",
        key = "clean.confirm",
        limit = MAX_CONFIRM_CHARS
    );
    assert_eq!(plugin.problems, [expected]);
}

#[test]
fn narrow_process_permissions_follow_the_execution_mode() {
    let grants = [Permission::Program("ruff".to_owned())];
    for (line, windows, shell, tool) in [
        ("ruff format --stdin-filename {file} -", false, false, true),
        ("ruff --range {start-line}:{end-line}", false, false, true),
        ("/opt/bin/ruff 'two words'", false, false, false),
        (r"C:\tools\ruff.EXE check", true, false, false),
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

#[test]
fn platforms_are_inherited_and_validated_for_every_entry() {
    let template = r#"{
        "id":"platforms","name":"Test","version":"1.0.0","winc":">=1.0.0",
        "permissions":["process"], TOP
        "contributes":{
            "languageServers":[{"language":"rust","command":"server" ENTRY}],
            "formatters":[{"language":"rust","command":"format" ENTRY}],
            "fixers":[{"language":"rust","command":"fix" ENTRY}],
            "commands":[{"id":"open","title":"Open","in":"background","command":"open" ENTRY}],
            "keybindings":[{"key":"ctrl+alt+j","command":"platforms.open" ENTRY}]
        }
    }"#;
    let parse = |top: &str, entry: &str| {
        Plugin::parse(
            &template.replace("TOP", top).replace("ENTRY", entry),
            "1.0.0",
        )
    };
    let defaults = parse("", "").unwrap();
    assert_eq!(defaults.platforms, Platforms::ALL);
    assert_eq!(defaults.commands[0].platforms, Platforms::ALL);
    let unix = r#""platforms":["linux","macos"],"#;
    let inherited = parse(unix, "").unwrap();
    assert_eq!(inherited.platforms, Platforms::UNIX);
    assert_eq!(inherited.keybindings[0].platforms, Platforms::UNIX);
    let restricted = parse(unix, r#","platforms":["macos"]"#).unwrap();
    for platforms in [
        restricted.language_servers[0].platforms,
        restricted.formatters[0].platforms,
        restricted.fixers[0].platforms,
        restricted.commands[0].platforms,
        restricted.keybindings[0].platforms,
    ] {
        assert_eq!(platforms.iter().collect::<Vec<_>>(), [Platform::Macos]);
    }
    for value in ["[]", "null", "{}", r#"["haiku"]"#, r#"["linux","linux"]"#] {
        let top = format!(r#""platforms":{value},"#);
        assert!(parse(&top, "").is_err(), "{value}");
    }
    for value in [
        "[]",
        "null",
        "{}",
        r#"["haiku"]"#,
        r#"["linux","linux"]"#,
        r#"["windows"]"#,
    ] {
        let entry = format!(r#","platforms":{value}"#);
        let plugin = parse(unix, &entry).unwrap();
        assert_eq!(plugin.problems.len(), 5, "{value}");
        assert!(plugin.language_servers.is_empty());
        assert!(plugin.formatters.is_empty());
        assert!(plugin.fixers.is_empty());
        assert!(plugin.commands.is_empty());
        assert!(plugin.keybindings.is_empty());
    }
}

#[test]
fn windows_permissions_cover_the_exact_file_and_every_declared_platform() {
    let zls = Permission::Program("zls".to_owned());
    let prettier = Permission::Program("prettier.cmd".to_owned());
    for (program, zls_allowed, prettier_allowed) in [
        ("zls", true, false),
        ("zls.exe", true, false),
        ("ZLS.EXE", true, false),
        ("zls.cmd", false, false),
        ("prettier.cmd", false, true),
        ("prettier", false, false),
        (r#""C:\Program Files\ZLS.EXE""#, false, false),
        ("zls.cmd.exe", false, false),
    ] {
        for (grant, allowed) in [(&zls, zls_allowed), (&prettier, prettier_allowed)] {
            let grants = std::slice::from_ref(grant);
            assert_eq!(permits(grants, program, true), allowed, "{program}");
            assert_eq!(permits_tool(grants, program, true), allowed, "{program}");
        }
    }
    for (grant, program, allowed) in [
        ("python3.12", "python3.12.exe", true),
        ("python3.12", "python3.12.cmd", false),
        ("node-22.1", "NODE-22.1.EXE", true),
        ("node-22.1", "node-22.exe", false),
        ("node-22.1.exe", "node-22.1", true),
    ] {
        let grants = [Permission::Program(grant.to_owned())];
        assert_eq!(permits(&grants, program, true), allowed, "{program}");
        assert_eq!(permits_tool(&grants, program, true), allowed, "{program}");
    }
    let text = r#"{
        "id":"test","name":"Test","version":"1.0.0","winc":">=1.0.0",
        "permissions":[{"kind":"process","command":"zls"}], "contributes":{"languageServers":[
            {"language":"zig","command":"ZLS.EXE","platforms":["windows"]},
            {"language":"zig","command":"ZLS.EXE","platforms":["windows","linux"]},
            {"language":"zig","command":"zls.cmd","platforms":["windows"]}
        ]}
    }"#;
    let plugin = Plugin::parse(text, "1.0.0").unwrap();
    assert_eq!(plugin.language_servers.len(), 1);
    assert_eq!(plugin.problems.len(), 2);
    assert_eq!(plugin.permissions, [zls]);
    let invalid = text.replace(
        r#"{"kind":"process","command":"zls"}"#,
        r#"{"program":"zls"}"#,
    );
    assert!(Plugin::parse(&invalid, "1.0.0").is_err());
}

#[test]
fn plugin_menu_and_button_manifest_validation() {
    let raw = r#"{
        "id":"acme.tools","name":"Tools","version":"1.0.0","winc":">=0.2.0",
        "contributes":{
            "menus":[
                {"command":"acme.tools.export","where":["file","editor"],"when":{
                    "languages":["markdown"],"extensions":["MD"],"fileNames":["notes.md"],
                    "projectFiles":["build.gradle"]
                }},
                {"command":"snippet:acme.tools.wrap","where":["selection"]},
                {"command":"acme.tools.export","where":["project"]},
                {"where":["tab"]},
                {"command":"copy","where":"editor"},
                {"command":"copy","where":[]},
                {"command":"copy","where":["file","file"]},
                {"command":"copy","where":["statusBar"]},
                {"command":"snippet:acme.tools.wrap","where":["selection","file"]},
                {"command":"snippet:acme.tools.wrap","where":["project"]},
                {"command":"copy","where":["tab"],"when":{"unknown":["x"]}}
            ],
            "buttons":[
                {"command":"copy","where":"tabBar","title":"Copy","icon":"icons/copy.svg"},
                {"command":"snippet:acme.tools.wrap","where":"statusBar","title":"Wrap"},
                {"where":"tabBar","title":"Copy"},
                {"command":"copy","where":"tabBar"},
                {"command":"copy","where":["tabBar"],"title":"Copy"},
                {"command":"copy","where":"tabBar","title":"Copy","icon":"../copy.svg"},
                {"command":"copy","where":"tabBar","title":"Copy","icon":"icons/copy.png"}
            ]
        }
    }"#;
    let plugin = Plugin::parse(raw, "0.2.500").unwrap();
    assert_eq!(plugin.menus.len(), 4);
    assert_eq!(
        plugin.menus[0].locations,
        [MenuLocation::File, MenuLocation::Editor]
    );
    assert_eq!(plugin.menus[0].when.extensions.as_deref().unwrap(), ["MD"]);
    assert_eq!(plugin.menus[2].locations, [MenuLocation::Project]);
    assert_eq!(plugin.buttons.len(), 2);
    assert_eq!(
        plugin.buttons[0].icon,
        Some(ButtonIcon::File("icons/copy.svg".into()))
    );
    assert_eq!(plugin.buttons[1].location, ButtonLocation::StatusBar);
    assert_eq!(plugin.problems.len(), 13);
}

#[test]
fn plugin_toolbar_button_location_parses() {
    let raw = r#"{
        "id":"acme.tools","name":"Tools","version":"1.0.0","winc":">=0.2.0",
        "contributes":{"buttons":[
            {"command":"copy","where":"toolbar","title":"Copy",
             "when":{"languages":["markdown"]}}
        ]}
    }"#;
    let plugin = Plugin::parse(raw, "0.2.500").unwrap();
    assert!(plugin.problems.is_empty());
    assert_eq!(plugin.buttons.len(), 1);
    assert_eq!(plugin.buttons[0].location, ButtonLocation::Toolbar);
    assert_eq!(
        plugin.buttons[0].when.languages.as_deref().unwrap(),
        ["markdown"]
    );
}

#[test]
fn plugin_inputs_parse_all_types_and_drop_invalid_entries() {
    let raw = r#"{
        "id":"acme.cpp","name":"C++ Tools","version":"1.0.0","winc":">=0.2.0",
        "permissions":[{"kind":"process","command":"clang++"}],
        "contributes":{
            "settings":[
                {"key":"buildDir","title":"Build dir","type":"string","default":"build"}
            ],
            "inputs":[
                {"key":"output","title":"Output file","type":"saveFile",
                 "default":"${setting:buildDir}/${file:stem}","extensions":["out","bin"]},
                {"key":"std","title":"C++ standard","type":"choice",
                 "options":["c++17","c++20","c++23"],"default":"c++20"},
                {"key":"include","title":"Include folder","type":"folder","required":false,
                 "default":"${project:root}/include"},
                {"key":"source","title":"Main file","type":"file","extensions":["c","cpp","cc"]},
                {"key":"jobs","title":"Parallel jobs","type":"number","default":4,"min":1,"max":64},
                {"key":"debug","title":"Debug symbols","type":"boolean","default":true,"required":false},
                {"key":"target","title":"Target name","type":"text","placeholder":"app"},
                {"key":"message","title":"Message","type":"text","remember":false},
                {"key":"1bad","title":"Bad key","type":"text"},
                {"key":"target","title":"Duplicate key","type":"text"},
                {"key":"buildDir","title":"Collides with setting","type":"text"},
                {"key":"noTitle","type":"text"},
                {"key":"badType","title":"Bad type","type":"password"},
                {"key":"badDefault","title":"Bad default","type":"number","default":"4"},
                {"key":"outOfRange","title":"Range","type":"number","default":0,"min":1,"max":10},
                {"key":"badMinMax","title":"MinMax","type":"number","min":10,"max":5},
                {"key":"badOpts","title":"No opts","type":"choice","options":[]},
                {"key":"dupOpts","title":"Dup opts","type":"choice","options":["a","a"]},
                {"key":"badChoiceDef","title":"Choice def","type":"choice","options":["a"],"default":"b"},
                {"key":"unknownField","title":"Extra","type":"folder","placeholder":"nope"},
                {"key":"upperExt","title":"Upper ext","type":"file","extensions":["CPP"]},
                {"key":"dotExt","title":"Dot ext","type":"saveFile","extensions":[".out"]},
                {"key":"selDefault","title":"Selection","type":"text","default":"${selection:text}"},
                {"key":"inputDefault","title":"Self ref","type":"text","default":"${input:target}"},
                {"key":"missingSetting","title":"Missing","type":"text","default":"${setting:nope}"}
            ],
            "commands":[
                {
                    "id":"compile","title":"C++: Compile","command":"clang++",
                    "args":["${file:path}","-std=${input:std}","-o","${input:output}","-j${input:jobs}"],
                    "cwd":"${input:include}",
                    "env":{"DEBUG":"${input:debug}"},
                    "in":"terminal"
                },
                {
                    "id":"undeclared","title":"Broken","command":"clang++",
                    "args":["${input:missing}"],"in":"terminal"
                }
            ]
        }
    }"#;
    let plugin = Plugin::parse(raw, "0.2.500").unwrap();
    assert_eq!(plugin.inputs.len(), 8);
    assert_eq!(plugin.inputs[0].kind, InputType::SaveFile);
    assert_eq!(plugin.inputs[0].extensions, ["out", "bin"]);
    assert!(plugin.inputs[0].required);
    assert!(plugin.inputs[0].remember);
    assert_eq!(plugin.inputs[1].kind, InputType::Choice);
    assert_eq!(plugin.inputs[2].kind, InputType::Folder);
    assert!(!plugin.inputs[2].required);
    assert_eq!(plugin.inputs[3].kind, InputType::File);
    assert_eq!(plugin.inputs[4].kind, InputType::Number);
    assert_eq!(plugin.inputs[4].constraints.min, Some(1.0));
    assert_eq!(plugin.inputs[4].constraints.max, Some(64.0));
    assert_eq!(plugin.inputs[5].kind, InputType::Boolean);
    assert_eq!(plugin.inputs[6].kind, InputType::Text);
    assert_eq!(plugin.inputs[6].placeholder, "app");
    assert!(!plugin.inputs[7].remember);
    assert_eq!(plugin.commands.len(), 1);
    assert_eq!(plugin.commands[0].id, "compile");
    assert_eq!(plugin.problems.len(), 18);
}

#[test]
fn plugin_input_defaults_follow_settings_of_the_same_type() {
    let raw = r#"{
        "id":"acme.cpp","name":"C++ Tools","version":"1.0.0","winc":">=0.2.0",
        "contributes":{
            "settings":[
                {"key":"buildDir","title":"Build dir","type":"string","default":"build"},
                {"key":"jobs","title":"Jobs","type":"number","default":4},
                {"key":"debug","title":"Debug","type":"boolean","default":false},
                {"key":"std","title":"Standard","type":"choice","options":["c++17","c++20"],"default":"c++17"}
            ],
            "inputs":[
                {"key":"output","title":"Output","type":"text","default":"${setting:buildDir}/app"},
                {"key":"njobs","title":"Jobs","type":"number","default":"${setting:jobs}","max":16},
                {"key":"symbols","title":"Debug","type":"boolean","default":"${setting:debug}"},
                {"key":"standard","title":"Standard","type":"choice",
                 "options":["c++17","c++20"],"default":"${setting:std}"},
                {"key":"named","title":"Named","type":"choice",
                 "options":["build","dist"],"default":"${setting:buildDir}"},
                {"key":"wrongType","title":"Wrong type","type":"number","default":"${setting:debug}"},
                {"key":"partial","title":"Partial","type":"number","default":"1${setting:jobs}"},
                {"key":"missing","title":"Missing","type":"boolean","default":"${setting:nope}"}
            ]
        }
    }"#;
    let plugin = Plugin::parse(raw, "0.2.500").unwrap();
    assert_eq!(plugin.inputs.len(), 5);
    assert_eq!(plugin.problems.len(), 3);
    let resolve = |index: usize, value: &str| {
        plugin.inputs[index].resolve_default(|_| Some(value.to_owned()), |_| "out/app".into())
    };
    assert_eq!(resolve(0, ""), Some(Json::String("out/app".into())));
    assert_eq!(resolve(1, "8"), Some(Json::Number(8.0)));
    assert_eq!(resolve(1, "32"), None);
    assert_eq!(resolve(2, "true"), Some(Json::Bool(true)));
    assert_eq!(resolve(3, "c++20"), Some(Json::String("c++20".into())));
    assert_eq!(resolve(4, "release"), None);
}

#[test]
fn plugin_inputs_limit_and_reference_positions() {
    let mut entries = Vec::new();
    for i in 0..18 {
        entries.push(format!(
            r#"{{"key":"k{i}","title":"Field {i}","type":"text"}}"#
        ));
    }
    let raw = format!(
        r#"{{
            "id":"acme.lim","name":"Limit","version":"1.0.0","winc":">=0.2.0",
            "permissions":[{{"kind":"process","command":"clang++"}}],
            "contributes":{{
                "inputs":[{}],
                "languageServers":[{{"language":"cpp","command":"clang++ ${{input:k0}}"}}],
                "formatters":[{{"language":"cpp","command":"clang++ ${{input:k0}}"}}],
                "fixers":[{{"language":"cpp","command":"clang++ ${{input:k0}}"}}],
                "menus":[{{"command":"copy","where":["editor"],"title":"Run ${{input:k0}}"}}],
                "buttons":[{{"command":"copy","where":"tabBar","title":"Run ${{input:k0}}"}}],
                "keybindings":[
                    {{"key":"ctrl+k","command":"acme.lim.${{input:k0}}"}},
                    {{"key":"ctrl+j","snippet":"hello ${{input:k0}}"}}
                ],
                "commands":[
                    {{"id":"narrow","title":"Narrow","command":"${{input:k0}}","in":"terminal"}}
                ]
            }}
        }}"#,
        entries.join(",")
    );
    let plugin = Plugin::parse(&raw, "0.2.500").unwrap();
    assert_eq!(plugin.inputs.len(), MAX_INPUTS);
    assert!(plugin.language_servers.is_empty());
    assert!(plugin.formatters.is_empty());
    assert!(plugin.fixers.is_empty());
    assert!(plugin.menus.is_empty());
    assert!(plugin.buttons.is_empty());
    assert!(plugin.keybindings.is_empty());
    // 程序名含输入引用时需要宽泛的 process 权限。
    assert!(plugin.commands.is_empty());
    assert_eq!(plugin.problems.len(), 10);

    let broad = raw.replace(r#"{"kind":"process","command":"clang++"}"#, r#""process""#);
    let plugin = Plugin::parse(&broad, "0.2.500").unwrap();
    assert_eq!(plugin.commands.len(), 1);
}

#[test]
fn plugin_dialogs_parse_fields_buttons_footers_and_reject_invalid() {
    let raw = r#"{
        "id":"acme.dlg","name":"Dialog Tools","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],
        "contributes":{
            "settings":[
                {"key":"mode","title":"Mode","type":"choice","options":["debug","release"],"default":"debug"},
                {"key":"jobs","title":"Jobs","type":"number","default":4}
            ],
            "inputs":[
                {"key":"target","title":"Target","type":"text","default":"app"}
            ],
            "commands":[
                {"id":"build","title":"Build","command":"make","in":"terminal"},
                {"id":"clean","title":"Clean","command":"make clean","in":"terminal"}
            ],
            "dialogs":[
                {
                    "id":"main",
                    "title":"Build Setup",
                    "description":"Configure and run builds",
                    "fields":[
                        "mode",
                        {"title":"Clean output","description":"Remove build artifacts","label":"Clean","command":"acme.dlg.clean"},
                        "target"
                    ]
                },
                {
                    "id":"custom-footer",
                    "title":"Custom Footer",
                    "fields":["jobs"],
                    "footer":{
                        "left":{"title":"Reset View","command":"selectAll"},
                        "right":[
                            {"action":"apply","title":"Save"},
                            {"title":"Build Now","command":"acme.dlg.build"}
                        ]
                    }
                },
                {
                    "id":"actions-only",
                    "title":"Quick Actions",
                    "footer":{
                        "left":{"title":"Clean","command":"acme.dlg.clean"},
                        "right":[]
                    }
                },
                {"id":"main","title":"Duplicate id","fields":["mode"]},
                {"id":"unknown-key","title":"Bad key","fields":["nope"]},
                {"id":"dup-key","title":"Dup key","fields":["mode","mode"]},
                {"id":"no-label","title":"No label","fields":[{"title":"Run","command":"acme.dlg.build"}]},
                {"id":"no-cmd","title":"No cmd","fields":[{"title":"Run","label":"Go"}]},
                {"id":"snippet-cmd","title":"Bad cmd","fields":[{"title":"Run","label":"Go","command":"snippet:acme.dlg.s"}]},
                {"id":"dialog-cmd","title":"Bad ref","fields":["mode"],"footer":{"right":[{"title":"Open","command":"dialog:acme.dlg.main"}]}},
                {"id":"dup-apply","title":"Dup apply","fields":["mode"],"footer":{"left":{"action":"apply"},"right":[{"action":"apply"}]}},
                {"id":"close-action","title":"Close action","fields":["mode"],"footer":{"right":[{"action":"close"}]}},
                {"id":"bad-action","title":"Bad action","fields":["mode"],"footer":{"right":[{"action":"reset"}]}},
                {"id":"both-act-cmd","title":"Both","fields":["mode"],"footer":{"right":[{"action":"apply","title":"Go","command":"acme.dlg.build"}]}},
                {"id":"neither-act-cmd","title":"Neither","fields":["mode"],"footer":{"right":[{"title":"Nothing"}]}},
                {"id":"null-left","title":"Null left","fields":["mode"],"footer":{"left":null}},
                {"id":"array-left","title":"Array left","fields":["mode"],"footer":{"left":[{"action":"apply"}]}},
                {"id":"empty-no-cmd","title":"Empty","fields":[]},
                {"id":"unknown-field","title":"Extra","fields":["mode"],"extra":true}
            ],
            "menus":[
                {"command":"dialog:acme.dlg.main","where":["editor"]},
                {"command":"dialog:badref","where":["editor"]}
            ],
            "buttons":[
                {"command":"dialog:acme.dlg.main","where":"statusBar","title":"Setup"}
            ],
            "keybindings":[
                {"key":"ctrl+alt+b","command":"dialog:acme.dlg.main"}
            ]
        }
    }"#;
    let plugin = Plugin::parse(raw, "0.2.500").unwrap();
    assert_eq!(plugin.dialogs.len(), 3);
    assert_eq!(plugin.dialogs[0].id, "main");
    assert_eq!(plugin.dialogs[0].description, "Configure and run builds");
    assert_eq!(plugin.dialogs[0].fields.len(), 3);
    assert!(matches!(plugin.dialogs[0].fields[0], DialogField::Setting(ref k, _) if k == "mode"));
    assert!(
        matches!(plugin.dialogs[0].fields[1], DialogField::Button(ref b) if b.label == "Clean")
    );
    assert!(matches!(plugin.dialogs[0].fields[2], DialogField::Input(ref k, _) if k == "target"));
    assert!(plugin.dialogs[0].footer.left.is_none());
    assert_eq!(
        plugin.dialogs[0].footer.right,
        vec![DialogFooterButton::Apply { title: None }]
    );
    assert!(matches!(
        plugin.dialogs[1].footer.left,
        Some(DialogFooterButton::Command { ref command, .. }) if command == "selectAll"
    ));
    assert_eq!(plugin.dialogs[1].footer.right.len(), 2);
    assert!(plugin.dialogs[2].fields.is_empty());
    assert!(plugin.dialogs[2].footer.right.is_empty());
    assert_eq!(plugin.menus.len(), 1);
    assert!(matches!(
        plugin.menus[0].target,
        KeybindingTarget::Dialog(ref id) if id == "dialog:acme.dlg.main"
    ));
    assert_eq!(plugin.buttons.len(), 1);
    assert_eq!(plugin.keybindings.len(), 1);
    assert_eq!(plugin.problems.len(), 17);
}

#[test]
fn plugin_dialogs_limits() {
    let mut dialogs = Vec::new();
    for i in 0..=MAX_DIALOGS {
        dialogs.push(format!(
            r#"{{"id":"d{i}","title":"Dialog {i}","fields":["flag"]}}"#
        ));
    }
    let raw = format!(
        r#"{{
            "id":"acme.dlglim","name":"Limits","version":"1.0.0","winc":">=0.2.0",
            "contributes":{{
                "settings":[{{"key":"flag","title":"Flag","type":"boolean","default":false}}],
                "dialogs":[{}]
            }}
        }}"#,
        dialogs.join(",")
    );
    let plugin = Plugin::parse(&raw, "0.2.500").unwrap();
    assert_eq!(plugin.dialogs.len(), MAX_DIALOGS);
    assert_eq!(plugin.problems.len(), 1);

    let many_fields: Vec<String> = (0..=MAX_DIALOG_FIELDS)
        .map(|i| format!(r#"{{"title":"R{i}","label":"Go","command":"selectAll"}}"#))
        .collect();
    let many_buttons: Vec<String> = (0..=MAX_DIALOG_FOOTER_RIGHT)
        .map(|i| format!(r#"{{"title":"B{i}","command":"selectAll"}}"#))
        .collect();
    let raw_nested = format!(
        r#"{{
            "id":"acme.dlglim2","name":"Limits 2","version":"1.0.0","winc":">=0.2.0",
            "contributes":{{
                "settings":[{{"key":"flag","title":"Flag","type":"boolean","default":false}}],
                "dialogs":[
                    {{"id":"too-many-fields","title":"Too many fields","fields":[{}]}},
                    {{"id":"too-many-buttons","title":"Too many buttons","fields":["flag"],"footer":{{"right":[{}]}}}}
                ]
            }}
        }}"#,
        many_fields.join(","),
        many_buttons.join(",")
    );
    let plugin = Plugin::parse(&raw_nested, "0.2.500").unwrap();
    assert!(plugin.dialogs.is_empty());
    assert_eq!(plugin.problems.len(), 2);
}

#[test]
fn localization_resolution_and_fallback_order() {
    let raw = r#"{
        "id": "acme.l10n",
        "name": "%plugin.name%",
        "version": "1.0.0",
        "winc": ">=0.2.0",
        "description": "%plugin.desc%",
        "permissions": [{"kind": "process", "command": "clang++"}],
        "contributes": {
            "settings": [
                {
                    "key": "opt",
                    "title": "%setting.title%",
                    "description": "%setting.desc%",
                    "type": "choice",
                    "options": ["%opt.raw%", "release"],
                    "optionLabels": ["%opt.debug%", "Keep %opt.release%"],
                    "default": "%opt.raw%"
                }
            ],
            "inputs": [
                {
                    "key": "target",
                    "title": "%input.title%",
                    "description": "%missing.key%",
                    "type": "text",
                    "placeholder": "%input.placeholder%",
                    "default": "%input.default%"
                },
                {
                    "key": "std",
                    "title": "Std %100%",
                    "type": "choice",
                    "options": ["c17", "c20"],
                    "optionLabels": ["%std.c17%", "%std.c20%"],
                    "default": "c20"
                }
            ],
            "commands": [
                {
                    "id": "build",
                    "title": "%cmd.title%",
                    "command": "clang++",
                    "args": ["%cmd.arg%"],
                    "env": {"FLAG": "%cmd.env%"},
                    "in": "terminal"
                }
            ],
            "menus": [
                {
                    "command": "acme.l10n.build",
                    "where": ["file"],
                    "title": "%menu.title%",
                    "when": {"fileNames": ["%when.file%"]}
                }
            ],
            "buttons": [
                {
                    "command": "acme.l10n.build",
                    "where": "statusBar",
                    "title": "%btn.title%"
                }
            ],
            "dialogs": [
                {
                    "id": "main",
                    "title": "%dlg.title%",
                    "description": "%missing.key%",
                    "fields": [
                        "opt",
                        "target",
                        "std",
                        {
                            "title": "%row.title%",
                            "description": "%row.desc%",
                            "label": "%row.label%",
                            "command": "acme.l10n.build"
                        }
                    ],
                    "footer": {
                        "left": {"title": "%footer.left%", "command": "acme.l10n.build"},
                        "right": [
                            {"action": "apply", "title": "%footer.apply%"},
                            {"title": "%footer.run%", "command": "acme.l10n.build"}
                        ]
                    }
                }
            ]
        }
    }"#;

    let mut tables = LocaleTables::default();
    assert!(
        tables.insert(
            "zh-CN",
            parse_locale_table(
                r#"{
                // 精确标签覆盖
                "plugin.name": "精确中文名",
                "opt.debug": "调试模式",
                "cmd.arg": "不应替换",
                "opt.raw": "不应替换",
                "when.file": "不应替换",
            }"#
            )
            .unwrap()
        )
    );
    assert!(tables.insert(
        "zh",
        parse_locale_table(r#"{"plugin.name":"通用中文","plugin.desc":"语言级说明"}"#).unwrap()
    ));
    assert!(tables.insert(
        "zh-TW",
        parse_locale_table(r#"{"setting.title":"同语言回退标题"}"#).unwrap()
    ));
    assert!(
        tables.insert(
            "en-US",
            parse_locale_table(
                r#"{
                "setting.desc": "US fallback desc",
                "input.title": "Target",
                "input.placeholder": "Enter target",
                "std.c17": "C++17",
                "std.c20": "C++20",
                "cmd.title": "Build",
                "menu.title": "Menu Build",
                "btn.title": "Btn Build",
                "dlg.title": "Dialog Title",
                "row.title": "Row Title",
                "row.desc": "Row Desc",
                "row.label": "Row Label",
                "footer.left": "Left Cmd",
                "footer.apply": "Apply Now",
                "footer.run": "Run Now"
            }"#
            )
            .unwrap()
        )
    );
    assert!(
        tables.insert(
            "en",
            parse_locale_table(
                r#"{"setting.desc":"en base","input.placeholder":"en placeholder"}"#
            )
            .unwrap()
        )
    );
    assert!(!tables.insert(
        "en",
        parse_locale_table(r#"{"en.only":"只来自 en"}"#).unwrap()
    ));

    let mut en_only = LocaleTables::default();
    assert!(en_only.insert(
        "en",
        parse_locale_table(r#"{"plugin.name":"Base EN"}"#).unwrap()
    ));
    assert_eq!(
        en_only.lookup(winc_i18n::Locale::ZhCn, "plugin.name"),
        Some("Base EN")
    );

    let mut plugin = Plugin::parse(raw, "0.2.500").unwrap();
    assert!(plugin.problems.is_empty());
    plugin.apply_locales(&tables, winc_i18n::Locale::ZhCn);

    assert_eq!(plugin.name, "精确中文名");
    assert_eq!(plugin.description, "语言级说明");
    assert_eq!(plugin.settings[0].title, "同语言回退标题");
    assert_eq!(plugin.settings[0].description, "US fallback desc");
    assert_eq!(plugin.settings[0].options, ["%opt.raw%", "release"]);
    assert_eq!(
        plugin.settings[0].option_labels,
        ["调试模式", "Keep %opt.release%"]
    );
    assert_eq!(plugin.settings[0].default, Json::String("%opt.raw%".into()));

    assert_eq!(plugin.inputs[0].title, "Target");
    assert_eq!(plugin.inputs[0].description, "%missing.key%");
    assert_eq!(plugin.inputs[0].placeholder, "Enter target");
    assert_eq!(
        plugin.inputs[0].default,
        Some(Json::String("%input.default%".into()))
    );
    assert_eq!(plugin.inputs[1].title, "Std %100%");
    assert_eq!(plugin.inputs[1].option_labels, ["C++17", "C++20"]);

    assert_eq!(plugin.commands[0].run.name, "Build");
    assert_eq!(plugin.commands[0].run.args, ["%cmd.arg%"]);
    assert_eq!(
        plugin.commands[0].run.env,
        [("FLAG".to_owned(), "%cmd.env%".to_owned())]
    );
    assert_eq!(plugin.menus[0].title.as_deref(), Some("Menu Build"));
    assert_eq!(
        plugin.menus[0].when.file_names.as_deref(),
        Some(&["%when.file%".to_owned()][..])
    );
    assert_eq!(plugin.buttons[0].title, "Btn Build");

    let dialog = &plugin.dialogs[0];
    assert_eq!(dialog.title, "Dialog Title");
    assert_eq!(dialog.description, "%missing.key%");
    match &dialog.fields[3] {
        DialogField::Button(row) => {
            assert_eq!(row.title, "Row Title");
            assert_eq!(row.description, "Row Desc");
            assert_eq!(row.label, "Row Label");
        }
        other => panic!("预期按钮行：{other:?}"),
    }
    assert_eq!(
        dialog.footer.left,
        Some(DialogFooterButton::Command {
            title: "Left Cmd".into(),
            command: "acme.l10n.build".into(),
        })
    );
    assert_eq!(
        dialog.footer.right,
        [
            DialogFooterButton::Apply {
                title: Some("Apply Now".into()),
            },
            DialogFooterButton::Command {
                title: "Run Now".into(),
                command: "acme.l10n.build".into(),
            },
        ]
    );
    // 同一缺失键在两处出现时只报告一次。
    assert_eq!(plugin.problems.len(), 1);
    assert!(plugin.problems[0].contains("missing.key"));

    // 校验语言文件解析与标签识别。
    assert!(parse_locale_table("{").is_none());
    assert!(parse_locale_table("[]").is_none());
    assert!(parse_locale_table(r#"{"ok":123}"#).is_none());
    assert!(parse_locale_table(r#"{"0bad":"x"}"#).is_none());
    assert_eq!(
        locale_tag_from_file_name("zh-cn.json").as_deref(),
        Some("zh-CN")
    );
    assert_eq!(
        locale_tag_from_file_name("zh-hans-cn.json").as_deref(),
        Some("zh-Hans-CN")
    );
    assert!(locale_tag_from_file_name("README.md").is_none());
    assert!(locale_tag_from_file_name("messages.json").is_none());
    assert!(locale_tag_from_file_name("en_US.json").is_none());
    assert!(locale_tag_from_file_name("123.json").is_none());
}

#[test]
fn choice_option_labels_validation() {
    let raw = r#"{
        "id": "acme.choices",
        "name": "Choices",
        "version": "1.0.0",
        "winc": ">=0.2.0",
        "contributes": {
            "settings": [
                {
                    "key": "good",
                    "title": "Good",
                    "type": "choice",
                    "options": ["a", "b"],
                    "optionLabels": ["Alpha", "Beta"],
                    "default": "a"
                },
                {
                    "key": "plain",
                    "title": "Plain",
                    "type": "choice",
                    "options": ["x", "y"],
                    "default": "x"
                },
                {
                    "key": "short",
                    "title": "Short",
                    "type": "choice",
                    "options": ["a", "b"],
                    "optionLabels": ["Alpha"],
                    "default": "a"
                },
                {
                    "key": "nonString",
                    "title": "Non string",
                    "type": "choice",
                    "options": ["a", "b"],
                    "optionLabels": ["Alpha", 2],
                    "default": "a"
                },
                {
                    "key": "wrongKind",
                    "title": "Wrong kind",
                    "type": "string",
                    "optionLabels": ["Alpha"],
                    "default": "a"
                }
            ],
            "inputs": [
                {
                    "key": "inGood",
                    "title": "Input Good",
                    "type": "choice",
                    "options": ["fast", "small"],
                    "optionLabels": ["Fast", "Small"]
                },
                {
                    "key": "inLong",
                    "title": "Input Long",
                    "type": "choice",
                    "options": ["fast"],
                    "optionLabels": ["Fast", "Extra"]
                },
                {
                    "key": "inText",
                    "title": "Input Text",
                    "type": "text",
                    "optionLabels": ["Nope"]
                }
            ]
        }
    }"#;
    let plugin = Plugin::parse(raw, "0.2.500").unwrap();
    assert_eq!(plugin.settings.len(), 2);
    assert_eq!(plugin.settings[0].option_label(1), Some("Beta"));
    assert_eq!(plugin.settings[0].label_for("b"), "Beta");
    assert_eq!(plugin.settings[1].option_label(1), Some("y"));
    assert_eq!(plugin.settings[1].label_for("y"), "y");
    assert_eq!(plugin.inputs.len(), 1);
    assert_eq!(plugin.inputs[0].option_label(0), Some("Fast"));
    assert_eq!(plugin.inputs[0].label_for("small"), "Small");
    assert_eq!(plugin.problems.len(), 5);
}

#[test]
fn setting_types_constraints_and_secret_references() {
    let raw = r#"{
        "id":"acme.deploy","name":"Deploy","version":"1.0.0","winc":">=0.2.0",
        "permissions":[{"kind":"process","command":"deploy"}],
        "contributes":{
            "settings":[
                {"key":"config","title":"Config","type":"file","default":"",
                 "extensions":["toml"],"placeholder":"deploy.toml"},
                {"key":"outDir","title":"Output","type":"folder","default":"~/out"},
                {"key":"token","title":"Token","type":"secret","pattern":"[A-Za-z0-9]+"},
                {"key":"notes","title":"Notes","type":"string","default":"a\nb","multiline":true},
                {"key":"region","title":"Region","type":"string","default":"eu-1",
                 "pattern":"[a-z]+-[0-9]","patternMessage":"Use a region such as eu-1."},
                {"key":"retries","title":"Retries","type":"number","default":3,
                 "min":0,"max":10,"integer":true},
                {"key":"secretDefault","title":"Bad","type":"secret","default":"x"},
                {"key":"multiNumber","title":"Bad","type":"number","default":1,"multiline":true},
                {"key":"folderExt","title":"Bad","type":"folder","default":"","extensions":["x"]},
                {"key":"badPattern","title":"Bad","type":"string","default":"","pattern":"("},
                {"key":"patternDefault","title":"Bad","type":"string","default":"EU",
                 "pattern":"[a-z]+"},
                {"key":"relative","title":"Bad","type":"folder","default":"out"},
                {"key":"fraction","title":"Bad","type":"number","default":1.5,"integer":true},
                {"key":"lonelyMessage","title":"Bad","type":"string","default":"",
                 "patternMessage":"x"},
                {"key":"patternNumber","title":"Bad","type":"number","default":1,"pattern":"1"}
            ],
            "inputs":[
                {"key":"otp","title":"One-time code","type":"secret","pattern":"[0-9]{6}"},
                {"key":"remembered","title":"Bad","type":"secret","remember":true},
                {"key":"leak","title":"Bad","type":"text","default":"${setting:token}"}
            ],
            "commands":[
                {"id":"push","title":"Push","command":"deploy",
                 "args":["--out","${setting:outDir}"],
                 "env":{"TOKEN":"${setting:token}","OTP":"${input:otp}"},"in":"terminal"},
                {"id":"argLeak","title":"Bad","command":"deploy","args":["${setting:token}"],
                 "in":"terminal"},
                {"id":"cwdLeak","title":"Bad","command":"deploy","cwd":"${input:otp}",
                 "in":"terminal"}
            ]
        }
    }"#;
    let plugin = Plugin::parse(raw, "0.2.500").unwrap();
    let keys: Vec<_> = plugin.settings.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(
        keys,
        ["config", "outDir", "token", "notes", "region", "retries"]
    );
    let inputs: Vec<_> = plugin.inputs.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(inputs, ["otp"]);
    assert!(!plugin.inputs[0].remember);
    let commands: Vec<_> = plugin.commands.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(commands, ["push"]);
    assert_eq!(plugin.problems.len(), 13);

    let [config, out_dir, token, notes, region, retries] = &plugin.settings[..] else {
        unreachable!()
    };
    assert_eq!(config.placeholder, "deploy.toml");
    assert!(notes.multiline);
    assert!(token.is_secret() && out_dir.is_path());
    assert_eq!(
        config.parse_input("/etc/deploy.toml"),
        Ok(Json::String("/etc/deploy.toml".into()))
    );
    assert_eq!(
        config.parse_input(r"C:\etc\deploy.toml"),
        Ok(Json::String(r"C:\etc\deploy.toml".into()))
    );
    assert_eq!(config.parse_input("/etc/deploy.yaml"), Err(None));
    assert_eq!(
        config.parse_input("deploy.toml"),
        Err(Some(Violation::Path))
    );
    assert_eq!(region.parse_input("EU"), Err(Some(Violation::Pattern)));
    assert_eq!(
        region.constraints.pattern_message,
        "Use a region such as eu-1."
    );
    assert_eq!(
        retries.parse_input("11"),
        Err(Some(Violation::Range(Some(0.0), Some(10.0))))
    );
    assert_eq!(retries.parse_input("2.5"), Err(Some(Violation::Integer)));

    // 保存的值不符合声明时回退到默认值，机密设置从不读取保存的值。
    let saved: std::collections::BTreeMap<String, Json> = [
        ("retries".to_owned(), Json::Number(99.0)),
        ("region".to_owned(), Json::String("eu-2".into())),
        ("token".to_owned(), Json::String("leaked".into())),
    ]
    .into();
    assert_eq!(retries.rejected(Some(&saved)), Some(&Json::Number(99.0)));
    assert_eq!(retries.value(Some(&saved)), &Json::Number(3.0));
    assert_eq!(region.rejected(Some(&saved)), None);
    assert_eq!(region.value(Some(&saved)), &Json::String("eu-2".into()));
    assert_eq!(token.rejected(Some(&saved)), None);
    assert_eq!(token.value(Some(&saved)), &Json::String(String::new()));
    assert_eq!(expand_home("~/out", "/home/me/"), "/home/me/out");
    assert_eq!(expand_home("/srv/out", "/home/me"), "/srv/out");
}

#[test]
fn language_editor_defaults_parse_and_yield_to_user_settings() {
    let manifest = |editor: &str| {
        let text = format!(
            r#"{{"id":"acme.my","name":"My","version":"1.0.0","winc":">=0.2.0",
            "contributes":{{"languages":[
                {{"id":"mylang","name":"MyLang","editor":{editor}}},
                {{"language":"zig","editor":{{"tabWidth":8}}}}
            ]}}}}"#
        );
        Plugin::parse(&text, "0.2.441").unwrap()
    };
    let plugin = manifest(
        r#"{"tabWidth":2,"insertSpaces":false,"wordWrap":true,"rulers":[80,100,120,400],
        "formatOnSave":true}"#,
    );
    assert!(plugin.problems.is_empty(), "{:?}", plugin.problems);
    let given = &plugin.definitions[0].editor;
    assert_eq!(
        given,
        &EditorDefaults {
            tab_width: Some(2),
            insert_spaces: Some(false),
            word_wrap: Some(true),
            rulers: Some(vec![80, 100, 120, 400]),
            format_on_save: Some(true),
        }
    );
    assert_eq!(
        (
            plugin.languages[0].language.as_str(),
            plugin.languages[0].editor.tab_width
        ),
        ("zig", Some(8))
    );

    for editor in [
        "[]",
        r#"{"tabSize":2}"#,
        r#"{"tabWidth":0}"#,
        r#"{"tabWidth":17}"#,
        r#"{"tabWidth":2.5}"#,
        r#"{"tabWidth":"2"}"#,
        r#"{"insertSpaces":"yes"}"#,
        r#"{"wordWrap":1}"#,
        r#"{"rulers":80}"#,
        r#"{"rulers":[0]}"#,
        r#"{"rulers":[401]}"#,
        r#"{"rulers":[100,80]}"#,
        r#"{"rulers":[80,80]}"#,
        r#"{"rulers":[10,20,30,40,50]}"#,
        r#"{"formatOnSave":null}"#,
    ] {
        // 未知的键只报告，其余错误使条目无效。
        let plugin = manifest(editor);
        let unknown = editor.contains("tabSize");
        assert_eq!(plugin.definitions.len(), usize::from(unknown), "{editor}");
        assert_eq!(plugin.languages.len(), 1, "{editor}");
        assert_eq!(plugin.problems.len(), 1, "{editor}");
        assert!(plugin.problems[0].starts_with("languages[1]"), "{editor}");
    }

    let (unset, _) = crate::Config::parse("{}");
    assert_eq!(&given.unset_in(&unset), given);
    let (set, problems) = crate::Config::parse(
        r#"{"editor":{"tabWidth":4,"wordWrap":false,"rulers":[72]},"format":{"onSave":false}}"#,
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        given.unset_in(&set),
        EditorDefaults {
            insert_spaces: Some(false),
            ..EditorDefaults::default()
        }
    );
}
