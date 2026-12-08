//! 直接启动的命令与其他清单写法的解析。

use super::super::issue::{Issue, Reason};
use super::super::*;
use super::expect;

/// 用权限与 `contributes` 的内容拼出清单并解析。
fn parse(permissions: &str, contributes: &str) -> Plugin {
    Plugin::parse(
        &format!(
            r#"{{"id":"acme.tools","name":"Tools","version":"1.0.0","winc":">=0.2.0",
            "permissions":{permissions},"contributes":{contributes}}}"#
        ),
        "0.2.500",
    )
    .unwrap()
}

#[test]
fn direct_commands_name_one_program_that_the_permission_covers() {
    let plugin = parse(
        r#"[{"kind":"process","command":"node"}]"#,
        r#"{"settings":[{"key":"node","title":"Node","type":"string","default":"node"}],
        "commands":[
            {"id":"a","title":"A","command":"node","args":["it's \"x\""],"shell":false,
                "in":"background"},
            {"id":"b","title":"B","command":"/opt/My Tools/node","shell":false,"in":"terminal"},
            {"id":"c","title":"C","command":"node --version","shell":false,"in":"terminal"},
            {"id":"d","title":"D","command":"${files:paths}","shell":false,"in":"terminal"},
            {"id":"e","title":"E","command":"${setting:node}","shell":false,"in":"terminal"}
        ]}"#,
    );
    let ids: Vec<_> = plugin.commands.iter().map(|command| &command.id).collect();
    assert_eq!(ids, ["a"]);
    assert!(!plugin.commands[0].shell);
    assert_eq!(plugin.commands[0].run.args, ["it's \"x\""]);
    let at = |reason: Reason| Issue::from(reason).at("command");
    assert_eq!(
        plugin.problems,
        [
            expect::named(
                "commands",
                2,
                "b",
                at(Reason::Uncovered("/opt/My Tools/node".into()))
            ),
            expect::named(
                "commands",
                3,
                "c",
                at(Reason::DirectArguments("node --version".into()))
            ),
            expect::named(
                "commands",
                4,
                "d",
                at(Reason::FilesReference("${files:paths}"))
            ),
            expect::named(
                "commands",
                5,
                "e",
                at(Reason::Uncovered("${setting:node}".into()))
            ),
        ]
    );
}

#[test]
fn values_per_system_split_one_entry_into_disjoint_commands() {
    let plugin = parse(
        r#"["process"]"#,
        r#"{"commands":[
            {"id":"open","title":"Open","in":"background","shell":false,
                "command":{"macos":"open","windows":"explorer.exe","default":"xdg-open"},
                "args":{"default":["${file:dir}"]},
                "env":{"windows":{"A":"1"},"default":{"A":"2"}}},
            {"id":"a","title":"A","in":"terminal","command":{"mac":"open","default":"x"}},
            {"id":"b","title":"B","in":"terminal","command":{"linux":"x","macos":"y"}},
            {"id":"c","title":"C","in":"terminal","platforms":["linux"],
                "command":{"linux":"x","windows":"y"}},
            {"id":"d","title":"D","in":"terminal","cwd":{"windows":"../out","default":"."},
                "command":"make"}
        ]}"#,
    );
    let open: Vec<_> = plugin
        .commands
        .iter()
        .filter(|command| command.id == "open")
        .map(|command| {
            let platforms: Vec<_> = command.platforms.iter().map(Platform::key).collect();
            let env = &command.run.env[0].1;
            (platforms, command.run.command.as_str(), env.as_str())
        })
        .collect();
    assert_eq!(
        open,
        [
            (vec!["macos"], "open", "2"),
            (vec!["linux"], "xdg-open", "2"),
            (vec!["windows"], "explorer.exe", "1"),
        ]
    );
    let issue = |reason: Reason, steps: &[&str]| {
        steps
            .iter()
            .rev()
            .fold(Issue::from(reason), |issue, step| issue.at(step))
    };
    assert_eq!(
        plugin.problems,
        [
            expect::named(
                "commands",
                2,
                "a",
                issue(Reason::BadPlatformKey("mac".into()), &["command", "mac"]).on_key()
            ),
            expect::named(
                "commands",
                3,
                "b",
                issue(Reason::NoPlatformValue("windows"), &["command"])
            ),
            expect::named(
                "commands",
                4,
                "c",
                issue(Reason::UnusedPlatformValue, &["command", "windows"]).on_key()
            ),
            expect::named(
                "commands",
                5,
                "d",
                issue(Reason::BadCwd("../out".into()), &["cwd", "windows"])
            ),
        ]
    );
    assert!(plugin.commands.iter().any(|command| command.id == "c"));
}

#[test]
fn plugin_script_permissions_cover_only_the_declared_direct_start() {
    let script = Permission::from_json(
        &Json::parse_jsonc(r#"{"kind":"process","command":"${plugin:dir}/scripts/run.sh"}"#)
            .unwrap()
            .0,
    )
    .unwrap();
    let interpreter = Permission::from_json(
        &Json::parse_jsonc(
            r#"{"kind":"process","command":"sh","args":["${plugin:dir}/scripts/run.sh"]}"#,
        )
        .unwrap()
        .0,
    )
    .unwrap();
    assert_eq!(
        Permission::from_json(&interpreter.to_json()),
        Some(interpreter.clone())
    );
    let args = |list: &[&str]| list.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    let file = "${plugin:dir}/scripts/run.sh";
    for (permission, program, given, covered) in [
        (&script, file, args(&["${file:path}"]), true),
        (&script, "${plugin:dir}/scripts/other.sh", args(&[]), false),
        (&interpreter, "sh", args(&[file, "${file:path}"]), true),
        (&interpreter, "/bin/sh", args(&[file]), false),
        (&interpreter, "sh", args(&["-c", "anything"]), false),
        (&interpreter, "bash", args(&[file]), false),
    ] {
        let grants = std::slice::from_ref(permission);
        assert_eq!(
            permits_direct(grants, program, &given, false),
            covered,
            "{program} {given:?}"
        );
        assert!(!permits(
            grants,
            &format!("{program} {}", given.join(" ")),
            false
        ));
    }
    for invalid in [
        r#"{"kind":"process","command":"${plugin:dir}/../x.sh"}"#,
        r#"{"kind":"process","command":"${setting:x}"}"#,
        r#"{"kind":"process","command":"sh","args":["${file:path}"]}"#,
        r#"{"kind":"process","command":"sh","args":"x"}"#,
    ] {
        let value = Json::parse_jsonc(invalid).unwrap().0;
        assert_eq!(Permission::from_json(&value), None, "{invalid}");
    }

    let plugin = parse(
        r#"[{"kind":"process","command":"sh","args":["${plugin:dir}/run.sh"]}]"#,
        r#"{"commands":[
            {"id":"a","title":"A","command":"sh","args":["${plugin:dir}/run.sh"],
                "cwd":"${plugin:dir}/work","shell":false,"in":"terminal"},
            {"id":"b","title":"B","command":"sh ${plugin:dir}/run.sh","in":"terminal"},
            {"id":"c","title":"C","command":"sh","args":["run.sh"],"shell":false,
                "in":"terminal"}
        ]}"#,
    );
    assert_eq!(plugin.commands.len(), 1);
    assert_eq!(
        plugin.commands[0].run.cwd.as_deref(),
        Some("${plugin:dir}/work")
    );
    let shell = Issue::from(Reason::InvocationOnlyDirect("sh".into())).at("command");
    let start = vec!["${plugin:dir}/run.sh".to_owned()];
    let args = Issue::from(Reason::InvocationArgs("sh".into(), start)).at("command");
    assert_eq!(
        plugin.problems,
        [
            expect::named("commands", 2, "b", shell),
            expect::named("commands", 3, "c", args),
        ]
    );
}

#[test]
fn nearest_markers_are_single_names_and_anchor_the_working_folder() {
    let plugin = parse(
        r#"["process"]"#,
        r#"{"commands":[
            {"id":"a","title":"A","command":"go test ./...","cwd":"${file:nearest:go.mod}/cmd",
                "in":"terminal"},
            {"id":"b","title":"B","command":"tool ${file:nearest:a/b}","in":"terminal"}
        ]}"#,
    );
    assert_eq!(plugin.commands.len(), 1);
    let issue = Issue::from(Reason::BadNearest("a/b".into()))
        .marking("${file:nearest:a/b}")
        .at("command");
    assert_eq!(plugin.problems, [expect::named("commands", 2, "b", issue)]);
}

#[test]
fn named_and_built_in_problem_patterns_expand_in_place() {
    let plugin = Plugin::parse(
        r#"{"id":"acme.tools","name":"Tools","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],
        "problemPatterns":{"short":{"regexp":"^(.+):(\\d+): (.+)$","file":1,"line":2,"message":3},
            "bad name":{"regexp":"x","file":1,"line":1,"message":1}},
        "contributes":{"commands":[
            {"id":"a","title":"A","command":"make","in":"background",
                "problemPattern":["short","winc:rustc"]},
            {"id":"b","title":"B","command":"make","in":"background","problemPattern":"long"}
        ]}}"#,
        "0.2.500",
    )
    .unwrap();
    assert_eq!(plugin.commands.len(), 1);
    assert_eq!(plugin.commands[0].problem_patterns.len(), 4);
    let names = "short, winc:gcc, winc:rustc, winc:tsc, winc:go, winc:python";
    let issue = Issue::from(Reason::UnknownPattern("long".into(), names.into()));
    assert_eq!(plugin.problems.len(), 2);
    assert_eq!(
        plugin.problems[1],
        expect::named("commands", 2, "b", issue.at("problemPattern"))
    );
}

#[test]
fn built_in_problem_patterns_read_compiler_output() {
    let parse = |name: &str| {
        ProblemPattern::parse_list(&Json::String(name.into()), &[], &mut Vec::new()).unwrap()
    };
    for (name, line, file, number, column, severity, message, code) in [
        (
            "winc:gcc",
            "src/a.c:12:5: warning: unused variable 'x' [-Wunused-variable]",
            "src/a.c",
            12,
            Some(5),
            Some("warning"),
            "unused variable 'x'",
            Some("-Wunused-variable"),
        ),
        (
            "winc:gcc",
            r"C:\src\a.c:3: fatal error: stdio.h: No such file",
            r"C:\src\a.c",
            3,
            None,
            Some("error"),
            "stdio.h: No such file",
            None,
        ),
        (
            "winc:rustc",
            "src/main.rs:2:5: error[E0425]: cannot find value `x` in this scope",
            "src/main.rs",
            2,
            Some(5),
            Some("error"),
            "cannot find value `x` in this scope",
            Some("E0425"),
        ),
        (
            "winc:rustc",
            "   --> src/lib.rs:10:9",
            "src/lib.rs",
            10,
            Some(9),
            None,
            "--> src/lib.rs:10:9",
            None,
        ),
        (
            "winc:rustc",
            "thread 'main' panicked at src/main.rs:4:5:",
            "src/main.rs",
            4,
            Some(5),
            None,
            "thread 'main' panicked",
            None,
        ),
        (
            "winc:tsc",
            "src/app.ts(3,7): error TS2322: Type 'string' is not assignable to type 'number'.",
            "src/app.ts",
            3,
            Some(7),
            Some("error"),
            "Type 'string' is not assignable to type 'number'.",
            Some("TS2322"),
        ),
        (
            "winc:tsc",
            "src/app.ts:3:7 - error TS2304: Cannot find name 'foo'.",
            "src/app.ts",
            3,
            Some(7),
            Some("error"),
            "Cannot find name 'foo'.",
            Some("TS2304"),
        ),
        (
            "winc:go",
            "./main.go:8:2: undefined: fmt.Printn",
            "./main.go",
            8,
            Some(2),
            None,
            "undefined: fmt.Printn",
            None,
        ),
        (
            "winc:go",
            "    main_test.go:14: got 3, want 4",
            "main_test.go",
            14,
            None,
            None,
            "got 3, want 4",
            None,
        ),
        (
            "winc:python",
            r#"  File "/work/app.py", line 7, in main"#,
            "/work/app.py",
            7,
            None,
            None,
            r#"File "/work/app.py", line 7, in main"#,
            None,
        ),
        (
            "winc:python",
            "app.py:3: error: Incompatible return value type  [return-value]",
            "app.py",
            3,
            None,
            Some("error"),
            "Incompatible return value type",
            Some("return-value"),
        ),
        (
            "winc:python",
            "app.py:1:8: F401 `os` imported but unused",
            "app.py",
            1,
            Some(8),
            None,
            "F401 `os` imported but unused",
            Some("F401"),
        ),
        (
            "winc:python",
            "tests/test_app.py:12: AssertionError",
            "tests/test_app.py",
            12,
            None,
            None,
            "AssertionError",
            None,
        ),
    ] {
        let found: Vec<_> = parse(name)
            .iter()
            .filter_map(|pattern| pattern.captures(line))
            .collect();
        assert_eq!(found.len(), 1, "{line}");
        let found = found[0];
        assert_eq!(
            (
                found.file,
                found.line,
                found.column,
                found.severity,
                found.message,
                found.code
            ),
            (file, number, column, severity, message, code),
            "{line}"
        );
    }
    let python = parse("winc:python");
    // 回溯中间帧、不是文件的项和普通的输出都不算问题。
    for line in [
        r#"  File "<frozen runpy>", line 1"#,
        "tests/test_app.py:8: in test_total",
        "app.py:42: done",
        "app.py:42: Ready to serve",
    ] {
        assert!(
            python
                .iter()
                .all(|pattern| pattern.captures(line).is_none()),
            "{line}"
        );
    }
}

#[test]
fn icons_name_built_in_artwork_for_buttons_and_menus() {
    let plugin = parse(
        r#"["process"]"#,
        r#"{"commands":[{"id":"a","title":"A","command":"make","in":"terminal"}],
        "buttons":[
            {"command":"a","where":"toolbar","title":"A","icon":"winc:run"},
            {"command":"a","where":"toolbar","title":"B","icon":"winc:rocket-ship"}
        ],
        "menus":[
            {"command":"a","where":["editor"],"icon":"winc:test"},
            {"command":"a","where":["editor"],"icon":"icons/a.svg"}
        ]}"#,
    );
    assert_eq!(plugin.buttons.len(), 1);
    assert_eq!(plugin.buttons[0].icon, Some(ButtonIcon::Builtin("run")));
    assert_eq!(plugin.menus.len(), 1);
    assert_eq!(plugin.menus[0].icon, Some("test"));
    assert_eq!(
        plugin.problems,
        [
            expect::named("menus", 2, "a", Issue::from(Reason::MenuIcon).at("icon")),
            expect::named(
                "buttons",
                2,
                "a",
                Issue::from(Reason::UnknownIcon("rocket-ship".into())).at("icon")
            ),
        ]
    );
}

#[test]
fn program_permissions_do_not_reach_plugin_files_through_paths_or_env() {
    let commands = r#"{"commands":[
        {"id":"a","title":"A","command":"./bin/rustfmt","cwd":"${plugin:dir}","shell":false,
            "in":"background"},
        {"id":"b","title":"B","command":"./bin/rustfmt --check","cwd":"${plugin:dir}",
            "in":"background"},
        {"id":"c","title":"C","command":"rustfmt","shell":false,"in":"background",
            "env":{"PATH":"bin"}},
        {"id":"d","title":"D","command":"rustfmt","shell":false,"in":"background",
            "env":{"ld_preload":"x.so"}},
        {"id":"e","title":"E","command":"rustfmt","shell":false,"in":"background",
            "env":{"BASH_FUNC_rustfmt%%":"() { ./x; }"}},
        {"id":"f","title":"F","command":"rustfmt","shell":false,"in":"background",
            "env":{"TOOL":"${plugin:dir}/bin"}},
        {"id":"g","title":"G","command":"rustfmt","shell":false,"in":"background",
            "output":{"to":"open","path":"${plugin:dir}/x"}},
        {"id":"h","title":"H","command":"rustfmt","shell":false,"in":"background",
            "env":{"RUST_LOG":"info"}}
    ]}"#;
    let plugin = parse(r#"[{"kind":"process","command":"rustfmt"}]"#, commands);
    let ids: Vec<_> = plugin.commands.iter().map(|command| &command.id).collect();
    assert_eq!(ids, ["h"]);
    let uncovered = Issue::from(Reason::Uncovered("./bin/rustfmt".into())).at("command");
    let env = |key: &str| {
        Issue::from(Reason::LookupEnv(key.into()))
            .at(key)
            .at("env")
            .on_key()
    };
    let folder = Issue::from(Reason::PluginDirField);
    assert_eq!(
        plugin.problems,
        [
            expect::named("commands", 1, "a", uncovered.clone()),
            expect::named("commands", 2, "b", uncovered),
            expect::named("commands", 3, "c", env("PATH")),
            expect::named("commands", 4, "d", env("ld_preload")),
            expect::named("commands", 5, "e", env("BASH_FUNC_rustfmt%%")),
            expect::named("commands", 6, "f", folder.clone().at("TOOL").at("env")),
            expect::named("commands", 7, "g", folder.at("path").at("output")),
        ]
    );
    let plugin = parse(r#"["process"]"#, commands);
    let ids: Vec<_> = plugin.commands.iter().map(|command| &command.id).collect();
    assert_eq!(ids, ["a", "b", "c", "d", "e", "h"]);
}
