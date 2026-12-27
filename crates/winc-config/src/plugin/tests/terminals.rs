//! 插件终端入口（`contributes.terminals`）的解析与校验。

use super::super::authoring::check_with;
use super::super::issue::{self, Issue, Reason};
use super::super::*;
use super::expect;

/// 用 `contributes` 的内容拼出带主进程的插件清单。
fn manifest(contributes: &str) -> String {
    format!(
        r#"{{"id":"acme.omp","name":"Omp","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],"main":{{"command":"python3 main.py"}},
        "contributes":{contributes}}}"#
    )
}

#[test]
fn command_and_dock_page_entries() {
    let text = manifest(
        r#"{
  "pages":[{"id":"chat","title":"Chat","where":"dock"}],
  "terminals":[
    {"id":"omp","title":"omp","command":"omp --acp","default":true},
    {"id":"chat","title":"Chat","page":"chat"}
  ]
}"#,
    );
    let problems = check_with(&text, "0.2.500", &|_| false, &|_| false);
    assert!(problems.is_empty(), "{problems:?}");
    let plugin = Plugin::parse(&text, "0.2.500").unwrap();
    assert_eq!(
        plugin.terminals,
        [
            Terminal {
                id: "omp".to_owned(),
                title: "omp".to_owned(),
                command: Some("omp --acp".to_owned()),
                page: None,
                default: true,
            },
            Terminal {
                id: "chat".to_owned(),
                title: "Chat".to_owned(),
                command: None,
                page: Some("chat".to_owned()),
                default: false,
            },
        ]
    );

    // 未写 `default` 时不是默认入口。
    let plugin = Plugin::parse(
        &manifest(r#"{"terminals":[{"id":"omp","title":"omp","command":"omp"}]}"#),
        "0.2.500",
    )
    .unwrap();
    assert!(!plugin.terminals[0].default);
}

#[test]
fn terminal_entries_are_validated() {
    let parse = |contributes: &str| Plugin::parse(&manifest(contributes), "0.2.500").unwrap();
    let terminal = |entry: &str| parse(&format!(r#"{{"terminals":[{entry}]}}"#));

    // `command` 与 `page` 必须二选一。
    let plugin = terminal(r#"{"id":"omp","title":"omp"}"#);
    assert!(plugin.terminals.is_empty());
    assert_eq!(
        plugin.problems,
        [expect::named(
            "terminals",
            1,
            "omp",
            Reason::NeedsOne(&["command", "page"]).into()
        )]
    );
    let plugin = terminal(r#"{"id":"omp","title":"omp","command":"omp","page":"chat"}"#);
    assert!(plugin.terminals.is_empty());
    assert_eq!(
        plugin.problems,
        [expect::named(
            "terminals",
            1,
            "omp",
            Issue::from(Reason::Exclusive("command")).at("page")
        )]
    );

    // 页面入口只能指向本插件的停靠页面。
    let plugin = terminal(r#"{"id":"omp","title":"omp","page":"chat"}"#);
    assert!(plugin.terminals.is_empty());
    assert_eq!(
        plugin.problems,
        [expect::named(
            "terminals",
            1,
            "omp",
            Issue::from(Reason::UnknownPage("chat".to_owned())).at("page")
        )]
    );
    let plugin = parse(
        r#"{"pages":[{"id":"chat","title":"Chat","where":"tab"}],
        "terminals":[{"id":"omp","title":"omp","page":"chat"}]}"#,
    );
    assert!(plugin.terminals.is_empty());
    assert_eq!(
        plugin.problems,
        [expect::named(
            "terminals",
            1,
            "omp",
            Issue::from(Reason::NotDockPage("chat".to_owned())).at("page")
        )]
    );

    // 同一插件内的入口标识不重复。
    let plugin = parse(
        r#"{"terminals":[
        {"id":"omp","title":"A","command":"omp"},
        {"id":"omp","title":"B","command":"omp"}
    ]}"#,
    );
    assert_eq!(plugin.terminals.len(), 1);
    assert_eq!(
        plugin.problems,
        [expect::named(
            "terminals",
            2,
            "omp",
            Issue::from(Reason::Duplicate(issue::quoted("omp"))).at("id")
        )]
    );

    // 超过上限的入口被丢弃。
    let entries: Vec<_> = (0..=MAX_TERMINALS)
        .map(|i| format!(r#"{{"id":"t{i}","title":"T{i}","command":"omp"}}"#))
        .collect();
    let plugin = parse(&format!(r#"{{"terminals":[{}]}}"#, entries.join(",")));
    assert_eq!(plugin.terminals.len(), MAX_TERMINALS);
    assert_eq!(
        plugin.problems,
        [expect::named(
            "terminals",
            MAX_TERMINALS + 1,
            &format!("t{MAX_TERMINALS}"),
            Reason::Limit(MAX_TERMINALS).into()
        )]
    );
}
