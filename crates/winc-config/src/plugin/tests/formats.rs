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
