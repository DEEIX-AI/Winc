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
    assert_eq!(p.buttons.len(), 1);
    assert_eq!(
        p.buttons[0].location,
        winc_config::plugin::ButtonLocation::TabBar
    );
    assert_eq!(p.buttons[0].target.id(), "page:winc.agents.agents");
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

/// 对话消息带有元数据、悬停操作和回复结束信息。
#[test]
fn conversation_messages_have_metadata_and_actions() {
    let (mut host, fake, root) = conversing(true, |_| {});
    fake.send(
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"好的"}}}}"#,
    );
    fake.ok("session/prompt", r#"{"stopReason":"end_turn"}"#);
    host.refresh();
    let nodes = shown(&host);
    assert!(nodes.iter().any(|node| {
        text(node, "type") == Some("text") && text(node, "text").is_some_and(|t| t.contains("你"))
    }));
    assert!(
        nodes
            .iter()
            .any(|node| text(node, "id") == Some("agent-meta-1"))
    );
    assert!(
        nodes
            .iter()
            .any(|node| text(node, "id") == Some("user-copy-0"))
    );
    assert!(
        nodes
            .iter()
            .any(|node| text(node, "id") == Some("regenerate-0"))
    );
    host.handle("winc/click", &click("user-copy-0"));
    assert!(host.out.iter().any(|message| {
        text(message, "method") == Some("winc/setClipboard")
            && text(message.get("params").unwrap(), "text") == Some("hello")
    }));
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
            .find(|n| text(n, "style") == Some("chip"))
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
    for query in ["test@my", "@../", "@/", "@.git/", "@C:/"] {
        assert!(context::candidates(&root, query).is_empty());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("my src"), root.join("alias")).unwrap();
        assert!(context::candidates(&root, "@alias/").is_empty());
    }
    h.handle(
        "winc/input",
        &obj([
            ("tab", num(1.)),
            ("page", s("task")),
            ("id", s("prompt")),
            ("value", s("看 @my")),
        ]),
    );
    assert_eq!(h.tabs[&1].mentions, ["my src/"]);
    h.handle("winc/click", &click("browse-0"));
    assert_eq!(h.tabs[&1].mentions, ["my src/例.rs"]);
    h.handle("winc/click", &click("mention-0"));
    assert_eq!(h.tabs[&1].draft, "看 @\"my src/例.rs\" ");
    assert_eq!(
        context::insert("看 @my", "my src/", false).unwrap(),
        "看 @\"my src/\" "
    );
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
    host.handle("winc/click", &click("usage"));
    assert_eq!(
        toasts(&host).last().unwrap(),
        "上下文用量 · 3000 / 100000 tokens"
    );
    host.handle(
        "winc/pageResized",
        &obj([("tab", num(1.)), ("page", s("task")), ("width", num(320.))]),
    );
    assert!(!shown(&host).iter().any(|n| text(n, "id") == Some("usage")));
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
