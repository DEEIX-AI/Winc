//! 终端归属的测试。

use super::*;
use crate::app::terminal::TermTab;

/// 终端图标只能来自当前插件。解析后的 SVG 也占用收件箱额度。
#[test]
fn terminal_icons_stay_within_the_plugin_and_count_towards_the_inbox() {
    use winc_lsp::Body;

    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("plugin");
    fs::create_dir_all(&folder).unwrap();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M0 0H16V16Z"/></svg>"#;
    fs::write(folder.join("ok.svg"), svg).unwrap();
    fs::write(root.path().join("outside.svg"), svg).unwrap();
    let icons = PageIcons::new(folder);
    let decode = |name: &str| {
        let body = format!(
            r#"{{"id":1,"method":"winc/openTerminal","params":{{"argv":["tool"],"icon":"{name}"}}}}"#
        );
        let base = size_of::<messages::Parsed>() + body.len();
        let parsed = messages::decode_with_icons(body, &Default::default(), &icons);
        let extra = parsed.bytes() - base;
        let messages::Inbound::Call { request, .. } = parsed.inbound else {
            panic!("没有解析为终端请求")
        };
        (request, extra)
    };
    let (request, extra) = decode("ok.svg");
    let Ok(Request::Terminal(TerminalRequest::Open(Open {
        icon: Some(PageIcon::Svg(icon)),
        ..
    }))) = request
    else {
        panic!("终端请求没有保留 SVG 图标")
    };
    assert!(extra >= icon.bytes());
    for invalid in ["../outside.svg", "winc:image"] {
        assert_eq!(
            decode(invalid).0,
            Err(Reason::BadParams {
                method: OPEN,
                field: "icon"
            })
        );
    }
}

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

/// 没有 `terminals` 权限的插件不能列出终端，有权限时在用户操作插件之前也不能粘贴。
#[test]
fn pasting_needs_the_permission_and_a_recent_interaction() {
    let mut app = App::for_test(Editor::default(), Config::default());
    app.plugins = Some(Box::default());
    app.code_fake_start("acme.a", "test");
    let size = app.terminal_size();
    let mut tab = crate::app::terminal::TermTab::new(1, size);
    tab.instance = 5;
    app.terminal.tabs.push(tab);
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"winc/listTerminals"}"#;
    app.code_message("acme.a", list);
    assert!(app.code_fake_sent("acme.a")[0].contains("-32010"));
    app.code_fake_grants("acme.a", &[Permission::Terminals]);
    app.code_message("acme.a", list);
    let sent = app.code_fake_sent("acme.a");
    assert!(sent[0].contains(r#""tab":5"#) && sent[0].contains(r#""active":true"#));
    let paste = r#"{"jsonrpc":"2.0","id":2,"method":"winc/pasteTerminalText","params":{"tab":5,"text":"x"}}"#;
    app.code_message("acme.a", paste);
    let refused = super::editor::no_interaction(PASTE).0.to_string();
    assert!(app.code_fake_sent("acme.a")[0].contains(&refused));
}

/// `openTerminal` 的 `autoTitle` 参数默认关闭，开启后不固定标签名，程序可用 OSC 标题更新标签。
#[test]
fn open_terminal_auto_title_leaves_label_to_the_program() {
    let icons = PageIcons::new(std::env::temp_dir());
    let parse = |extra: &str| {
        let body = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"winc/openTerminal","params":{{"argv":["codex","resume","--last"]{extra}}}}}"#
        );
        messages::decode_with_icons(body, &Default::default(), &icons).inbound
    };
    let unpack = |inbound: messages::Inbound| {
        let messages::Inbound::Call {
            request: Ok(Request::Terminal(TerminalRequest::Open(open))),
            ..
        } = inbound
        else {
            panic!("expected openTerminal request")
        };
        open
    };

    // Default: legacy behavior (pinned command line label).
    let default_open = unpack(parse(""));
    assert!(!default_open.auto_title);
    let argv = vec!["codex".to_owned(), "resume".to_owned(), "--last".to_owned()];
    assert_eq!(
        tab_label_name(default_open.title, default_open.auto_title, &argv),
        "codex resume --last"
    );

    // autoTitle = true without title: empty pinned name -> OSC title / foreground process decides.
    let auto_open = unpack(parse(r#","autoTitle":true"#));
    assert!(auto_open.auto_title);
    let pinned = tab_label_name(auto_open.title, auto_open.auto_title, &argv);
    assert_eq!(pinned, "");
    let mut tab = TermTab::new(1, Default::default());
    tab.name = pinned;
    tab.process = "codex".into();
    assert_eq!(tab.label(), "codex");
    tab.set_title("修复登录问题".into());
    assert_eq!(tab.label(), "修复登录问题");

    // Explicit non-empty title takes precedence even with autoTitle = true.
    let explicit = unpack(parse(r#","title":"My Agent","autoTitle":true"#));
    assert_eq!(
        tab_label_name(explicit.title, explicit.auto_title, &argv),
        "My Agent"
    );

    // Non-boolean autoTitle is rejected with bad params.
    let bad_body = r#"{"jsonrpc":"2.0","id":1,"method":"winc/openTerminal","params":{"argv":["codex"],"autoTitle":"yes"}}"#.to_owned();
    let bad = messages::decode_with_icons(bad_body, &Default::default(), &icons).inbound;
    assert!(matches!(
        bad,
        messages::Inbound::Call {
            request: Err(Reason::BadParams {
                field: "autoTitle",
                ..
            }),
            ..
        }
    ));
}
