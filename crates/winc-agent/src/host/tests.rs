//! 与 Winc 清单解析器和模拟 agent 联调。
use super::*;
#[test]
fn plugin_manifest() {
    let p = winc_config::plugin::Plugin::parse(
        include_str!("../../../../plugins/winc-agents/plugin.json"),
        "0.4.0",
    )
    .unwrap();
    assert!(p.problems.is_empty(), "{:?}", p.problems);
    assert!(p.main.is_some());
    assert_eq!(p.pages.len(), 2);
}

#[test]
fn permission_is_bound_to_tab_and_request() {
    let root = std::env::temp_dir().join(crate::store::fresh_id());
    let store = Store::open(Some(root.clone()), &root).unwrap();
    let fake = crate::fake::Fake::default();
    let mut runner = Runner::new(
        store,
        Box::new(fake.launcher()),
        Timing::default(),
        ("winc", "0"),
    );
    runner.set_starts(catalog::starts(&BTreeMap::new()));
    let mut host = Host {
        runner: Some(runner),
        root: root.clone(),
        ..Host::default()
    };
    for tab in [1, 2] {
        host.handle("winc/action", &obj([("action", s("new"))]));
        let file = host
            .out
            .pop()
            .unwrap()
            .get("params")
            .unwrap()
            .get("path")
            .unwrap()
            .clone();
        host.handle(
            "winc/pageOpened",
            &obj([
                ("tab", num(tab as f64)),
                ("page", s("task")),
                ("path", file),
            ]),
        );
    }
    let key = host.tabs[&1].task.clone();
    host.handle(
        "winc/submit",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("prompt")),
            ("value", s("hello")),
        ]),
    );
    fake.ok(
        "initialize",
        r#"{"protocolVersion":1,"agentCapabilities":{}}"#,
    );
    host.refresh();
    fake.ok("session/new", r#"{"sessionId":"S"}"#);
    host.refresh();
    fake.send(r#"{"id":"A","method":"session/request_permission","params":{"sessionId":"S","toolCall":{"toolCallId":"T","title":"test"},"options":[{"kind":"reject_once","name":"No","optionId":"deny"},{"kind":"allow_once","name":"Yes","optionId":"ok"}]}}"#);
    host.refresh();
    let nodes = &host.tabs[&1].previous;
    let card = list(&nodes[1], "children").last().unwrap();
    let button = list(card, "children")
        .iter()
        .find(|node| text(node, "text") == Some("Yes"))
        .unwrap();
    let action = text(button, "id").unwrap().to_owned();
    let click = |tab| obj([("page", s("task")), ("tab", num(tab)), ("id", s(&action))]);
    host.handle("winc/click", &click(2.));
    assert!(fake.responses().is_empty());
    host.handle("winc/click", &click(1.));
    host.handle("winc/click", &click(1.));
    assert_eq!(
        fake.responses(),
        [(s("A"), Ok(crate::acp::permission(Some("ok"))))]
    );
    host.runner.as_mut().unwrap().shutdown();
    drop(host);
    let saved = Store::open(Some(root.clone()), &root)
        .unwrap()
        .load(&key)
        .unwrap();
    assert!(
        matches!(saved.timeline.entries().last(),Some(Entry::End(e)) if e.stop==crate::acp::StopReason::Interrupted)
    );
    std::fs::remove_dir_all(root).unwrap();
}
