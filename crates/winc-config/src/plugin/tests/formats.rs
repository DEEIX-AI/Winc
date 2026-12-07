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
    assert_eq!(ids, ["a", "b"]);
    assert!(!plugin.commands[0].shell);
    assert_eq!(plugin.commands[0].run.args, ["it's \"x\""]);
    let at = |reason: Reason| Issue::from(reason).at("command");
    assert_eq!(
        plugin.problems,
        [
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
        (&interpreter, "/bin/sh", args(&[file]), true),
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
            {"id":"b","title":"B","command":"sh ${plugin:dir}/run.sh","in":"terminal"}
        ]}"#,
    );
    assert_eq!(plugin.commands.len(), 1);
    assert_eq!(
        plugin.commands[0].run.cwd.as_deref(),
        Some("${plugin:dir}/work")
    );
    let issue = Issue::from(Reason::Uncovered("sh".into())).at("command");
    assert_eq!(plugin.problems, [expect::named("commands", 2, "b", issue)]);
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
