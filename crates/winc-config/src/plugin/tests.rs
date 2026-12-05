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
