//! 终端归属的测试。

use super::*;

/// 登记插件 `plugin` 的进程，它持有标识为 1、标签为 `tab` 的终端。
fn with_terminal(app: &mut App, plugin: &str, tab: u16) {
    app.code_fake_start(plugin, "test");
    let process = (app.plugins.as_mut())
        .and_then(|p| p.code.running.get_mut(plugin))
        .unwrap();
    process.terminals.last = 1;
    process.terminals.list.push(Entry {
        id: 1,
        tab: Some((tab, 1)),
        exit: None,
        waiting: Vec::new(),
    });
}

/// 插件不能读取、等待、结束或释放别的插件打开的终端，也收不到它们的退出通知；停止终端模块
/// 后，旧句柄解除绑定且不能再命中复用编号的新标签。
#[test]
fn terminals_are_reachable_only_by_their_owner() {
    let mut app = App::for_test(Editor::default(), Config::default());
    app.plugins = Some(Box::default());
    with_terminal(&mut app, "acme.a", 7);
    app.code_fake_start("acme.b", "test");
    let methods = [
        "terminalOutput",
        "waitTerminal",
        "killTerminal",
        "releaseTerminal",
    ];
    for method in methods {
        let body =
            format!(r#"{{"jsonrpc":"2.0","id":1,"method":"winc/{method}","params":{{"id":1}}}}"#);
        app.code_message("acme.b", &body);
    }
    let sent = app.code_fake_sent("acme.b");
    assert_eq!(sent.len(), methods.len());
    assert!(sent.iter().all(|body| body.contains("-32010")));
    app.code_terminal_exited(7, Some(1), Some(3), None);
    assert!(app.code_fake_sent("acme.b").is_empty());
    let sent = app.code_fake_sent("acme.a");
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("winc/terminalExited") && sent[0].contains(r#""code":3"#));

    let (id, instance) = (app.terminal.reserve_id(), app.terminal.reserve_instance());
    let process = (app.plugins.as_mut())
        .and_then(|p| p.code.running.get_mut("acme.a"))
        .unwrap();
    process.terminals.list.push(Entry {
        id: 2,
        tab: Some((id, instance)),
        exit: None,
        waiting: Vec::new(),
    });
    app.stop_terminal();
    let (new_id, new_instance) = (app.terminal.reserve_id(), app.terminal.reserve_instance());
    assert_ne!((id, instance), (new_id, new_instance));
    assert!(!app.code_owns_terminal(id, Some(instance)));
    assert!(
        app.plugins.as_ref().unwrap().code.running["acme.a"]
            .terminals
            .list[1]
            .tab
            .is_none()
    );
}

/// `winc/openTerminal` 支持缺省 `cwd`（默认本窗口工作区目录）以及启动前保存 `save`。
#[test]
fn open_terminal_supports_optional_cwd_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(dir.path()).unwrap();
    let file = root.join("package.json");
    winc_backend::fs::write(&file, b"{\"scripts\":{\"dev\":\"echo ok\"}}\n").unwrap();

    let config = Config {
        terminal_enabled: Some(true),
        ..Config::default()
    };
    let mut app = App::for_test(Editor::default(), config);
    let _log = app.attach_recording_helper(&root);
    app.plugins = Some(Box::default());
    app.editor.workspace = Some(winc_editor::Workspace::open(&root).unwrap());
    app.open_path(&file);
    app.run(winc_editor::Command::Insert(" ".into()));
    let doc_id = app.editor.active().unwrap().id;
    assert!(app.editor.document(doc_id).unwrap().is_dirty());

    let plugin = "acme.runner";
    app.code_fake_grants(
        plugin,
        &[
            Permission::AllFiles,
            Permission::Invocation {
                command: "echo".into(),
                args: Vec::new(),
            },
        ],
    );
    app.code_fake_start(plugin, "test");

    // Even with show:false, save:"file" requires a recent user interaction (-32004).
    app.code_message(
        plugin,
        r#"{"jsonrpc":"2.0","id":1,"method":"winc/openTerminal","params":{"argv":["echo","hi"],"show":false,"save":"file"}}"#,
    );
    let reply = Json::parse(&app.code_fake_sent(plugin).pop().unwrap()).unwrap();
    assert_eq!(
        reply
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(Json::as_number),
        Some(f64::from(super::super::editor::NO_INTERACTION))
    );
    assert!(app.editor.document(doc_id).unwrap().is_dirty());

    // With interaction, optional cwd defaults to workspace root and save:"file" flushes the dirty doc.
    app.code_interacted(plugin);
    app.code_message(
        plugin,
        r#"{"jsonrpc":"2.0","id":2,"method":"winc/openTerminal","params":{"argv":["echo","hi"],"title":"dev","save":"file"}}"#,
    );
    let reply = Json::parse(&app.code_fake_sent(plugin).pop().unwrap()).unwrap();
    assert_eq!(
        reply
            .get("result")
            .and_then(|r| r.get("id"))
            .and_then(Json::as_number),
        Some(1.0)
    );
    assert!(!app.editor.document(doc_id).unwrap().is_dirty());
}
