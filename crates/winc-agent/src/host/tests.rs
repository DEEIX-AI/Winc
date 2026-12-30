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
    assert_eq!(p.buttons.len(), 2);
    assert_eq!(
        p.buttons[0].location,
        winc_config::plugin::ButtonLocation::RightBar
    );
    assert_eq!(p.buttons[0].target.id(), "page:winc.agents.agents");
    assert_eq!(p.buttons[1].location, p.buttons[0].location);
    assert_eq!(p.buttons[1].target.id(), "main:winc.agents.new");
    assert!(
        p.keybindings
            .iter()
            .any(|key| key.key == "ctrl+alt+a" && key.target.id() == "main:winc.agents.new")
    );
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

/// 发出第一条消息后切换布局，配置项随可用宽度收纳，保留正在输入的下一条消息。
#[test]
fn conversation_layout() {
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
    let task = runner.create("claude", &root).unwrap();
    let path = runner.file(&task.id);
    let mut host = Host {
        runner: Some(runner),
        available: catalog::builtin().iter().collect(),
        ..Host::default()
    };
    let params = |id: &str, value: &str| {
        obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s(id)),
            ("value", s(value)),
        ])
    };
    host.handle(
        "winc/pageOpened",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("path", s(path.to_string_lossy())),
        ]),
    );
    assert_eq!(text(&host.tabs[&1].previous[0], "id"), Some("welcome"));
    host.handle("winc/submit", &params("prompt", "你好"));
    assert!(
        host.out
            .iter()
            .any(|v| text(v, "method") == Some("winc/setInput")
                && text(v.get("params").unwrap(), "ifValue") == Some("你好"))
    );
    fake.ok(
        "initialize",
        r#"{"protocolVersion":1,"agentCapabilities":{}}"#,
    );
    host.refresh();
    host.handle("winc/input", &params("prompt", "下一条"));
    fake.ok("session/new",r#"{"sessionId":"S","configOptions":[
        {"id":"model","category":"model","currentValue":"a","options":[{"value":"a","name":"Model A"}]},
        {"id":"effort","category":"thought_level","currentValue":"a","options":[{"value":"a","name":"Max"}]}
    ]}"#);
    host.refresh();
    fn contains(nodes: &[Json], id: &str) -> bool {
        nodes
            .iter()
            .any(|n| text(n, "id") == Some(id) || contains(list(n, "children"), id))
    }
    let has = |host: &Host, id: &str| contains(&host.tabs[&1].previous, id);
    let log = &host.tabs[&1].previous[1];
    assert_eq!(text(log, "id"), Some("log"));
    assert_eq!(log.get("maxWidth"), Some(&num(900.)));
    assert_eq!(log.get("grow"), Some(&Json::Bool(true)));
    assert_eq!(text(log, "anchor"), Some("end"));
    assert!(has(&host, "log") && has(&host, "config-0") && !has(&host, "config-1"));
    host.handle("winc/click", &params("options", ""));
    assert!(has(&host, "config-1"));
    host.handle("winc/click", &params("options", ""));
    host.handle(
        "winc/pageResized",
        &obj([("tab", num(1.)), ("page", s("task")), ("width", num(1000.))]),
    );
    assert!(has(&host, "config-1") && !has(&host, "options"));
    assert_eq!(host.tabs[&1].draft, "下一条");
    host.runner.as_mut().unwrap().shutdown();
    drop(host);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn switching_agent_keeps_the_local_conversation_as_context() {
    let (mut host, fake, root) = conversing(true, |_| {});
    fake.send(
        r#"{"method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"first answer"}}}}"#,
    );
    end_turn(&mut host, &fake);

    let key = host.tabs[&1].task.clone();
    host.handle(
        "winc/change",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("agent")),
            ("value", num(1.)),
        ]),
    );

    let task = host.runner.as_ref().unwrap().task(&key).unwrap();
    assert_eq!(task.agent, "codex");
    assert!(
        task.session.is_none(),
        "the old agent session must not be reused"
    );
    assert_eq!(task.restart_at, Some(task.timeline.entries().len()));
    assert!(shown(&host).iter().any(|node| {
        text(node, "id") == Some("agent") && node.get("value") == Some(&Json::Number(1.))
    }));

    send_text(&mut host, "follow up");
    fake.ok(
        "initialize",
        r#"{"protocolVersion":1,"agentCapabilities":{}}"#,
    );
    host.refresh();
    fake.ok("session/new", r#"{"sessionId":"C"}"#);
    host.refresh();

    let prompt = prompts(&fake).last().unwrap().clone();
    assert!(
        prompt.contains("user: hello"),
        "previous user message was lost: {prompt}"
    );
    assert!(
        prompt.contains("assistant: first answer"),
        "previous agent reply was lost: {prompt}"
    );
    assert!(prompt.contains("Current user message:\nfollow up"));
    finish(host, &root);
}

/// 页面里所有节点，按出现的顺序。
fn flat(nodes: &[Json]) -> Vec<&Json> {
    fn walk<'a>(nodes: &'a [Json], out: &mut Vec<&'a Json>) {
        for node in nodes {
            out.push(node);
            walk(list(node, "children"), out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, &mut out);
    out
}
/// 1 号标签的任务页最近一次画出的全部节点。
fn shown(host: &Host) -> Vec<&Json> {
    flat(&host.tabs[&1].previous)
}
/// 发给 Winc 的提示。
fn toasts(host: &Host) -> Vec<String> {
    host.out
        .iter()
        .filter(|m| text(m, "method") == Some("winc/notify"))
        .filter_map(|m| text(m.get("params").unwrap(), "message"))
        .map(str::to_owned)
        .collect()
}
/// `winc/activeEditorChanged` 的参数：当前标签是本插件的任务页（带标签号），或者没有页面在前台。
fn active(tab: Option<u64>) -> Json {
    match tab {
        Some(tab) => obj([
            ("plugin", s(PLUGIN)),
            ("page", s("task")),
            ("tab", num(tab as f64)),
            ("path", Json::Null),
            ("remote", Json::Null),
            ("document", Json::Null),
        ]),
        None => obj([("document", Json::Null)]),
    }
}
fn click(id: &str) -> Json {
    obj([("tab", num(1.)), ("page", s("task")), ("id", s(id))])
}
/// 建好一个带假 agent 的宿主：新建的任务开在 1 号标签，第一条消息已经发出，`initialize` 还在等
/// 应答。`before` 在任务页打开之前运行。
fn begun(zh: bool, before: impl FnOnce(&mut Host)) -> (Host, crate::fake::Fake, PathBuf) {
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
    let task = runner.create("claude", &root).unwrap();
    let file = runner.file(&task.id);
    let mut host = Host {
        runner: Some(runner),
        root: root.clone(),
        available: catalog::builtin().iter().collect(),
        zh,
        ..Host::default()
    };
    before(&mut host);
    host.handle(
        "winc/pageOpened",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("path", s(file.to_string_lossy())),
        ]),
    );
    host.handle(
        "winc/submit",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("prompt")),
            ("value", s("hello")),
        ]),
    );
    (host, fake, root)
}
/// 会话已经建立，第一条消息的应答还没有来；此前的输出已清掉。
fn conversing(zh: bool, before: impl FnOnce(&mut Host)) -> (Host, crate::fake::Fake, PathBuf) {
    let (mut host, fake, root) = begun(zh, before);
    fake.ok(
        "initialize",
        r#"{"protocolVersion":1,"agentCapabilities":{}}"#,
    );
    host.refresh();
    fake.ok("session/new", r#"{"sessionId":"S"}"#);
    host.refresh();
    host.out.clear();
    (host, fake, root)
}
fn finish(mut host: Host, root: &std::path::Path) {
    if let Some(r) = host.runner.as_mut() {
        r.shutdown();
    }
    drop(host);
    std::fs::remove_dir_all(root).unwrap();
}

/// Winc 报来的路径可以与会话文件里的写法不同（符号链接、大小写）：同一个文件要认得出来。
#[test]
fn a_task_opens_under_another_spelling_of_its_path() {
    let root = std::env::temp_dir().join(crate::store::fresh_id());
    std::fs::create_dir_all(&root).unwrap();
    #[cfg(unix)]
    let link = {
        let link = root.join("link");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        link
    };
    #[cfg(not(unix))]
    let link = root.clone();
    let store = Store::open(Some(link.join("store")), &root).unwrap();
    let fake = crate::fake::Fake::default();
    let mut runner = Runner::new(
        store,
        Box::new(fake.launcher()),
        Timing::default(),
        ("winc", "0"),
    );
    runner.set_starts(catalog::starts(&BTreeMap::new()));
    let task = runner.create("claude", &root).unwrap();
    let file = runner.file(&task.id);
    let real = winc_config::files::canonicalize(&file).unwrap();
    let mut host = Host {
        runner: Some(runner),
        root: root.clone(),
        available: catalog::builtin().iter().collect(),
        ..Host::default()
    };
    host.handle(
        "winc/pageOpened",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("path", s(real.to_string_lossy())),
        ]),
    );
    assert_eq!(
        text(&host.tabs[&1].previous[0], "id"),
        Some("welcome"),
        "{:?}",
        host.out
    );
    finish(host, &root);
}

/// `git` 报来的工作树路径解开了符号链接：Winc 打开的那一个仍要认出来并记下它的分支，路径沿用
/// Winc 的写法；不在磁盘上的工作树不列。
#[test]
fn the_opened_folder_is_found_among_the_worktrees() {
    let root = std::env::temp_dir().join(crate::store::fresh_id());
    std::fs::create_dir_all(root.join("real")).unwrap();
    std::fs::create_dir_all(root.join("other")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
    let opened = root.join(if cfg!(unix) { "link" } else { "real" });
    let tree = |path: &std::path::Path, branch: &str| git::Worktree {
        path: path.to_path_buf(),
        branch: Some(branch.to_owned()),
    };
    let places = places(
        &opened,
        vec![
            tree(&winc_config::files::canonicalize(&opened).unwrap(), "main"),
            tree(&root.join("gone"), "gone"),
            tree(&root.join("other"), "feature"),
        ],
    );
    assert_eq!(places.len(), 2);
    assert_eq!(places[0].path, opened);
    assert_eq!(places[0].branch.as_deref(), Some("main"));
    assert_eq!(places[1].branch.as_deref(), Some("feature"));
    std::fs::remove_dir_all(root).unwrap();
}

/// 任务页正在前台时，等待确认显示在页面里，不再弹提示；切到别的文档后照常提醒。
#[test]
fn attention_waits_until_the_task_tab_leaves_the_front() {
    let (mut host, fake, root) = conversing(true, |host| {
        // 进程启动时这个事件可能先于 `winc/pageOpened` 到达。
        host.handle("winc/activeEditorChanged", &active(Some(1)));
    });
    let ask = |name: &str| {
        format!(
            r#"{{"id":"{name}","method":"session/request_permission","params":{{"sessionId":"S","toolCall":{{"toolCallId":"T{name}","title":"run {name}","kind":"execute"}},"options":[{{"kind":"allow_once","name":"Yes","optionId":"ok"}}]}}}}"#
        )
    };
    fake.send(&ask("A"));
    host.refresh();
    assert!(toasts(&host).is_empty(), "{:?}", host.out);
    assert!(
        shown(&host)
            .iter()
            .any(|n| text(n, "text") == Some("运行 · run A"))
    );
    host.handle("winc/activeEditorChanged", &active(None));
    fake.send(&ask("B"));
    host.refresh();
    assert_eq!(toasts(&host), ["等待确认 · hello"]);
    finish(host, &root);
}

/// 正常结束的一轮提示「任务完成」；用户自己停下的那一轮不提示，页面里记着已取消。
#[test]
fn a_stopped_turn_is_not_announced() {
    let (mut host, fake, root) = conversing(true, |_| {});
    fake.ok("session/prompt", r#"{"stopReason":"end_turn"}"#);
    host.refresh();
    assert_eq!(toasts(&host), ["任务完成 · hello"]);
    host.handle(
        "winc/submit",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("prompt")),
            ("value", s("again")),
        ]),
    );
    assert_eq!(fake.requests("session/prompt").len(), 2);
    host.handle("winc/click", &click("stop"));
    assert_eq!(fake.notices("session/cancel").len(), 1);
    fake.ok("session/prompt", r#"{"stopReason":"cancelled"}"#);
    host.refresh();
    assert_eq!(toasts(&host), ["任务完成 · hello"]);
    let stopped = shown(&host)
        .into_iter()
        .filter_map(|n| text(n, "text"))
        .filter(|t| t.starts_with("已取消 · "))
        .count();
    assert_eq!(stopped, 1);
    finish(host, &root);
}

/// 一轮进行中显示转圈和已经过的秒数，每秒只替换状态行；结束后改成已工作的秒数。
#[test]
fn working_status_counts_seconds_without_redrawing_the_log() {
    let (mut host, fake, root) = conversing(true, |_| {});
    let label = |host: &Host| {
        shown(host)
            .into_iter()
            .find(|n| text(n, "id") == Some("working"))
            .and_then(|node| {
                list(node, "children")
                    .iter()
                    .find_map(|child| text(child, "text"))
                    .map(str::to_owned)
            })
    };
    assert_eq!(label(&host).as_deref(), Some("工作中 0 秒"));
    let key = host.tabs[&1].task.clone();
    host.runner.as_mut().unwrap().rewind_turn(&key, 10_000);
    host.out.clear();
    host.refresh();
    let sent = std::mem::take(&mut host.out);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(text(&sent[0], "method"), Some("winc/update"));
    let params = sent[0].get("params").unwrap();
    assert_eq!(text(params, "id"), Some("working"));
    let node = params.get("node").unwrap();
    assert_eq!(
        list(node, "children")
            .iter()
            .find_map(|child| text(child, "text")),
        Some("工作中 10 秒")
    );
    assert_eq!(label(&host).as_deref(), Some("工作中 10 秒"));
    host.refresh();
    assert!(host.out.is_empty(), "{:?}", host.out);
    fake.send(r#"{"method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"完成"}}}}"#);
    end_turn(&mut host, &fake);
    assert_eq!(label(&host), None);
    let nodes = shown(&host);
    assert!(
        !nodes
            .iter()
            .any(|n| text(n, "text") == Some("已工作 10 秒"))
    );
    assert!(
        nodes
            .iter()
            .any(|n| n.get("muted") == Some(&Json::Bool(true))
                && text(n, "text").is_some_and(|t| {
                    t.len() == 11 && t.as_bytes()[2] == b'/' && t.as_bytes()[8] == b':'
                })),
        "一轮结束后应当显示本地时间"
    );
    finish(host, &root);
}

/// 等批准的工具调用由它的权限卡片代表，不另列一行；卡片上的文件点得开；有了结果以后卡片收成一行。
/// 标题已经以种类开头时不重复种类。
#[test]
fn a_permission_card_stands_in_for_its_tool_row() {
    let (mut host, fake, root) = conversing(true, |_| {});
    let source = root.join("src").join("main.rs");
    fake.send(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"tool_call","toolCallId":"T","title":"修改 src/main.rs","kind":"edit","status":"pending"}}}"#);
    fake.send(&format!(
        r#"{{"id":"A","method":"session/request_permission","params":{{"sessionId":"S","toolCall":{{"toolCallId":"T","title":"修改 src/main.rs","kind":"edit","locations":[{{"path":{}}}]}},"options":[{{"kind":"reject_once","name":"No","optionId":"deny"}},{{"kind":"allow_once","name":"Yes","optionId":"ok"}}]}}}}"#,
        Json::String(source.to_string_lossy().into_owned()).compact()
    ));
    host.refresh();
    let (action, file) = {
        let nodes = shown(&host);
        assert!(
            !nodes
                .iter()
                .any(|n| text(n, "id").is_some_and(|id| id.starts_with("tool-"))),
            "等待批准的工具调用另列了一行"
        );
        let card = nodes
            .iter()
            .find(|n| n.get("selected") == Some(&Json::Bool(true)))
            .expect("权限卡片带强调色的边框");
        let inside = flat(list(card, "children"));
        let chip = inside
            .iter()
            .find(|n| text(n, "style") == Some("chip"))
            .expect("卡片上的文件是个小按钮");
        assert_eq!(text(chip, "text"), Some("src/main.rs"));
        assert_eq!(
            text(chip, "tooltip"),
            Some(source.to_string_lossy().as_ref())
        );
        let id = |wanted: &str| {
            inside
                .iter()
                .find(|n| text(n, "text") == Some(wanted))
                .and_then(|n| text(n, "id"))
                .unwrap_or_else(|| panic!("卡片上没有「{wanted}」"))
                .to_owned()
        };
        (id("Yes"), id("src/main.rs"))
    };
    let opened = source.to_string_lossy().into_owned();
    host.handle("winc/click", &click(&file));
    assert!(
        host.out
            .iter()
            .any(|m| text(m, "method") == Some("winc/openFile")
                && text(m.get("params").unwrap(), "path") == Some(opened.as_str())),
        "{:?}",
        host.out
    );
    let notice = "部分历史已省略，完整记录在会话文件中。";
    assert!(
        !shown(&host).iter().any(|n| text(n, "text") == Some(notice)),
        "由卡片代表的工具行不算省略的历史"
    );
    host.handle("winc/click", &click(&action));
    host.refresh();
    let merged_file = {
        let nodes = shown(&host);
        assert!(nodes.iter().all(|n| n.get("selected").is_none()));
        let title = |prefix: &str| {
            nodes
                .iter()
                .find(|n| text(n, "id").is_some_and(|id| id.starts_with(prefix)))
                .and_then(|n| list(n, "titles").first())
                .and_then(Json::as_str)
                .map(str::to_owned)
        };
        // 请求并进了工具行，选择写在标题后面；agent 还没有报告这次调用的结果，标着仍在等待。
        assert_eq!(title("ask-"), None);
        assert_eq!(
            title("tool-").as_deref(),
            Some("修改 src/main.rs · Yes · 等待")
        );
        assert!(!nodes.iter().any(|n| text(n, "text") == Some(notice)));
        nodes
            .iter()
            .find(|n| text(n, "style") == Some("chip") && text(n, "text") == Some("src/main.rs"))
            .and_then(|n| text(n, "id"))
            .unwrap_or_else(|| panic!("并进工具行的请求里没有文件"))
            .to_owned()
    };
    host.out.clear();
    host.handle("winc/click", &click(&merged_file));
    assert!(
        host.out
            .iter()
            .any(|m| text(m, "method") == Some("winc/openFile")
                && text(m.get("params").unwrap(), "path") == Some(opened.as_str())),
        "{:?}",
        host.out
    );
    finish(host, &root);
}

/// 早期的条目放不下时，开头说明一声；最新的留着。
#[test]
fn omitted_history_is_announced() {
    let (mut host, fake, root) = conversing(true, |_| {});
    for n in 0..130 {
        fake.send(&format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"S","update":{{"sessionUpdate":"tool_call","toolCallId":"t{n}","title":"step {n}","kind":"other","status":"completed"}}}}}}"#
        ));
    }
    host.refresh();
    let nodes = shown(&host);
    let titles: Vec<&str> = nodes
        .iter()
        .filter(|n| text(n, "type") == Some("tabs"))
        .filter_map(|n| list(n, "titles").first())
        .filter_map(Json::as_str)
        .collect();
    assert!(
        nodes
            .iter()
            .any(|n| text(n, "text") == Some("部分历史已省略，完整记录在会话文件中。")),
        "没有说明省略了历史"
    );
    assert!(titles.contains(&"工具 · step 129"), "{titles:?}");
    assert!(!titles.contains(&"工具 · step 0"), "{titles:?}");
    finish(host, &root);
}

/// 登录入口只在登录可能解决问题时出现；失败的原因按种类着色。
#[test]
fn sign_in_is_offered_only_when_it_would_help() {
    for (code, message, offered, tone, expected) in [
        (
            -32000,
            "Not logged in: run `claude login` first.",
            true,
            "warning",
            "请先登录",
        ),
        (-32603, "boom", false, "error", "需要 ACP v1"),
    ] {
        // `initialize` 就被拒绝：会话还没有建立。
        let (mut host, fake, root) = begun(true, |_| {});
        fake.err("initialize", code, message);
        host.refresh();
        assert_eq!(toasts(&host), ["任务失败 · hello"], "{message}");
        let nodes = shown(&host);
        let notice = nodes
            .iter()
            .find(|n| text(n, "tone") == Some(tone))
            .unwrap_or_else(|| panic!("没有色调为 {tone} 的说明：{message}"));
        assert_eq!(text(notice, "text"), Some(expected), "{message}");
        assert_eq!(
            nodes.iter().any(|n| text(n, "id") == Some("login")),
            offered,
            "{message}"
        );
        // 主页链接说清楚是谁的主页，不再只写 agent 的名字。
        assert!(
            nodes.iter().any(|n| text(n, "type") == Some("link")
                && text(n, "text") == Some("Claude Code 的主页")),
            "{message}"
        );
        finish(host, &root);
    }
    use crate::task::Fail;
    // agent 直接退出、只在标准错误末尾说要先登录的，同样给登录入口。
    assert!(pages::login_helps(
        Fail::Exited,
        "Error: not authenticated, please login\n"
    ));
    assert!(!pages::login_helps(Fail::Exited, "Exited(Code(101))"));
    assert!(!pages::login_helps(Fail::Program, "please login"));
}

#[test]
fn selection_is_a_draft_for_one_new_task_only() {
    let (mut h, _, root) = conversing(true, |_| {});
    let path = s(root.join("例.rs").to_string_lossy());
    let action = obj([
        ("action", s("selection")),
        ("context", obj([("path", path.clone())])),
    ]);
    h.handle("winc/action", &action);
    let id = h.out.last().unwrap().get("id").unwrap().clone();
    let mut doc = Json::parse(r#"{"text":"a🎉中\nbcd","selections":[{"start":{"line":1,"column":2},"end":{"line":2,"column":2}}]}"#).unwrap();
    if let Json::Object(fields) = &mut doc {
        fields.insert("path".into(), path);
    }
    let reply = obj([("id", id), ("result", doc)]);
    h.reply(&reply);
    let open = h.out.last().unwrap();
    assert_eq!(text(open, "method"), Some("winc/openFile"));
    let task = open.get("params").unwrap().get("path").unwrap().clone();
    let page = obj([("tab", num(2.)), ("page", s("task")), ("path", task)]);
    h.handle("winc/pageOpened", &page);
    assert_eq!(h.tabs[&2].draft, "例.rs L1–2\n~~~\n🎉中\nb\n~~~\n\n");
    assert!(
        h.runner
            .as_ref()
            .unwrap()
            .task(&h.tabs[&2].task)
            .unwrap()
            .timeline
            .entries()
            .is_empty()
    );
    assert!(h.tabs[&1].draft.is_empty());
    h.out.clear();
    h.reply(&reply);
    assert!(h.out.is_empty());
    finish(h, &root);
}

#[test]
fn mentions_complete_paths_including_spaces_and_ignore_escapes() {
    let (mut h, _, root) = conversing(true, |_| {});
    std::fs::create_dir(root.join("my src")).unwrap();
    std::fs::write(root.join("my src/例.rs"), "private contents").unwrap();
    std::fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
    std::fs::create_dir(root.join("ignored")).unwrap();
    std::fs::write(root.join("ignored/例.rs"), "skip").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("my src"), root.join("alias")).unwrap();
    for query in ["test@my", "@../", "@/", "@.git/", "@C:/", "@alias/"] {
        input(&mut h, "prompt", query);
        wait_search(&mut h);
        assert!(h.tabs[&1].mentions.is_empty(), "{query}");
    }
    input(&mut h, "prompt", "看 @my");
    wait_search(&mut h);
    assert_eq!(h.tabs[&1].mentions[0], "my src/");
    h.handle("winc/click", &click("browse-0"));
    wait_search(&mut h);
    assert_eq!(h.tabs[&1].mentions, ["my src/例.rs"]);
    h.handle("winc/click", &click("mention-0"));
    assert_eq!(h.tabs[&1].draft, r#"看 @"my src/例.rs""#);
    assert_eq!(context::reference("my src/"), "@\"my src/\"");
    assert!(!shown(&h).iter().any(|n| text(n, "id") == Some("attached")));
    input(&mut h, "prompt", "@my");
    input(&mut h, "prompt", "@例r");
    wait_search(&mut h);
    assert_eq!(h.tabs[&1].mentions, ["my src/例.rs"]);
    finish(h, &root);
}

fn edit_turn(h: &mut Host, fake: &crate::fake::Fake, old: &str, new: &str) {
    std::fs::write(h.root.join("file.rs"), new).unwrap();
    fake.send(&format!(r#"{{"method":"session/update","params":{{"sessionId":"S","update":{{"sessionUpdate":"tool_call","toolCallId":"T","kind":"edit","title":"edit","status":"completed","content":[{{"type":"diff","path":"file.rs","oldText":{},"newText":{}}}]}}}}}}"#,s(old).compact(),s(new).compact()));
    fake.ok("session/prompt", r#"{"stopReason":"end_turn"}"#);
    h.refresh();
}

fn button(h: &Host, prefix: &str) -> String {
    shown(h)
        .into_iter()
        .filter_map(|n| text(n, "id"))
        .find(|id| id.starts_with(prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
        .to_owned()
}

#[test]
fn review_merges_turns_rejects_stale_actions_and_preserves_initial_dirty_text() {
    let (mut h, fake, root) = conversing(true, |h| {
        std::fs::write(h.root.join("file.rs"), "user").unwrap()
    });
    edit_turn(&mut h, &fake, "user", "one");
    let stale = button(&h, "taskfile-accept-");
    h.handle(
        "winc/submit",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("prompt")),
            ("value", s("second")),
        ]),
    );
    edit_turn(&mut h, &fake, "one", "two");
    h.handle("winc/click", &click(&stale));
    let show = button(&h, "taskfile-diff-");
    h.handle("winc/click", &click(&show));
    let diff = h.out.last().unwrap();
    assert_eq!(text(diff, "method"), Some("winc/showDiff"));
    let params = diff.get("params").unwrap();
    assert_eq!(text(params.get("left").unwrap(), "text"), Some("user"));
    assert_eq!(text(params.get("right").unwrap(), "text"), Some("two"));
    let undo = button(&h, "taskfile-undo-");
    h.handle("winc/click", &click(&undo));
    let confirm = button(&h, "taskfile-confirm-");
    h.out.clear();
    h.handle("winc/click", &click(&confirm));
    h.handle("winc/click", &click(&confirm));
    let mut writes = h
        .out
        .iter()
        .filter(|m| text(m, "method") == Some("winc/replaceIfUnchanged"));
    let msg = writes.next().unwrap();
    assert!(writes.next().is_none());
    let params = msg.get("params").unwrap();
    assert_eq!(text(params, "expected"), Some("two"));
    assert_eq!(text(params, "text"), Some("user"));
    let id = msg.get("id").unwrap().clone();
    h.reply(&obj([("id", id), ("error", Json::Null)]));
    let accept = button(&h, "taskfile-accept-");
    h.handle("winc/click", &click(&accept));
    assert!(h.reviews[&h.tabs[&1].task].files.is_empty());
    assert_eq!(
        std::fs::read_to_string(root.join("file.rs")).unwrap(),
        "two"
    );
    finish(h, &root);
}

#[test]
fn review_refuses_new_unverified_and_subsequently_edited_files() {
    for original in [None, Some("dirty"), Some("old")] {
        let (mut h, fake, root) = conversing(true, |h| {
            if let Some(s) = original {
                std::fs::write(h.root.join("file.rs"), s).unwrap();
            }
        });
        edit_turn(&mut h, &fake, "old", "agent");
        if original == Some("old") {
            let undo = button(&h, "taskfile-undo-");
            h.handle("winc/click", &click(&undo));
            let confirm = button(&h, "taskfile-confirm-");
            std::fs::write(root.join("file.rs"), "later").unwrap();
            h.handle("winc/click", &click(&confirm));
            assert_eq!(
                std::fs::read_to_string(root.join("file.rs")).unwrap(),
                "later"
            );
        } else {
            assert!(
                !shown(&h)
                    .iter()
                    .any(|n| text(n, "id").is_some_and(|a| a.starts_with("taskfile-undo-")))
            );
        }
        assert!(
            !h.out
                .iter()
                .any(|m| text(m, "method") == Some("winc/replaceIfUnchanged"))
        );
        finish(h, &root);
    }
}

#[test]
fn usage_chip_precedes_the_active_composer_action() {
    let (mut host, fake, root) = conversing(true, |_| {});
    fake.send(r#"{"method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"usage_update","used":3000,"size":100000}}}"#);
    host.refresh();
    let check = |host: &Host, action: &str| {
        let nodes = shown(host);
        let i = nodes
            .iter()
            .position(|n| text(n, "id") == Some("usage"))
            .unwrap();
        assert_eq!(text(nodes[i], "style"), Some("chip"));
        assert_eq!(text(nodes[i], "text"), Some("3%"));
        assert_eq!(text(nodes[i + 1], "id"), Some(action));
    };
    check(&host, "stop");
    fake.ok("session/prompt", r#"{"stopReason":"end_turn"}"#);
    host.refresh();
    check(&host, "send");
    let notifications = toasts(&host).len();
    host.handle("winc/click", &click("usage"));
    let nodes = shown(&host);
    let popup = nodes
        .iter()
        .find(|n| text(n, "id") == Some("usage-popup"))
        .unwrap();
    assert_eq!(text(popup, "float"), Some("above"));
    assert!(
        nodes
            .iter()
            .any(|n| text(n, "text") == Some("3000 / 100000 tokens"))
    );
    assert!(
        nodes
            .iter()
            .any(|n| text(n, "text") == Some("97000 tokens"))
    );
    assert!(nodes.iter().any(|n| text(n, "type") == Some("progress")
        && n.get("value").and_then(Json::as_number) == Some(0.03)));
    assert_eq!(toasts(&host).len(), notifications);
    host.handle("winc/click", &click("usage-close"));
    assert!(
        !shown(&host)
            .iter()
            .any(|n| text(n, "id") == Some("usage-popup"))
    );
    host.handle("winc/click", &click("usage"));
    assert!(
        shown(&host)
            .iter()
            .any(|n| text(n, "id") == Some("usage-popup"))
    );
    host.handle(
        "winc/pageResized",
        &obj([("tab", num(1.)), ("page", s("task")), ("width", num(320.))]),
    );
    assert!(
        !shown(&host)
            .iter()
            .any(|n| matches!(text(n, "id"), Some("usage" | "usage-popup")))
    );
    host.handle(
        "winc/pageResized",
        &obj([("tab", num(1.)), ("page", s("task")), ("width", num(420.))]),
    );
    assert!(
        !shown(&host)
            .iter()
            .any(|n| text(n, "id") == Some("usage-popup"))
    );
    finish(host, &root);
}

#[test]
fn tool_output_scroll_ids_survive_streaming_updates() {
    let (mut host, fake, root) = conversing(true, |_| {});
    for id in ["first", "second"] {
        fake.send(&format!(r#"{{"method":"session/update","params":{{"sessionId":"S","update":{{"sessionUpdate":"tool_call","kind":"execute","toolCallId":"{id}","title":"Run","content":[{{"type":"content","content":{{"type":"text","text":{}}}}}]}}}}}}"#, s("output\n".repeat(56)).compact()));
    }
    host.refresh();
    let ids = |host: &Host| {
        shown(host)
            .into_iter()
            .filter(|n| count(n, "maxHeight") == Some(320))
            .map(|n| {
                text(n, "id")
                    .expect("scrollable tool output needs a stable id")
                    .to_owned()
            })
            .collect::<Vec<_>>()
    };
    let before = ids(&host);
    assert_eq!(before.len(), 2);
    assert_ne!(before[0], before[1]);
    fake.send(r#"{"method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"streaming"}}}}"#);
    host.refresh();
    assert_eq!(ids(&host), before);
    finish(host, &root);
}

/// 固定 4,000 条历史和 30 次流式刷新，用相同负载比较渲染耗时及传输量。
#[test]
fn long_conversation_stream_updates() {
    let (mut host, fake, root) = conversing(true, |_| {});
    for i in 0..4000 {
        fake.send(&format!(r#"{{"method":"session/update","params":{{"sessionId":"S","update":{{"sessionUpdate":"tool_call","toolCallId":"t{i}","title":"step {i}","kind":"other","status":"completed"}}}}}}"#));
    }
    host.refresh();
    host.out.clear();
    let start = std::time::Instant::now();
    let mut bytes = 0;
    for _ in 0..30 {
        fake.send(r#"{"method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"streaming"}}}}"#);
        host.refresh();
        bytes += host.out.drain(..).map(|m| m.compact().len()).sum::<usize>();
    }
    eprintln!(
        "4000 entries / 30 updates: {:?}, {bytes} bytes",
        start.elapsed()
    );
    assert!(
        bytes < 60_000,
        "unexpected full history redraws: {bytes} bytes"
    );
    let nodes = shown(&host);
    assert!(
        nodes
            .iter()
            .any(|n| text(n, "source") == Some("streaming".repeat(30).as_str()))
    );
    finish(host, &root);
}

fn input(h: &mut Host, id: &str, v: &str) {
    h.handle(
        "winc/input",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s(id)),
            ("value", s(v)),
        ]),
    );
}
fn wait_search(h: &mut Host) {
    for _ in 0..500 {
        h.refresh();
        if !h.tabs[&1].lookup.busy {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("path search timed out");
}

fn send_text(host: &mut Host, body: &str) {
    input(host, "prompt", body);
    host.handle("winc/click", &click("send"));
}

fn prompts(fake: &crate::fake::Fake) -> Vec<String> {
    fake.requests("session/prompt")
        .iter()
        .map(|(_, params)| text(&list(params, "prompt")[0], "text").unwrap().to_owned())
        .collect()
}

fn end_turn(host: &mut Host, fake: &crate::fake::Fake) {
    fake.ok("session/prompt", r#"{"stopReason":"end_turn"}"#);
    host.refresh();
}

#[test]
fn queue_orders_and_cancels_once_per_turn() {
    let (mut h, fake, root) = conversing(true, |_| {});
    send_text(&mut h, "one");
    send_text(&mut h, "two");
    send_text(&mut h, "three");
    let id = format!("dequeue-{}", h.tabs[&1].queue[1].0);
    h.handle("winc/click", &click(&id));
    h.handle("winc/click", &click(&id));
    assert_eq!(prompts(&fake), ["hello"]);
    end_turn(&mut h, &fake);
    h.refresh();
    assert_eq!(prompts(&fake), ["hello", "one"]);
    end_turn(&mut h, &fake);
    h.refresh();
    assert_eq!(prompts(&fake), ["hello", "one", "three"]);
    assert!(h.tabs[&1].queue.is_empty());
    finish(h, &root);
}

#[test]
fn queue_pauses_on_stop_even_if_agent_reports_success_or_failure() {
    for failure in [false, true] {
        let (mut h, fake, root) = conversing(true, |_| {});
        send_text(&mut h, "queued");
        if failure {
            fake.err("session/prompt", -32000, "failed");
            h.refresh();
        } else {
            h.handle("winc/click", &click("stop"));
            end_turn(&mut h, &fake);
        }
        h.refresh();
        assert!(h.tabs[&1].paused);
        assert_eq!(prompts(&fake), ["hello"]);
        assert_eq!(h.tabs[&1].queue.len(), 1);
        if !failure {
            h.handle("winc/click", &click("resume-queue"));
            h.handle("winc/click", &click("resume-queue"));
            assert_eq!(prompts(&fake), ["hello", "queued"]);
        }
        finish(h, &root);
    }
}

/// 点击消息下的编辑图标后，输入区上方出现提示条，主输入区换成这条消息；草稿连同引用留在
/// 状态里，发送或取消后原样回来。编辑时回车和发送按钮发出的都是修改后的消息。
#[test]
fn edit_resends_a_copy_and_keeps_current_draft_and_paths() {
    let (mut h, fake, root) = conversing(true, |_| {});
    end_turn(&mut h, &fake);
    input(&mut h, "prompt", "unsent draft");
    h.handle(
        "winc/drop",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("composer")),
            (
                "paths",
                arr(vec![s(root.join("local file").to_string_lossy())]),
            ),
        ]),
    );
    fn node<'a>(h: &'a Host, id: &str) -> &'a Json {
        shown(h)
            .into_iter()
            .find(|n| text(n, "id") == Some(id))
            .unwrap_or_else(|| panic!("缺少节点 {id}"))
    }
    let has = |h: &Host, id: &str| shown(h).iter().any(|n| text(n, "id") == Some(id));
    assert_eq!(node(&h, "prompt").get("focus"), Some(&Json::Bool(false)));
    h.handle("winc/click", &click("edit-user-0"));
    assert_eq!(h.tabs[&1].edit.as_ref().unwrap().1, "hello");
    {
        let nodes = shown(&h);
        let banner = nodes
            .iter()
            .find(|n| text(n, "id") == Some("editing"))
            .expect("输入区上方有编辑提示条");
        assert_eq!(text(banner, "style"), Some("surface"));
        let note = node(&h, "edit-note");
        assert_eq!(text(note, "type"), Some("text"));
        assert_eq!(text(note, "text"), Some("正在编辑上一条消息"));
        assert_eq!(text(note, "icon"), Some("winc:edit"));
        assert_eq!(note.get("muted"), Some(&Json::Bool(true)));
        assert_eq!(banner.get("pad"), Some(&Json::Number(4.)));
        let cancel = node(&h, "discard-edit");
        assert_eq!(text(cancel, "text"), Some("取消"));
        assert_eq!(cancel.get("subtle"), Some(&Json::Bool(true)));
        assert_eq!(cancel.get("icon"), None, "取消是文字操作，不带图标");
        let revision = node(&h, "revision");
        assert_eq!(text(revision, "value"), Some("hello"));
        assert_eq!(revision.get("multiline"), Some(&Json::Bool(true)));
        assert_eq!(revision.get("submit"), Some(&Json::String("enter".into())));
        assert_eq!(revision.get("focus"), Some(&Json::Bool(true)));
        assert_eq!(revision.get("images"), None, "编辑消息时不接收图片");
        assert!(has(&h, "send") && has(&h, "approval"));
        assert!(!has(&h, "prompt") && !has(&h, "detach-0") && !has(&h, "resend"));
        let composer = nodes
            .iter()
            .find(|n| text(n, "id") == Some("composer"))
            .unwrap();
        assert_eq!(composer.get("drop"), Some(&Json::Bool(false)));
        let order: Vec<_> = list(composer, "children")
            .iter()
            .filter_map(|n| text(n, "id"))
            .collect();
        assert_eq!(order, ["editing", "revision"]);
    }

    // 取消后草稿和引用原样回来，回到页面的草稿输入框要求一次焦点；再画一次就不要求了。
    h.handle("winc/click", &click("discard-edit"));
    assert!(h.tabs[&1].edit.is_none());
    assert_eq!(
        text(node(&h, "prompt"), "value"),
        Some(h.tabs[&1].draft.as_str())
    );
    assert_eq!(node(&h, "prompt").get("focus"), Some(&Json::Bool(true)));
    h.handle("winc/click", &click("options"));
    assert_eq!(node(&h, "prompt").get("focus"), Some(&Json::Bool(false)));
    h.handle("winc/click", &click("options"));
    assert!(has(&h, "prompt") && !has(&h, "revision"));
    assert_eq!(
        shown(&h)
            .iter()
            .find(|n| text(n, "id") == Some("composer"))
            .unwrap()
            .get("drop"),
        Some(&Json::Bool(true))
    );

    // 编辑期间再点编辑图标：正在编辑的消息不变，也不发提示。
    h.handle("winc/click", &click("edit-user-0"));
    input(&mut h, "revision", "modified");
    h.out.clear();
    h.handle("winc/click", &click("edit-user-0"));
    assert_eq!(h.tabs[&1].edit.as_ref().unwrap().1, "modified");
    assert!(toasts(&h).is_empty());
    h.handle("winc/click", &click("send"));
    assert_eq!(prompts(&fake), ["hello", "modified"]);
    assert!(h.tabs[&1].edit.is_none());
    assert_eq!(h.tabs[&1].draft, r#"unsent draft @"local file""#);
    assert_eq!(
        text(node(&h, "prompt"), "value"),
        Some(h.tabs[&1].draft.as_str())
    );
    assert_eq!(node(&h, "prompt").get("focus"), Some(&Json::Bool(true)));
    end_turn(&mut h, &fake);

    // 回车提交的也是修改后的消息。
    h.handle("winc/click", &click("edit-user-0"));
    h.handle(
        "winc/submit",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("revision")),
            ("value", s("by enter")),
        ]),
    );
    assert_eq!(prompts(&fake), ["hello", "modified", "by enter"]);
    end_turn(&mut h, &fake);
    h.handle("winc/click", &click("send"));
    assert_eq!(
        prompts(&fake).last().unwrap(),
        "unsent draft @\"local file\""
    );
    assert!(h.runner.as_ref().unwrap().draft(&h.tabs[&1].task).is_none());
    finish(h, &root);
}

/// 英文界面下提示条用英文；编辑的不是最后一条消息时，说明随之变化。
#[test]
fn edit_banner_names_the_message_being_edited() {
    let (mut h, fake, root) = conversing(false, |_| {});
    end_turn(&mut h, &fake);
    send_text(&mut h, "second");
    end_turn(&mut h, &fake);
    let note = |h: &Host| {
        shown(h)
            .into_iter()
            .find(|n| text(n, "id") == Some("edit-note"))
            .and_then(|n| text(n, "text").map(str::to_owned))
    };
    h.handle("winc/click", &click("edit-user-0"));
    assert_eq!(note(&h).as_deref(), Some("Editing an earlier message"));
    h.handle("winc/click", &click("discard-edit"));
    h.handle("winc/click", &click("edit-user-2"));
    assert_eq!(h.tabs[&1].edit.as_ref().unwrap().1, "second");
    assert_eq!(note(&h).as_deref(), Some("Editing your last message"));
    let cancel = shown(&h)
        .into_iter()
        .find(|n| text(n, "id") == Some("discard-edit"))
        .unwrap();
    assert_eq!(text(cancel, "text"), Some("Cancel"));
    finish(h, &root);
}

#[test]
fn drafts_reopen_by_project_and_task_without_auto_sending() {
    let (mut h, _, root) = conversing(true, |_| {});
    let id = h.tabs[&1].task.clone();
    send_text(&mut h, "manual resume");
    input(&mut h, "prompt", "草稿");
    h.handle(
        "winc/drop",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("composer")),
            ("paths", arr(vec![s(root.join("src").to_string_lossy())])),
        ]),
    );
    h.handle("winc/pageClosed", &click(""));
    h.runner.as_mut().unwrap().shutdown();
    drop(h);
    let other = Store::open(Some(root.clone()), &root.join("other")).unwrap();
    assert!(other.read_draft(&id).is_none());
    let store = Store::open(Some(root.clone()), &root).unwrap();
    let path = store.file(&id);
    let fake = crate::fake::Fake::default();
    let mut r = Runner::new(
        store,
        Box::new(fake.launcher()),
        Timing::default(),
        ("winc", "0"),
    );
    r.set_starts(catalog::starts(&BTreeMap::new()));
    let second = r.create("claude", &root).unwrap();
    assert!(r.draft(&second.id).is_none());
    let mut h = Host {
        runner: Some(r),
        root: root.clone(),
        ..Default::default()
    };
    h.handle(
        "winc/pageOpened",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("path", s(path.to_string_lossy())),
        ]),
    );
    h.refresh();
    let tab = &h.tabs[&1];
    assert_eq!(tab.draft, r#"草稿 @"src""#);
    assert!(tab.paused);
    assert_eq!(tab.queue[0].1, "manual resume");
    assert!(fake.launches().is_empty());
    finish(h, &root);
}

/// 顶部一行里各个节点的标识；没有标识的文字记为空串。
fn header(h: &Host) -> Vec<String> {
    header_of(h, 1)
}
fn header_of(h: &Host, tab: u64) -> Vec<String> {
    let nodes = flat(&h.tabs[&tab].previous);
    let top = nodes
        .iter()
        .find(|n| text(n, "id") == Some("header"))
        .expect("顶部一行");
    let row = &list(top, "children")[0];
    list(row, "children")
        .iter()
        .map(|n| text(n, "id").unwrap_or_default().to_owned())
        .collect()
}
/// 还没有消息的任务页里，输入区下面那一行的节点标识。
fn footer_of(h: &Host, tab: u64) -> Vec<String> {
    let nodes = flat(&h.tabs[&tab].previous);
    let welcome = nodes
        .iter()
        .find(|n| text(n, "id") == Some("welcome"))
        .expect("新任务的页面");
    let footer = &list(welcome, "children")[2];
    let row = &list(footer, "children")[0];
    list(row, "children")
        .iter()
        .map(|n| text(n, "id").unwrap_or_default().to_owned())
        .collect()
}
/// 标题下面那条删除确认里的节点标识，没有确认条时为空。
fn strip(h: &Host) -> Vec<String> {
    strip_of(h, 1)
}
fn strip_of(h: &Host, tab: u64) -> Vec<String> {
    let nodes = flat(&h.tabs[&tab].previous);
    let Some(banner) = nodes.iter().find(|n| text(n, "id") == Some("deleting")) else {
        return Vec::new();
    };
    let row = &list(banner, "children")[0];
    list(row, "children")
        .iter()
        .map(|n| text(n, "id").unwrap_or_default().to_owned())
        .collect()
}
/// Winc 报来任务页上焦点离开了名称输入框。
fn blurred() -> Json {
    obj([("tab", num(1.)), ("page", s("task")), ("id", Json::Null)])
}
/// 名称输入框提交的文字。
fn renamed(value: &str) -> Json {
    obj([
        ("tab", num(1.)),
        ("page", s("task")),
        ("id", s("rename")),
        ("value", s(value)),
    ])
}

/// 标题旁的名称和两个图标：点名称进入改名，回车或失焦保存，Esc 放弃，名称无效时不保存。
/// 归档和删除是名称后面的图标，删除要点两次，只移除会话文件和草稿。运行中或被另一窗口占用时
/// 名称只读，不显示图标。
#[test]
fn title_actions_rename_archive_and_confirm_delete_only_with_ownership() {
    let (mut h, fake, root) = conversing(true, |_| {});
    let key = h.tabs[&1].task.clone();
    let file = h.runner.as_ref().unwrap().file(&key);
    let source = root.join("keep.txt");
    std::fs::write(&source, "original").unwrap();
    // 还在等应答：只有智能体名和只读的名称，没有图标。
    h.handle("winc/click", &click("rename"));
    assert!(h.tabs[&1].rename.is_none());
    assert_eq!(header(&h), ["", ""]);
    // 另一窗口占着这个任务：那里也是只读，删不掉。
    let store = Store::open(Some(root.clone()), &root).unwrap();
    let mut other = Runner::new(
        store.clone(),
        Box::new(fake.launcher()),
        Timing::default(),
        ("winc", "0"),
    );
    assert!(other.open(&key));
    assert!(other.manage(&key, crate::engine::Change::Delete).is_err());
    let mut viewer = Host {
        runner: Some(other),
        root: root.clone(),
        ..Host::default()
    };
    viewer.handle(
        "winc/pageOpened",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("path", s(file.to_string_lossy())),
        ]),
    );
    assert_eq!(header(&viewer), ["", ""]);
    viewer.handle("winc/click", &click("rename"));
    viewer.handle("winc/click", &click("delete-confirm"));
    assert!(viewer.tabs[&1].rename.is_none() && file.exists());
    viewer.runner.as_mut().unwrap().shutdown();
    drop(viewer);

    // 一轮结束时的“任务完成”提示与这里无关。
    end_turn(&mut h, &fake);
    h.out.clear();
    assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
    let nodes = shown(&h);
    let node = |id: &str| {
        nodes
            .iter()
            .find(|n| text(n, "id") == Some(id))
            .unwrap_or_else(|| panic!("缺少 {id}"))
    };
    // 名称是文字样的按钮，悬停提示“重命名”；后面是带提示的归档和删除图标。
    let title = node("rename");
    assert_eq!(text(title, "type"), Some("button"));
    assert_eq!(text(title, "text"), Some("hello"));
    assert_eq!(text(title, "tooltip"), Some("重命名"));
    assert_eq!(title.get("subtle"), Some(&Json::Bool(true)));
    assert_eq!(title.get("shrink"), Some(&Json::Bool(true)));
    assert_eq!(text(title, "icon"), None);
    for (id, icon, tip) in [
        ("archive", "winc:archive", "归档"),
        ("delete", "winc:delete", "删除"),
    ] {
        let button = node(id);
        assert_eq!(text(button, "icon"), Some(icon));
        assert_eq!(text(button, "text"), Some(tip));
        assert_eq!(button.get("compact"), Some(&Json::Bool(true)));
        assert_eq!(button.get("subtle"), Some(&Json::Bool(true)));
    }
    assert!(
        nodes
            .iter()
            .all(|n| text(n, "id") != Some("manage") && text(n, "id") != Some("rename-save")),
        "不再有“管理”菜单"
    );

    // 点名称：换成带着当前名称的输入框，一出现就有焦点，Esc 交给插件；图标还在。
    h.handle("winc/click", &click("rename"));
    assert_eq!(h.tabs[&1].rename.as_deref(), Some("hello"));
    assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
    let nodes = shown(&h);
    let field = nodes
        .iter()
        .find(|n| text(n, "id") == Some("rename"))
        .unwrap();
    assert_eq!(text(field, "type"), Some("input"));
    assert_eq!(text(field, "value"), Some("hello"));
    assert_eq!(field.get("focus"), Some(&Json::Bool(true)));
    assert_eq!(list(field, "keys"), [s("escape")]);
    // 失焦保存：前后空白去掉。
    input(&mut h, "rename", "  本地任务  ");
    h.handle("winc/focused", &blurred());
    assert!(h.tabs[&1].rename.is_none());
    assert_eq!(store.load(&key).unwrap().title(), Some("本地任务"));
    assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
    // 回车保存。
    h.handle("winc/click", &click("rename"));
    h.handle("winc/submit", &renamed("回车命名"));
    assert!(h.tabs[&1].rename.is_none());
    assert_eq!(store.load(&key).unwrap().title(), Some("回车命名"));
    // Esc 放弃修改。
    h.handle("winc/click", &click("rename"));
    input(&mut h, "rename", "不保存");
    h.handle(
        "winc/key",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("rename")),
            ("key", s("escape")),
        ]),
    );
    assert!(h.tabs[&1].rename.is_none());
    assert_eq!(store.load(&key).unwrap().title(), Some("回车命名"));
    assert!(toasts(&h).is_empty(), "{:?}", toasts(&h));
    // 改名到一半关掉标签：名称照样存下来。
    h.handle("winc/click", &click("rename"));
    input(&mut h, "rename", "关标签前");
    h.handle("winc/pageClosed", &click(""));
    assert!(h.tabs.is_empty());
    assert_eq!(store.load(&key).unwrap().title(), Some("关标签前"));
    h.handle(
        "winc/pageOpened",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("path", s(file.to_string_lossy())),
        ]),
    );
    assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
    // 名称无效：回车后留在改名状态接着改，失焦时保留原来的名称。
    h.handle("winc/click", &click("rename"));
    h.handle("winc/submit", &renamed("   "));
    assert_eq!(h.tabs[&1].rename.as_deref(), Some("   "));
    assert_eq!(toasts(&h), ["名称不能为空，没有保存"]);
    h.out.clear();
    h.handle("winc/focused", &blurred());
    assert!(h.tabs[&1].rename.is_none());
    assert_eq!(toasts(&h), ["名称不能为空，没有保存"]);
    h.out.clear();
    assert_eq!(store.load(&key).unwrap().title(), Some("关标签前"));
    h.handle("winc/click", &click("rename"));
    h.handle("winc/submit", &renamed(&"长".repeat(121)));
    assert_eq!(toasts(&h), ["名称最多 120 个字符，没有保存"]);
    h.out.clear();
    assert!(h.tabs[&1].rename.is_some());
    // 点输入框以外的按钮也先保存：归档图标。
    input(&mut h, "rename", "点别处保存");
    h.handle("winc/click", &click("archive"));
    assert!(h.tabs[&1].rename.is_none());
    assert_eq!(store.load(&key).unwrap().title(), Some("点别处保存"));
    assert!(store.load(&key).unwrap().archived);
    for archived in [false, true] {
        h.handle("winc/click", &click("archive"));
        assert_eq!(store.load(&key).unwrap().archived, archived);
        // 侧栏按新名称搜得到任务，归档任务和活动任务同时显示。
        h.panel = Some(2);
        h.search = "点别处保存".into();
        h.panel();
        let listed = h.out.last().unwrap().compact().contains(&key);
        assert!(listed);
        if archived {
            // 归档后图标变成恢复，名称照样能改。
            h.handle("winc/click", &click("send"));
            assert_eq!(prompts(&fake), ["hello"]);
            let nodes = shown(&h);
            let restore = nodes
                .iter()
                .find(|n| text(n, "id") == Some("archive"))
                .unwrap();
            assert_eq!(text(restore, "icon"), Some("winc:unarchive"));
            assert_eq!(text(restore, "text"), Some("恢复任务"));
            h.handle("winc/click", &click("rename"));
            h.handle("winc/submit", &renamed("归档里改名"));
            assert_eq!(store.load(&key).unwrap().title(), Some("归档里改名"));
        }
    }
    // 删除要点两次；没点过删除时“确认”不生效。
    assert!(strip(&h).is_empty());
    h.handle("winc/click", &click("delete-confirm"));
    assert!(file.exists());
    h.handle("winc/click", &click("delete"));
    // 标题那一行不变，下面多一条确认。
    assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
    assert_eq!(
        strip(&h),
        ["delete-note", "", "delete-cancel", "delete-confirm"]
    );
    let nodes = shown(&h);
    let banner = nodes
        .iter()
        .find(|n| text(n, "id") == Some("deleting"))
        .unwrap();
    assert_eq!(text(banner, "style"), Some("surface"));
    assert_eq!(banner.get("pad"), Some(&num(4.)));
    let note = nodes
        .iter()
        .find(|n| text(n, "id") == Some("delete-note"))
        .unwrap();
    assert_eq!(text(note, "icon"), Some("winc:delete"));
    assert_eq!(note.get("muted"), Some(&Json::Bool(true)));
    h.handle("winc/click", &click("delete-cancel"));
    assert!(file.exists());
    assert!(strip(&h).is_empty());
    assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
    h.handle("winc/click", &click("delete"));
    h.handle("winc/click", &click("delete-confirm"));
    assert!(!file.exists() && store.read_draft(&key).is_none());
    assert_eq!(std::fs::read_to_string(source).unwrap(), "original");
    assert!(h.runner.as_ref().unwrap().task(&key).is_none());
    finish(h, &root);
}

/// 还有待发消息时名称可以改，归档和删除的图标不显示；队列清空后回来。
#[test]
fn queued_messages_hide_archive_and_delete_until_the_queue_is_empty() {
    let (mut h, fake, root) = conversing(true, |_| {});
    send_text(&mut h, "queued");
    // 停止后队列暂停：任务空闲，但还有一条没发。
    h.handle("winc/click", &click("stop"));
    end_turn(&mut h, &fake);
    let key = h.tabs[&1].task.clone();
    assert!(h.tabs[&1].paused && h.tabs[&1].queue.len() == 1);
    assert!(
        h.runner
            .as_ref()
            .unwrap()
            .task(&key)
            .is_some_and(|task| task.turn.is_none())
    );
    assert_eq!(header(&h), ["", "rename"]);
    h.handle("winc/click", &click("archive"));
    h.handle("winc/click", &click("delete"));
    assert!(
        h.runner
            .as_ref()
            .unwrap()
            .task(&key)
            .is_some_and(|task| !task.archived)
    );
    assert!(h.tabs[&1].rename.is_none() && !h.tabs[&1].confirm_delete);
    h.handle("winc/click", &click("rename"));
    h.handle("winc/submit", &renamed("排队中改名"));
    assert_eq!(header(&h), ["", "rename"]);
    assert!(
        h.runner
            .as_ref()
            .unwrap()
            .task(&key)
            .unwrap()
            .title()
            .is_some_and(|title| title == "排队中改名")
    );
    let queued = format!("dequeue-{}", h.tabs[&1].queue[0].0);
    h.handle("winc/click", &click(&queued));
    assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
    finish(h, &root);
}

/// 还没有消息的新任务：名称和两个图标在输入区下面那一行的右边，左边是工作目录和分支。
/// 空名称进入改名时输入框是空的，起名后标签标题跟着变。
#[test]
fn a_new_task_can_be_named_before_its_first_message() {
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
    let task = runner.create("claude", &root).unwrap();
    let path = runner.file(&task.id);
    let mut host = Host {
        runner: Some(runner),
        root: root.clone(),
        available: catalog::builtin().iter().collect(),
        zh: true,
        ..Host::default()
    };
    // 打开的工作目录在 dev 分支上：输入区下面能选分支。
    host.places = places(&root, std::iter::empty());
    host.places[0].branch = Some("dev".into());
    host.handle(
        "winc/pageOpened",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("path", s(path.to_string_lossy())),
        ]),
    );
    let footer = |host: &Host| -> Vec<Json> {
        let welcome = &host.tabs[&1].previous[0];
        assert_eq!(text(welcome, "id"), Some("welcome"));
        let footer = &list(welcome, "children")[2];
        list(&list(footer, "children")[0], "children").to_vec()
    };
    let ids = |host: &Host| {
        footer(host)
            .iter()
            .map(|n| text(n, "id").unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&host), ["", "place", "", "rename", "archive", "delete"]);
    assert_eq!(text(&footer(&host)[3], "text"), Some("新任务"));
    host.out.clear();
    host.handle("winc/click", &click("rename"));
    let field = footer(&host)[3].clone();
    assert_eq!(text(&field, "type"), Some("input"));
    assert_eq!(text(&field, "value"), Some(""));
    assert_eq!(text(&field, "placeholder"), Some("任务名称"));
    // 没有改名就离开：不保存，也不提示。
    host.handle("winc/focused", &blurred());
    assert!(host.tabs[&1].rename.is_none() && toasts(&host).is_empty());
    host.handle("winc/click", &click("rename"));
    host.handle("winc/submit", &renamed("先起名"));
    assert!(
        host.out
            .iter()
            .any(|m| text(m, "method") == Some("winc/setTitle")
                && text(m.get("params").unwrap(), "title") == Some("先起名"))
    );
    host.handle("winc/click", &click("delete"));
    // 名称那一行不变，输入区下面多一条确认。
    assert_eq!(ids(&host), ["", "place", "", "rename", "archive", "delete"]);
    assert_eq!(
        strip(&host),
        ["delete-note", "", "delete-cancel", "delete-confirm"]
    );
    assert!(
        footer(&host)
            .iter()
            .any(|n| text(n, "text") == Some("先起名"))
    );
    if let Some(r) = host.runner.as_mut() {
        r.shutdown();
    }
    drop(host);
    std::fs::remove_dir_all(root).unwrap();
}

/// 标题在各档宽度下都是一行：智能体名、名称和两个图标。设置 `WINC_AGENT_FIXTURES` 时导出页面，
/// 供编辑器的离屏布局测试使用。
#[test]
fn title_states_for_wide_and_narrow_windows() {
    let (mut h, fake, root) = conversing(true, |_| {});
    end_turn(&mut h, &fake);
    h.out.clear();
    // 打开的工作目录在 dev 分支上。
    h.places = places(&root, std::iter::empty());
    h.places[0].branch = Some("dev".into());
    h.handle("winc/click", &click("rename"));
    h.handle(
        "winc/submit",
        &renamed("修复登录后偶尔回到登录页的问题，并补上回归测试"),
    );
    let export = |h: &Host, name: &str, width: u64| {
        if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
            std::fs::write(
                PathBuf::from(dir).join(format!("{name}-{width}.json")),
                arr(h.tabs[&1].previous.clone()).compact(),
            )
            .unwrap();
        }
    };
    let widths = [310, 390, 480, 940];
    for width in widths {
        h.handle(
            "winc/pageResized",
            &obj([
                ("tab", num(1.)),
                ("page", s("task")),
                ("width", num(width as f64)),
            ]),
        );
        // 名称再长也和两个图标在同一行里。
        assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
        export(&h, "title", width);
        // 对话记录只有一条消息和它那一轮的结束（第 1 条）。
        h.handle("winc/click", &click("regenerate-1"));
        export(&h, "history", width);
        h.handle("winc/click", &click("history-cancel"));
        // 从自己的消息下面重跑：弹层贴着那一行右侧的按钮。
        h.handle("winc/click", &click("user-rerun-0"));
        export(&h, "rerun", width);
        h.handle("winc/click", &click("history-cancel"));
    }
    // 复制之后：复制按钮换成绿色对勾。
    h.handle("winc/click", &click("copy-user-0"));
    for width in [widths[0], widths[3]] {
        h.handle(
            "winc/pageResized",
            &obj([
                ("tab", num(1.)),
                ("page", s("task")),
                ("width", num(width as f64)),
            ]),
        );
        export(&h, "copied", width);
    }
    h.tabs.get_mut(&1).unwrap().copied.as_mut().unwrap().until = std::time::Instant::now();
    h.refresh();
    h.out.clear();
    // 改名：名称换成输入框。
    h.handle("winc/click", &click("rename"));
    for width in [widths[0], widths[3]] {
        h.handle(
            "winc/pageResized",
            &obj([
                ("tab", num(1.)),
                ("page", s("task")),
                ("width", num(width as f64)),
            ]),
        );
        assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
        export(&h, "rename", width);
    }
    h.handle(
        "winc/key",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("rename")),
            ("key", s("escape")),
        ]),
    );
    assert!(h.tabs[&1].rename.is_none());
    // 确认删除：名称那一行不变，下面多一条确认。
    h.handle("winc/click", &click("delete"));
    for width in [widths[0], widths[3]] {
        h.handle(
            "winc/pageResized",
            &obj([
                ("tab", num(1.)),
                ("page", s("task")),
                ("width", num(width as f64)),
            ]),
        );
        assert_eq!(header(&h), ["", "rename", "archive", "delete"]);
        assert_eq!(
            strip(&h),
            ["delete-note", "", "delete-cancel", "delete-confirm"]
        );
        export(&h, "delete", width);
    }
    h.handle("winc/click", &click("delete-cancel"));
    // 归档后同一个位置是恢复图标。
    h.handle("winc/click", &click("archive"));
    assert_eq!(
        shown(&h)
            .iter()
            .find(|n| text(n, "id") == Some("archive"))
            .and_then(|n| text(n, "icon")),
        Some("winc:unarchive")
    );
    export(&h, "archived", widths[3]);
    h.handle("winc/click", &click("archive"));
    // 还没有消息的新任务：名称那一行在输入区下面，左边是工作目录和分支。
    let second = h.runner.as_mut().unwrap().create("claude", &root).unwrap();
    let path = h.runner.as_ref().unwrap().file(&second.id);
    h.handle(
        "winc/pageOpened",
        &obj([
            ("tab", num(2.)),
            ("page", s("task")),
            ("path", s(path.to_string_lossy())),
        ]),
    );
    let export_welcome = |h: &Host, name: &str, width: u64| {
        if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
            std::fs::write(
                PathBuf::from(dir).join(format!("{name}-{width}.json")),
                arr(h.tabs[&2].previous.clone()).compact(),
            )
            .unwrap();
        }
    };
    for width in [widths[0], widths[3]] {
        h.handle(
            "winc/pageResized",
            &obj([
                ("tab", num(2.)),
                ("page", s("task")),
                ("width", num(width as f64)),
            ]),
        );
        assert_eq!(
            footer_of(&h, 2),
            ["", "place", "", "rename", "archive", "delete"]
        );
        export_welcome(&h, "welcome", width);
    }
    h.handle(
        "winc/click",
        &obj([("tab", num(2.)), ("page", s("task")), ("id", s("delete"))]),
    );
    assert_eq!(
        strip_of(&h, 2),
        ["delete-note", "", "delete-cancel", "delete-confirm"]
    );
    export_welcome(&h, "welcome-delete", widths[3]);
    finish(h, &root);
}

#[test]
fn composer_states_for_wide_and_narrow_windows() {
    let (mut h, fake, root) = begun(true, |_| {});
    fake.ok(
        "initialize",
        r#"{"protocolVersion":1,"agentCapabilities":{}}"#,
    );
    h.refresh();
    fake.ok("session/new",r#"{"sessionId":"S","configOptions":[
        {"id":"model","category":"model","currentValue":"a","options":[{"value":"a","name":"glm-5.4[1m] (opus)"}]},
        {"id":"effort","category":"thought_level","currentValue":"a","options":[{"value":"a","name":"Default"}]},
        {"id":"mode","name":"Mode","currentValue":"a","options":[{"value":"a","name":"Agent"}]}
    ]}"#);
    h.refresh();
    assert!(!shown(&h).iter().any(|n| text(n, "id") == Some("usage")));
    fake.send(r#"{"method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"usage_update","used":38400,"size":100000}}}"#);
    fake.send(r#"{"method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"已整理相关文件，接下来可以检查测试结果。"}}}}"#);
    h.refresh();
    h.handle(
        "winc/drop",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("composer")),
            ("paths", arr(vec![s("src/host/pages.rs"), s("tests/")])),
        ]),
    );
    for action in ["stop", "send"] {
        for width in [310, 390, 480, 940] {
            h.handle(
                "winc/pageResized",
                &obj([
                    ("tab", num(1.)),
                    ("page", s("task")),
                    ("width", num(width as f64)),
                ]),
            );
            let nodes = shown(&h);
            let has = |id| nodes.iter().any(|n| text(n, "id") == Some(id));
            assert!(has(action) && !has("attached"));
            assert_eq!(
                winc_config::plugin::path_chips(&h.tabs[&1].draft).count(),
                2
            );
            assert_eq!(has("usage"), width >= 380);
            assert_eq!(has("enqueue"), action == "stop" && width >= 420);
            if let Some(usage) = nodes.iter().find(|n| text(n, "id") == Some("usage")) {
                assert_eq!(usage.get("ring").and_then(Json::as_number), Some(0.384));
            }
            if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
                std::fs::write(
                    PathBuf::from(&dir).join(format!("{action}-{width}.json")),
                    arr(h.tabs[&1].previous.clone()).compact(),
                )
                .unwrap();
                if action == "send" && width >= 380 {
                    h.handle("winc/click", &click("usage"));
                    std::fs::write(
                        PathBuf::from(dir).join(format!("usage-{width}.json")),
                        arr(h.tabs[&1].previous.clone()).compact(),
                    )
                    .unwrap();
                    h.handle("winc/click", &click("usage"));
                }
            }
        }
        if action == "stop" {
            end_turn(&mut h, &fake);
        }
    }
    // 编辑消息时的输入区：各宽度下都是提示条加这条消息，草稿的引用收起。
    h.handle("winc/click", &click("edit-user-0"));
    for width in [310, 390, 480, 940] {
        h.handle(
            "winc/pageResized",
            &obj([
                ("tab", num(1.)),
                ("page", s("task")),
                ("width", num(width as f64)),
            ]),
        );
        let nodes = shown(&h);
        let has = |id| nodes.iter().any(|n| text(n, "id") == Some(id));
        assert!(has("editing") && has("revision") && has("send"));
        assert!(!has("prompt") && !has("detach-0") && !has("attached"));
        if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
            std::fs::write(
                PathBuf::from(dir).join(format!("edit-{width}.json")),
                arr(h.tabs[&1].previous.clone()).compact(),
            )
            .unwrap();
        }
    }
    // 取消编辑后回到页面的是要求一次焦点的草稿输入框。
    h.handle("winc/click", &click("discard-edit"));
    assert_eq!(
        shown(&h)
            .iter()
            .find(|n| text(n, "id") == Some("prompt"))
            .and_then(|n| n.get("focus")),
        Some(&Json::Bool(true))
    );
    if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
        std::fs::write(
            PathBuf::from(dir).join("back-940.json"),
            arr(h.tabs[&1].previous.clone()).compact(),
        )
        .unwrap();
    }
    finish(h, &root);
}

#[test]
fn repeated_enter_and_late_completion_do_not_duplicate_messages() {
    let (mut h, fake, root) = conversing(true, |_| {});
    let submit = obj([
        ("tab", num(1.)),
        ("page", s("task")),
        ("id", s("prompt")),
        ("value", s("queued")),
    ]);
    input(&mut h, "prompt", "queued");
    h.handle("winc/submit", &submit);
    h.handle("winc/submit", &submit);
    assert_eq!(h.tabs[&1].queue.len(), 1);
    let first = fake.requests("session/prompt")[0].0;
    end_turn(&mut h, &fake);
    input(&mut h, "prompt", "queued");
    h.handle("winc/submit", &submit);
    fake.send(&format!(
        r#"{{"id":{first},"result":{{"stopReason":"end_turn"}}}}"#
    ));
    h.refresh();
    assert_eq!(prompts(&fake), ["hello", "queued"]);
    assert_eq!(h.tabs[&1].queue.len(), 1);
    end_turn(&mut h, &fake);
    assert_eq!(prompts(&fake), ["hello", "queued", "queued"]);
    finish(h, &root);
}

#[test]
fn switching_tasks_flushes_latest_text_and_keeps_references_and_queue_separate() {
    let (mut h, fake, root) = conversing(true, |_| {});
    let first = h.tabs[&1].task.clone();
    let runner = h.runner.as_mut().unwrap();
    let second = runner.create("claude", &root).unwrap();
    let path = runner.file(&second.id);
    h.handle(
        "winc/pageOpened",
        &obj([
            ("page", s("task")),
            ("tab", num(2.)),
            ("path", s(path.to_string_lossy())),
        ]),
    );
    h.handle("winc/activeEditorChanged", &active(Some(1)));
    send_text(&mut h, "排队内容");
    for body in ["新", "新草", "新草稿"] {
        input(&mut h, "prompt", body);
    }
    h.handle(
        "winc/drop",
        &obj([
            ("page", s("task")),
            ("tab", num(1.)),
            ("id", s("composer")),
            ("paths", arr(vec![s("src/first.rs")])),
        ]),
    );
    h.handle("winc/activeEditorChanged", &active(Some(2)));
    h.handle(
        "winc/input",
        &obj([
            ("page", s("task")),
            ("tab", num(2.)),
            ("id", s("prompt")),
            ("value", s("第二个任务")),
        ]),
    );
    h.handle("winc/activeEditorChanged", &active(Some(1)));
    let r = h.runner.as_ref().unwrap();
    let a = r.draft(&first).expect("flush first draft on tab change");
    let b = r
        .draft(&second.id)
        .expect("flush second draft on tab change");
    assert_eq!(text(&a, "text"), Some(r#"新草稿 @"src/first.rs""#));
    assert_eq!(list(&a, "queue"), &[s("排队内容")]);
    assert_eq!(text(&b, "text"), Some("第二个任务"));
    assert!(list(&b, "paths").is_empty() && list(&b, "queue").is_empty());
    assert_eq!(prompts(&fake), ["hello"]);
    finish(h, &root);
}

#[test]
fn search_switches_worktrees_and_sends_only_selected_paths() {
    let (mut host, fake, root) = conversing(true, |_| {});
    end_turn(&mut host, &fake);
    let other = root.join(".other-tree");
    let nested = root.join("modules/ui/src");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("WindowPanel.rs"), "old tree").unwrap();
    std::fs::write(nested.join("WindowPanel.rs"), "private contents").unwrap();
    std::fs::write(nested.join("WindowPreview.rs"), "ignored").unwrap();
    std::fs::write(nested.join(".ignore"), "WindowPreview.rs\n").unwrap();
    let t = host.tabs.get_mut(&1).unwrap();
    t.lookup.update(&other, "@wdwp");
    input(&mut host, "prompt", "检查 @wdwp");
    wait_search(&mut host);
    assert_eq!(host.tabs[&1].mentions, ["modules/ui/src/WindowPanel.rs"]);
    host.handle("winc/click", &click("mention-0"));
    let next = format!("{} @modules/ui/src", host.tabs[&1].draft);
    input(&mut host, "prompt", &next);
    wait_search(&mut host);
    assert_eq!(host.tabs[&1].mentions[0], "modules/ui/src/");
    host.handle("winc/click", &click("mention-0"));
    host.handle("winc/click", &click("send"));
    assert_eq!(
        prompts(&fake),
        [
            "hello",
            "检查 @modules/ui/src/WindowPanel.rs @modules/ui/src/"
        ]
    );
    finish(host, &root);
}

#[test]
fn paused_queue_cancellation_survives_reload_and_draft_timer_fires() {
    let (mut h, fake, root) = conversing(true, |_| {});
    let id = h.tabs[&1].task.clone();
    send_text(&mut h, "cancelled item");
    send_text(&mut h, "keep item");
    fake.err("session/prompt", -32000, "failed");
    h.refresh();
    let cancel = format!("dequeue-{}", h.tabs[&1].queue[0].0);
    h.handle("winc/click", &click(&cancel));
    input(&mut h, "prompt", "typing");
    h.tabs.get_mut(&1).unwrap().save_at = Some(std::time::Instant::now() - Duration::from_secs(1));
    h.refresh();
    let runner = h.runner.as_ref().unwrap();
    let restored = Tab::load(runner.task(&id).unwrap(), runner.draft(&id), 520);
    assert_eq!(restored.draft, "typing");
    assert_eq!(restored.queue.len(), 1);
    assert_eq!(restored.queue[0].1, "keep item");
    assert!(restored.paused);
    assert_eq!(prompts(&fake), ["hello"]);
    finish(h, &root);
}

/// 自己的消息用悬浮显现的复制和编辑图标；思考、工具调用和 MCP 调用带各自的图标；
/// 一轮结束后有复制、分叉图标和结果时间。点击复制把对应文字发给剪贴板。
#[test]
fn conversation_actions_use_icons_and_copy_reply_and_message() {
    let (mut host, fake, root) = begun(true, |_| {});
    fake.ok(
        "initialize",
        r#"{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"fork":{}}}}"#,
    );
    host.refresh();
    fake.ok("session/new", r#"{"sessionId":"S"}"#);
    host.refresh();
    host.out.clear();
    fake.send(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"先看看文件"}}}}"#);
    fake.send(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"Run tests","kind":"execute","status":"completed"}}}"#);
    fake.send(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"tool_call","toolCallId":"m1","title":"Magpie: Find tools","kind":"other","status":"completed","_meta":{"is_mcp_tool_call":true}}}}"#);
    fake.send(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"最终答案"}}}}"#);
    host.refresh();
    let nodes = shown(&host);
    let by_id = |id: &str| {
        nodes
            .iter()
            .find(|n| text(n, "id") == Some(id))
            .unwrap_or_else(|| panic!("缺少节点 {id}"))
    };
    let icon_button = |id: &str, icon: &str, label: &str| {
        let node = by_id(id);
        assert_eq!(text(node, "icon"), Some(icon), "{id}");
        assert_eq!(text(node, "text"), Some(label), "{id}");
        assert_eq!(text(node, "style"), None, "{id} 不再是文字标签");
        assert_eq!(node.get("compact"), Some(&Json::Bool(true)), "{id}");
        assert_eq!(node.get("subtle"), Some(&Json::Bool(true)), "{id}");
    };
    icon_button("copy-user-0", "winc:copy", "复制");
    icon_button("edit-user-0", "winc:edit", "编辑重发");
    let actions = nodes
        .iter()
        .find(|n| text(n, "reveal") == Some("previous"))
        .expect("自己的消息下方有悬停显现的操作行");
    let action_ids: Vec<_> = flat(list(actions, "children"))
        .iter()
        .filter_map(|n| text(n, "id"))
        .collect();
    assert!(action_ids.contains(&"copy-user-0"), "{action_ids:?}");
    assert!(action_ids.contains(&"edit-user-0"), "{action_ids:?}");
    let bubble = nodes
        .iter()
        .find(|n| text(n, "style") == Some("surface") && text(n, "align") == Some("end"))
        .expect("用户气泡");
    assert_eq!(bubble.get("hover"), Some(&Json::Bool(true)));

    let icons = |prefix: &str| {
        nodes
            .iter()
            .find(|n| text(n, "id").is_some_and(|id| id.starts_with(prefix)))
            .and_then(|n| list(n, "icons").first())
            .and_then(Json::as_str)
            .map(str::to_owned)
    };
    assert_eq!(icons("thought-").as_deref(), Some("winc:think"));
    assert_eq!(icons("tool-2").as_deref(), Some("winc:terminal"));
    assert_eq!(icons("tool-3").as_deref(), Some("winc:mcp"));

    end_turn(&mut host, &fake);
    host.refresh();
    let nodes = shown(&host);
    let end = nodes
        .iter()
        .find(|n| text(n, "id") == Some("copy-reply-5"))
        .expect("一轮结束后有复制回复");
    assert_eq!(text(end, "icon"), Some("winc:copy"));
    assert_eq!(text(end, "text"), Some("复制回复"));
    let fork = nodes
        .iter()
        .find(|n| text(n, "id") == Some("fork-reply-5"))
        .expect("最新一轮结束后有分叉");
    assert_eq!(text(fork, "icon"), Some("winc:fork"));
    assert_eq!(text(fork, "text"), Some("分叉对话"));
    assert!(
        nodes
            .iter()
            .any(|n| n.get("muted") == Some(&Json::Bool(true))
                && text(n, "text").is_some_and(|t| {
                    t.len() == 11 && t.as_bytes()[2] == b'/' && t.as_bytes()[8] == b':'
                }))
    );

    // 点复制：文字发给剪贴板，按钮换成绿色对勾、提示改为「已复制」，只替换这一个节点。
    let swapped = |host: &Host, id: &str| -> Option<Json> {
        host.out
            .iter()
            .filter(|m| text(m, "method") == Some("winc/update"))
            .map(|m| m.get("params").unwrap())
            .find(|p| text(p, "id") == Some(id))
            .map(|p| p.get("node").unwrap().clone())
    };
    let check = |node: &Json| {
        assert_eq!(text(node, "icon"), Some("winc:check"));
        assert_eq!(text(node, "tone"), Some("success"));
        assert_eq!(text(node, "text"), Some("已复制"));
        assert_eq!(node.get("compact"), Some(&Json::Bool(true)));
    };
    let copy = |node: &Json, label: &str| {
        assert_eq!(text(node, "icon"), Some("winc:copy"));
        assert_eq!(text(node, "text"), Some(label));
        assert!(node.get("tone").is_none());
    };
    host.out.clear();
    host.handle("winc/click", &click("copy-reply-5"));
    let copied = host
        .out
        .iter()
        .find(|m| text(m, "method") == Some("winc/setClipboard"))
        .unwrap();
    assert_eq!(
        text(copied.get("params").unwrap(), "text"),
        Some("最终答案")
    );
    check(&swapped(&host, "copy-reply-5").expect("换成对勾"));
    // 对勾还显示着时完整重绘不再重发对话，再点一次只写剪贴板、延长停留的时间。
    host.out.clear();
    host.render(1);
    assert!(host.out.is_empty(), "快照与页面一致：{:?}", host.out);
    assert_eq!(
        shown(&host)
            .iter()
            .find(|n| text(n, "id") == Some("copy-reply-5"))
            .and_then(|n| text(n, "icon")),
        Some("winc:check")
    );
    host.handle("winc/click", &click("copy-reply-5"));
    assert!(
        host.out
            .iter()
            .any(|m| text(m, "method") == Some("winc/setClipboard"))
    );
    assert!(swapped(&host, "copy-reply-5").is_none(), "对勾没有变");

    // 复制另一条消息：前一个按钮换回复制图标，后一个换成对勾。
    host.out.clear();
    host.handle("winc/click", &click("copy-user-0"));
    let copied = host
        .out
        .iter()
        .find(|m| text(m, "method") == Some("winc/setClipboard"))
        .unwrap();
    assert_eq!(text(copied.get("params").unwrap(), "text"), Some("hello"));
    copy(
        &swapped(&host, "copy-reply-5").expect("上一个按钮换回复制图标"),
        "复制回复",
    );
    check(&swapped(&host, "copy-user-0").expect("换成对勾"));

    // 停留够了时间就换回来，之后不再改动。
    host.tabs
        .get_mut(&1)
        .unwrap()
        .copied
        .as_mut()
        .unwrap()
        .until = std::time::Instant::now();
    host.out.clear();
    host.refresh();
    copy(
        &swapped(&host, "copy-user-0").expect("停留之后换回复制图标"),
        "复制",
    );
    assert!(swapped(&host, "copy-reply-5").is_none());
    assert!(host.tabs[&1].copied.is_none());
    host.out.clear();
    host.refresh();
    assert!(host.out.is_empty(), "{:?}", host.out);
    finish(host, &root);
}

/// 从最新一轮结束处分叉：新任务复制对话记录，经 `session/fork` 继承会话且不会重发上一条消息。
#[test]
fn fork_copies_the_conversation_and_continues_the_forked_session() {
    let (mut host, fake, root) = begun(true, |_| {});
    let hello = r#"{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"fork":{}}}}"#;
    fake.ok("initialize", hello);
    host.refresh();
    fake.ok("session/new", r#"{"sessionId":"S"}"#);
    host.refresh();
    fake.send(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"答案"}}}}"#);
    host.refresh();
    end_turn(&mut host, &fake);
    host.out.clear();
    host.handle("winc/click", &click("fork-reply-2"));
    let path = host
        .out
        .iter()
        .find(|m| text(m, "method") == Some("winc/openFile"))
        .and_then(|m| text(m.get("params").unwrap(), "path"))
        .expect("分叉后打开新任务文件")
        .to_owned();
    let new_id = Path::new(&path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap()
        .to_owned();
    let source = host.tabs[&1].task.clone();
    host.handle(
        "winc/pageOpened",
        &obj([("tab", num(2.)), ("page", s("task")), ("path", s(&path))]),
    );
    assert_eq!(fake.requests("initialize").len(), 2);
    fake.ok("initialize", hello);
    host.refresh();
    let requests = fake.requests("session/fork");
    assert_eq!(requests.len(), 1);
    assert_eq!(text(&requests[0].1, "sessionId"), Some("S"), "从源会话分叉");
    assert_eq!(
        text(&requests[0].1, "cwd"),
        Some(root.to_string_lossy().as_ref())
    );
    let runner = host.runner.as_ref().unwrap();
    assert_eq!(runner.task(&new_id).unwrap().state, State::Starting);
    fake.ok("session/fork", r#"{"sessionId":"S2"}"#);
    host.refresh();
    let runner = host.runner.as_ref().unwrap();
    let forked = runner.task(&new_id).unwrap();
    assert_eq!(forked.state, State::Ready);
    assert_eq!(forked.session.as_ref().unwrap().id, "S2");
    assert!(forked.session.as_ref().unwrap().fork);
    assert_eq!(forked.timeline.entries().len(), 3);
    assert!(matches!(
        forked.timeline.entries().last(),
        Some(Entry::End(_))
    ));
    assert_eq!(
        runner.task(&source).unwrap().session.as_ref().unwrap().id,
        "S"
    );
    assert_eq!(prompts(&fake), ["hello"], "分叉不会重发上一条消息");
    assert_eq!(host.tabs.len(), 2);
    assert!(
        flat(&host.tabs[&2].previous)
            .iter()
            .any(|n| text(n, "id") == Some("copy-reply-2"))
    );

    host.handle(
        "winc/input",
        &obj([
            ("tab", num(2.)),
            ("page", s("task")),
            ("id", s("prompt")),
            ("value", s("继续")),
        ]),
    );
    host.handle(
        "winc/click",
        &obj([("tab", num(2.)), ("page", s("task")), ("id", s("send"))]),
    );
    let prompts = fake.requests("session/prompt");
    assert_eq!(prompts.len(), 2);
    assert_eq!(text(&prompts[1].1, "sessionId"), Some("S2"));
    end_turn(&mut host, &fake);
    finish(host, &root);
}

#[test]
fn history_actions_restore_metadata_and_restart_without_discarded_turns() {
    for action in ["user-rerun-0", "regenerate-2", "user-rollback-0"] {
        let (mut h, fake, root) = conversing(true, |_| {});
        let key = h.tabs[&1].task.clone();
        h.handle("winc/click", &click(action));
        assert_eq!(fake.launches().len(), 1);
        fake.send(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old answer"}}}}"#);
        end_turn(&mut h, &fake);
        let nodes = shown(&h);
        for id in [
            "user-rerun-0",
            "regenerate-2",
            "user-rollback-0",
            "agent-meta-1",
            "edit-user-0",
            "copy-reply-2",
        ] {
            assert!(nodes.iter().any(|n| text(n, "id") == Some(id)), "{id}");
        }
        assert!(
            nodes
                .iter()
                .any(|n| text(n, "text").is_some_and(|v| v.contains(" · 你")))
        );
        assert!(
            nodes
                .iter()
                .any(|n| text(n, "text").is_some_and(|v| v.starts_with("完成 · ")))
        );
        send_text(&mut h, "later question");
        end_turn(&mut h, &fake);
        input(&mut h, "prompt", "draft");
        h.handle("winc/click", &click(action));
        h.handle("winc/click", &click("history-cancel"));
        assert_eq!(
            h.runner
                .as_ref()
                .unwrap()
                .task(&key)
                .unwrap()
                .timeline
                .entries()
                .len(),
            5
        );
        h.handle("winc/click", &click(action));
        h.handle("winc/click", &click("history-confirm"));
        assert_eq!(h.tabs[&1].draft, "draft");
        let task = h.runner.as_ref().unwrap().task(&key).unwrap();
        assert!(matches!(task.timeline.entries(), [Entry::User{text,..}] if text=="hello"));
        if action == "user-rollback-0" {
            assert!(task.turn.is_none());
            let restored = Task::load(&task.save()).unwrap();
            assert_eq!(restored.timeline.entries(), task.timeline.entries());
            assert_eq!(restored.restart_at, Some(1));
            assert_eq!(prompts(&fake), ["hello", "later question"]);
            send_text(&mut h, "new question");
        }
        fake.ok(
            "initialize",
            r#"{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}"#,
        );
        h.refresh();
        assert!(fake.requests("session/load").is_empty());
        fake.ok("session/new", r#"{"sessionId":"new"}"#);
        h.refresh();
        let sent = prompts(&fake);
        assert_eq!(sent.len(), 3);
        assert!(sent[2].contains("hello"));
        assert!(!sent[2].contains("old answer") && !sent[2].contains("later question"));
        assert_eq!(
            sent[2].contains("new question"),
            action == "user-rollback-0"
        );
        finish(h, &root);
    }
}

fn prompt_key(host: &mut Host, key: &str) {
    host.handle(
        "winc/key",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("prompt")),
            ("key", s(key)),
        ]),
    );
}

#[test]
fn path_popup_browses_one_level_and_keyboard_attaches_without_submitting() {
    let (mut h, _, root) = conversing(true, |_| {});
    std::fs::write(root.join(".ignore"), "agents/\n").unwrap();
    for dir in [
        "client", "docs", "icons", "my src", "platform", "scripts", "server", "web",
    ] {
        std::fs::create_dir(root.join(dir)).unwrap();
    }
    for file in [
        "AGENTS.md",
        "docker-compose.yml",
        "README.md",
        "my src/例.rs",
        "web/main.js",
    ] {
        std::fs::write(root.join(file), "").unwrap();
    }
    input(&mut h, "prompt", "@");
    wait_search(&mut h);
    let paths = &h.tabs[&1].mentions;
    assert_eq!(&paths[..4], ["client/", "docs/", "icons/", "my src/"]);
    assert!(!paths.iter().any(|p| p.contains("例.rs")));
    for _ in 0..3 {
        prompt_key(&mut h, "down");
    }
    let nodes = shown(&h);
    let node = |id: &str| *nodes.iter().find(|n| text(n, "id") == Some(id)).unwrap();
    assert_eq!(text(node("paths-popup"), "floatAnchor"), Some("prompt"));
    assert_eq!(text(node("paths-popup"), "float"), Some("above"));
    assert_eq!(node("mention-3").get("selected"), Some(&flag(true)));
    assert!(list(node("prompt"), "keys").contains(&s("enter")));
    if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
        let t = &h.tabs[&1];
        std::fs::write(
            PathBuf::from(&dir).join("paths.json"),
            arr(t.previous.clone()).compact(),
        )
        .unwrap();
        let task = h.runner.as_mut().unwrap().create("claude", &root).unwrap();
        h.tabs.insert(
            2,
            Tab {
                task: task.id,
                draft: t.draft.clone(),
                mentions: t.mentions.clone(),
                ..Tab::default()
            },
        );
        h.tabs.get_mut(&2).unwrap().lookup.cursor = Some(3);
        h.render(2);
        std::fs::write(
            PathBuf::from(&dir).join("new-paths.json"),
            arr(h.tabs[&2].previous.clone()).compact(),
        )
        .unwrap();
    }
    prompt_key(&mut h, "tab");
    wait_search(&mut h);
    assert_eq!(h.tabs[&1].draft, "@\"my src/");
    assert_eq!(h.tabs[&1].mentions, ["my src/例.rs"]);
    prompt_key(&mut h, "shift+tab");
    wait_search(&mut h);
    assert_eq!(h.tabs[&1].draft, "@");
    prompt_key(&mut h, "up");
    assert_eq!(
        h.tabs[&1].lookup.cursor,
        Some(h.tabs[&1].mentions.len() - 1)
    );
    prompt_key(&mut h, "down");
    prompt_key(&mut h, "enter");
    assert_eq!(h.tabs[&1].draft, r#"@"client/""#);
    assert!(h.tabs[&1].queue.is_empty());
    assert!(
        !shown(&h)
            .iter()
            .any(|n| text(n, "id") == Some("paths-popup"))
    );
    finish(h, &root);
}

#[test]
fn path_popup_cancels_pending_search_and_handles_empty_and_paged_results() {
    let (mut h, _, root) = conversing(false, |_| {});
    input(&mut h, "prompt", "literal @");
    h.handle(
        "winc/submit",
        &obj([
            ("page", s("task")),
            ("tab", num(1.)),
            ("id", s("prompt")),
            ("value", s("literal @")),
        ]),
    );
    assert!(h.tabs[&1].queue.is_empty());
    prompt_key(&mut h, "escape");
    h.refresh();
    assert_eq!(h.tabs[&1].draft, "literal @");
    assert!(h.tabs[&1].lookup.cursor.is_none());
    input(&mut h, "prompt", "@absent/");
    wait_search(&mut h);
    assert!(
        shown(&h)
            .iter()
            .any(|n| text(n, "text") == Some("No matching files or folders"))
    );
    prompt_key(&mut h, "enter");
    assert!(h.tabs[&1].queue.is_empty());
    std::fs::create_dir(root.join("src")).unwrap();
    for i in 0..=search::PAGE {
        std::fs::write(root.join(format!("src/{i:03}.rs")), "").unwrap();
    }
    input(&mut h, "prompt", "read @src/");
    wait_search(&mut h);
    h.handle("winc/click", &click("paths-next"));
    assert_eq!(h.tabs[&1].lookup.cursor, Some(search::PAGE));
    prompt_key(&mut h, "enter");
    assert_eq!(
        h.tabs[&1].draft,
        format!(r#"read @"src/{:03}.rs""#, search::PAGE)
    );
    finish(h, &root);
}

#[test]
fn inline_paths_keep_their_position_in_the_draft_and_prompt() {
    let (mut h, fake, root) = conversing(true, |_| {});
    end_turn(&mut h, &fake);
    std::fs::create_dir(root.join("docs")).unwrap();
    let path = "docs/client-update-check-2026-11-30.md";
    std::fs::write(root.join(path), "").unwrap();
    let prefix = "引用测试 @client-up";
    h.handle(
        "winc/input",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("prompt")),
            ("value", s(format!("{prefix} 继续"))),
            ("caretByte", num(prefix.len() as f64)),
        ]),
    );
    wait_search(&mut h);
    prompt_key(&mut h, "enter");
    assert_eq!(h.tabs[&1].draft, format!("引用测试 @\"{path}\" 继续"));
    assert!(!shown(&h).iter().any(|n| text(n, "id") == Some("attached")));
    if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
        std::fs::write(
            PathBuf::from(dir).join("inline.json"),
            arr(h.tabs[&1].previous.clone()).compact(),
        )
        .unwrap();
    }
    h.handle("winc/click", &click("send"));
    assert_eq!(prompts(&fake)[1], format!("引用测试 @{path} 继续"));
    finish(h, &root);
}

#[test]
fn slash_commands_follow_the_session_and_complete_before_submission() {
    let (mut h, fake, root) = conversing(true, |_| {});
    end_turn(&mut h, &fake);
    input(&mut h, "prompt", "/");
    let has = |h: &Host, id: &str| shown(h).iter().any(|n| text(n, "id") == Some(id));
    assert!(has(&h, "command-popup") && !has(&h, "command-0"));
    fake.send(r#"{"method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"compact","description":"压缩会话上下文"},{"name":"review","description":"审查更改","input":{"hint":"可选参数：文件路径"}},{"name":"invalid command"}]}}}"#);
    h.refresh();
    assert!(has(&h, "command-1") && !has(&h, "command-2"));
    prompt_key(&mut h, "down");
    if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
        std::fs::write(
            PathBuf::from(dir).join("commands.json"),
            arr(h.tabs[&1].previous.clone()).compact(),
        )
        .unwrap();
    }
    prompt_key(&mut h, "enter");
    assert_eq!(h.tabs[&1].draft, "/review ");
    assert!(!has(&h, "command-popup"));
    assert_eq!(prompts(&fake), ["hello"]);
    let chip = |h: &Host| {
        shown(h)
            .into_iter()
            .find(|node| text(node, "id") == Some("prompt"))
            .and_then(|node| text(node, "commandChip"))
            .map(str::to_owned)
    };
    assert_eq!(chip(&h).as_deref(), Some("/review"));
    input(&mut h, "prompt", "a /review");
    assert!(!has(&h, "command-popup"));
    assert_eq!(chip(&h), None);
    input(&mut h, "prompt", r#"/review @"crates/" 继续"#);
    assert_eq!(chip(&h).as_deref(), Some("/review"));
    if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
        std::fs::write(
            PathBuf::from(dir).join("command-inline.json"),
            arr(h.tabs[&1].previous.clone()).compact(),
        )
        .unwrap();
    }
    input(&mut h, "prompt", "/review/path 参数");
    assert_eq!(chip(&h), None);
    assert!(!has(&h, "command-popup"));
    input(&mut h, "prompt", "/co");
    assert_eq!(chip(&h), None);
    assert!(has(&h, "command-0") && !has(&h, "command-1"));
    prompt_key(&mut h, "escape");
    assert_eq!(h.tabs[&1].draft, "/co");
    assert!(!has(&h, "command-popup"));
    input(&mut h, "prompt", "/rev");
    h.handle("winc/click", &click("command-0"));
    assert_eq!(h.tabs[&1].draft, "/review ");
    send_text(&mut h, "/review src");
    assert_eq!(prompts(&fake), ["hello", "/review src"]);
    finish(h, &root);
}

/// 页面节点树里直接包含标识为 `id` 的节点的那个节点。
fn parent_of<'a>(nodes: &'a [Json], id: &str) -> Option<&'a Json> {
    nodes.iter().find_map(|node| {
        if list(node, "children")
            .iter()
            .any(|child| text(child, "id") == Some(id))
        {
            return Some(node);
        }
        parent_of(list(node, "children"), id)
    })
}

/// 回滚和重跑的确认是贴着点过的那个按钮的悬浮层，不占页面顶部：点回复下面的「重新生成回复」，
/// 弹层排在那一行后面、锚在它的按钮上，前一轮和后一轮各贴各的；点自己消息下面的「从此处重新
/// 运行」或「回滚到这里」，弹层锚在那个按钮上，这一行等确认期间一直显示。取消或点到别处后收起。
#[test]
fn confirm_popover_floats_beside_the_button_that_was_clicked() {
    let (mut h, fake, root) = conversing(true, |_| {});
    let answer = |h: &mut Host, fake: &crate::fake::Fake, body: &str| {
        fake.send(&format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"S","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{body}"}}}}}}}}"#
        ));
        end_turn(h, fake);
    };
    answer(&mut h, &fake, "first answer");
    send_text(&mut h, "second question");
    answer(&mut h, &fake, "second answer");
    // 对话记录：消息 0、回复 1、结束 2、消息 3、回复 4、结束 5。
    let popover = |h: &Host, anchor: &str, action: &str, message: &str| {
        let nodes = shown(h);
        let top = nodes
            .iter()
            .find(|n| text(n, "id") == Some("header"))
            .unwrap();
        assert_eq!(list(top, "children").len(), 1, "顶部一行里没有确认");
        let popover = nodes
            .iter()
            .find(|n| text(n, "id") == Some("history-popover"))
            .unwrap_or_else(|| panic!("没有贴着 {anchor} 的确认弹层"));
        assert_eq!(text(popover, "float"), Some("auto"));
        assert_eq!(text(popover, "floatAnchor"), Some(anchor));
        assert_eq!(text(popover, "floatAlign"), Some("start"));
        let inside = flat(std::slice::from_ref(popover));
        assert_eq!(
            text(inside[1], "text"),
            Some(format!("{action} · {message}").as_str())
        );
        assert_eq!(
            text(inside[2], "text"),
            Some("将删除这条消息之后的对话。项目文件保留。")
        );
        assert_eq!(text(inside[4], "id"), Some("history-cancel"));
        assert_eq!(text(inside[4], "text"), Some("取消"));
        assert_eq!(text(inside[5], "id"), Some("history-confirm"));
        assert_eq!(text(inside[5], "text"), Some(action));
        // 弹层排在对话列表里紧跟锚定按钮所在的那一项：前端按顺序登记锚点。
        let log = nodes.iter().find(|n| text(n, "id") == Some("log")).unwrap();
        let siblings = list(log, "children");
        let at = siblings
            .iter()
            .position(|n| text(n, "id") == Some("history-popover"))
            .unwrap();
        assert!(
            flat(std::slice::from_ref(&siblings[at - 1]))
                .iter()
                .any(|n| text(n, "id") == Some(anchor)),
            "弹层紧跟在 {anchor} 所在的项后面"
        );
    };
    fn pending(h: &Host) -> Option<(usize, bool, &str)> {
        h.tabs[&1]
            .history
            .as_ref()
            .map(|p| (p.at, p.resend, p.button.as_str()))
    }
    /// 消息下面那一行操作什么时候显示：`Some` 是只在悬停时显示，`None` 是一直显示。
    fn hover_only<'a>(h: &'a Host, button: &str) -> Option<&'a str> {
        parent_of(&h.tabs[&1].previous, button).and_then(|row| text(row, "reveal"))
    }
    let gone = |h: &Host| {
        assert!(
            !shown(h)
                .iter()
                .any(|n| text(n, "id") == Some("history-popover")),
            "确认弹层还在"
        );
        assert!(h.tabs[&1].history.is_none());
    };

    // 回复下面：每一轮结束的那一行都有自己的「重新生成回复」，弹层贴着点的那一行。
    for (end, at, message) in [(2, 0, "hello"), (5, 3, "second question")] {
        let button = format!("regenerate-{end}");
        h.handle("winc/click", &click(&button));
        popover(&h, &button, "重新运行", message);
        assert_eq!(pending(&h), Some((at, true, button.as_str())));
    }
    h.handle("winc/click", &click("history-cancel"));
    gone(&h);
    // 点到别处也收起。
    h.handle("winc/click", &click("regenerate-2"));
    h.handle("winc/click", &click("options"));
    gone(&h);
    // 包括处理完不重画对话的点击，比如输入区里的上下文用量。
    h.handle("winc/click", &click("regenerate-2"));
    h.out.clear();
    h.handle("winc/click", &click("usage"));
    assert!(
        h.out
            .iter()
            .any(|m| text(m, "method") == Some("winc/update")
                && text(m.get("params").unwrap(), "id") == Some("log")),
        "重画了对话，撤掉弹层：{:?}",
        h.out
            .iter()
            .map(|m| text(m, "method").unwrap_or_default())
            .collect::<Vec<_>>()
    );
    gone(&h);
    // 自己的消息下面：弹层锚在点的那个按钮上，这一行等确认期间一直显示——指针移到弹层上
    // 之后它也不收起；别的消息下面那一行照旧悬停才显示。取消后恢复。
    for (button, action, at, resend, message) in [
        ("user-rerun-3", "重新运行", 3, true, "second question"),
        ("user-rollback-0", "回滚", 0, false, "hello"),
    ] {
        h.handle("winc/click", &click(button));
        popover(&h, button, action, message);
        assert_eq!(pending(&h), Some((at, resend, button)));
        assert_eq!(hover_only(&h, button), None, "{button} 所在的行一直显示");
        let other = if at == 0 {
            "user-rerun-3"
        } else {
            "user-rerun-0"
        };
        assert_eq!(hover_only(&h, other), Some("previous"));
        h.handle("winc/click", &click("history-cancel"));
        gone(&h);
        assert_eq!(hover_only(&h, button), Some("previous"));
    }
    // 在弹层里确认：照样重发所选的消息（截断对话后另起一个会话再发）。
    h.handle("winc/click", &click("user-rerun-0"));
    h.handle("winc/click", &click("history-confirm"));
    gone(&h);
    fake.ok(
        "initialize",
        r#"{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}"#,
    );
    h.refresh();
    fake.ok("session/new", r#"{"sessionId":"new"}"#);
    h.refresh();
    let sent = prompts(&fake);
    assert_eq!(sent, ["hello", "second question", "hello"]);
    finish(h, &root);
}

/// 长对话里的确认弹层样本，供编辑器的离屏布局测试使用：对话长到要滚动时，贴着最旧一轮和最新
/// 一轮的两种，各有中文和英文。
#[test]
fn confirm_popover_fixtures_for_a_long_conversation() {
    let export = |h: &Host, name: &str| {
        if let Some(dir) = std::env::var_os("WINC_AGENT_FIXTURES") {
            std::fs::write(
                PathBuf::from(dir).join(format!("{name}.json")),
                arr(h.tabs[&1].previous.clone()).compact(),
            )
            .unwrap();
        }
    };
    for (zh, name) in [(true, "long"), (false, "long-en")] {
        let (mut h, fake, root) = conversing(zh, |_| {});
        for turn in 0..12 {
            if turn > 0 {
                let text = match zh {
                    true => format!("第 {turn} 个问题"),
                    false => format!("Question {turn}"),
                };
                send_text(&mut h, &text);
            }
            for line in 0..8 {
                let text = match zh {
                    true => {
                        format!("第 {turn} 轮回复的第 {line} 行。这段文字用来把对话撑到需要滚动。")
                    }
                    false => format!(
                        "Line {line} of answer {turn}. This text makes the conversation long enough to scroll."
                    ),
                };
                fake.send(&format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"S","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{text}\n"}}}}}}}}"#
                ));
            }
            end_turn(&mut h, &fake);
        }
        h.handle(
            "winc/pageResized",
            &obj([("tab", num(1.)), ("page", s("task")), ("width", num(940.))]),
        );
        // 每轮三条记录：消息、回复、结束。最旧的一轮（第 2 条）和最新的一轮（第 35 条）各留一份。
        assert_eq!(
            h.runner
                .as_ref()
                .unwrap()
                .task(&h.tabs[&1].task)
                .unwrap()
                .timeline
                .entries()
                .len(),
            36
        );
        for end in [2, 35] {
            h.handle("winc/click", &click(&format!("regenerate-{end}")));
            export(&h, &format!("history-{name}-{end}"));
        }
        finish(h, &root);
    }
}
