//! 交互请求通过真实管道的应用测试。

use winc_editor::Command;
use winc_syntax::{Token, TokenKind};
use winit::keyboard::NamedKey;

use super::*;
use crate::app::editor::definition::PlacesKind;
use crate::app::preview::markdown::suggest::Hit;

/// 等到语言服务器完成初始化和文档登记。
pub(super) fn ready(name: &str) -> (App, PathBuf, PathBuf) {
    let (app, dir, key, trace) = server_app(name, false);
    (attach(app, key), dir, trace)
}

/// 启动服务器，等到文档登记后把光标放在 `main` 之后。
pub(super) fn attach(mut app: App, key: ServerKey) -> App {
    app.enable_lsp(key);
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
    app.jump_to(0, 7, 0);
    paint(&mut app);
    app
}

/// 返回解析补全候选时在后台等待 0.5 秒再应答、不阻塞其他请求的服务器脚本。
///
/// 后台的应答可能与主循环的应答同时写出，各条消息加锁整条写出，消息头与正文不会交错。
pub(super) fn slow_resolve() -> String {
    let send = r#"send() {
    printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}"#;
    let locked = r#"send() {
    until mkdir "$trace.lock" 2>/dev/null; do sleep 0.01; done
    printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
    rmdir "$trace.lock"
}"#;
    assert!(SERVER.contains(send), "服务器脚本的 send 已改动");
    let reply = r#""// imported\n"}]}'"#;
    SERVER
        .replace(send, locked)
        .replace(
            "\"completionItem/resolve\"'*)\n            reply",
            "\"completionItem/resolve\"'*)\n            sleep 0.5 && reply",
        )
        .replace(reply, &format!("{reply} &"))
}

/// 推进一次停留计时和相邻的防抖请求。
pub(super) fn idle(app: &mut App) {
    let now = Instant::now();
    app.lsp_feature_tick(now);
    app.lsp_feature_tick(now + Duration::from_secs(1));
}

/// 服务器因文本刚修改（`ContentModified`）拒绝定义请求时，同一个请求再发一次并采用服务器的结果；
/// 一直拒绝时重发有限次，之后才沿用文本查找。
#[test]
fn lsp_navigation_resends_a_request_rejected_for_modified_content() {
    let definitions = |trace: &Path| {
        let methods = methods(trace);
        methods
            .iter()
            .filter(|m| *m == "textDocument/definition")
            .count()
    };
    let (mut app, dir, trace) = ready("lsp-modified-nav");
    app.jump_to(1, 4, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| app.overlays.picker.places.is_some());
    let places = app.overlays.picker.places.as_ref().unwrap();
    assert_eq!(places.kind, PlacesKind::Definitions);
    assert_eq!(definitions(&trace), 2);
    finish_server_fixture(app, dir);

    let (mut app, dir, trace) = ready("lsp-stuck-nav");
    app.jump_to(1, 4, 0);
    app.go_to_definition();
    wait_for(&mut app, |_| definitions(&trace) == 3);
    for _ in 0..20 {
        app.poll_lsp(None);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(definitions(&trace), 3, "重发的次数有限");
    assert!(app.overlays.picker.places.is_none());
    finish_server_fixture(app, dir);
}

/// 确认接受候选时立即插入，继续输入之后仍补充解析得到的附加修改。
#[test]
fn lsp_completion_inserts_before_the_resolve_response() {
    let (mut app, dir, _) = ready("lsp-completion-resolve");
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.run(Command::Insert("l".into()));
    idle(&mut app);
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    assert!(text(&app).starts_with("fn mainland("));
    // 解析的应答尚未处理时继续输入，附加修改需要映射过这次输入。
    app.run(Command::Insert("(".into()));
    idle(&mut app);
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\nfn mainland((")
    });
    finish_server_fixture(app, dir);
}

/// 确认第一次解析尚未应答时再接受一个候选，两次解析得到的附加修改都会应用。
#[test]
fn lsp_completion_applies_every_pending_resolve() {
    let (app, dir, key, _) = server_app("lsp-completion-resolves", false);
    winc_backend::testing::write_script(&key.program, &slow_resolve());
    let mut app = attach(app, key);
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.run(Command::Insert("l".into()));
    idle(&mut app);
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("main".into()));
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    paint(&mut app);
    // 第一项是 `main_other`，没有指定编辑范围，替换已输入的前缀。
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    assert!(text(&app).starts_with("fn mainland() {\n    main_otherprintln!"));
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\n// imported\nfn mainland() {\n    main_other")
    });
    finish_server_fixture(app, dir);
}

/// 返回服务器收到的 `method` 请求数。
pub(super) fn count(trace: &Path, method: &str) -> usize {
    methods(trace).iter().filter(|m| *m == method).count()
}
/// 确认不带版本的工作区编辑在文档有尚未发送的修改时被拒绝，并向服务器报告失败。
#[test]
fn lsp_unversioned_workspace_edit_requires_synced_document() {
    let (mut app, dir, trace) = ready("lsp-stale-edit");
    show_actions(&mut app);
    app.run_menu_command(MenuCommand::LspApplyAction(0));
    wait_for(&mut app, |_| {
        methods(&trace)
            .iter()
            .any(|method| method == "workspace/executeCommand")
    });
    // 服务器在 0.5 秒后发出编辑；此前插入的内容尚未发送，编辑的范围依据的是旧文本。
    app.jump_to(0, 0, 0);
    app.run(Command::Insert("x".into()));
    std::thread::sleep(Duration::from_secs(1));
    wait_for(&mut app, |_| {
        std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .contains(r#""id":"apply-1","result":{"applied":false"#)
    });
    assert!(text(&app).starts_with("xfn main("));
    finish_server_fixture(app, dir);
}

/// 确认先查询可见行，全文结果随后用于增量请求。
#[test]
fn lsp_semantic_tokens_refresh_using_delta() {
    let (mut app, dir, trace) = ready("lsp-semantic");
    idle(&mut app);
    wait_for(&mut app, |app| token(app) == Some(TokenKind::Variable));
    wait_for(&mut app, |app| app.lsp_full_semantic_is_current());
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("x".into()));
    assert_eq!(token(&app), Some(TokenKind::Variable));
    idle(&mut app);
    wait_for(&mut app, |app| token(app) == Some(TokenKind::Function));
    let calls = methods(&trace);
    assert!(
        calls
            .iter()
            .any(|method| method == "textDocument/semanticTokens/range")
    );
    assert!(
        calls
            .iter()
            .any(|method| method == "textDocument/semanticTokens/full/delta")
    );
    finish_server_fixture(app, dir);
}

/// 通过实际命令显示快速修复菜单。
fn show_actions(app: &mut App) {
    app.show_lsp_actions();
    wait_for(app, |app| app.overlays.context_menu.is_some());
}

/// 返回第一行的第一个语义标记类别。
fn token(app: &App) -> Option<TokenKind> {
    token_at(app, 0)
}

/// 返回第 `line` 行的第一个语义标记类别。
fn token_at(app: &App, line: usize) -> Option<TokenKind> {
    let doc = app.editor.active().unwrap();
    let mut tokens: Vec<Token> = Vec::new();
    app.lsp_highlight_line(doc, line, 0, 12, &mut tokens, &mut Vec::new());
    tokens.first().map(|token| token.kind)
}

/// 返回当前测试文档的全文。
pub(super) fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

/// 同一语言同时运行两个服务器：两者都登记文档，诊断与补全合并两者的结果，悬停在第一个服务器
/// 没有结果时改问第二个。
#[test]
fn lsp_two_servers_merge_results_and_fall_back_in_order() {
    let (mut app, dir, key, trace) = server_app("lsp-two-servers", false);
    let quiet = dir.join("quiet.jsonl");
    let uri = key.args[0].to_string_lossy();
    let command = |trace: &Path, mode: &str| {
        let program = key.program.display();
        format!("\"{program}\" \"{uri}\" \"{}\" {mode}", trace.display())
    };
    let commands = vec![command(&quiet, "quiet"), command(&trace, "ok")];
    app.config.lsp_commands.insert("rust".into(), commands);
    app.config.lsp_auto_start = Some(true);
    app.forget_lsp_probes();
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    // 两个服务器各发布两条诊断。
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 4
    });
    // 状态栏显示更需要注意的一个（报告了进度的），提示中每个服务器一行。
    assert_eq!(app.lsp_status().as_deref(), Some("fake-ls · 45%"));
    assert_eq!(app.lsp_status_tip().unwrap().lines().count(), 2);

    app.jump_to(0, 7, 0);
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 3);
    let labels: Vec<&str> = (app.preview.markdown.suggest.hits.iter())
        .filter_map(|hit| match hit {
            Hit::LanguageServer(row) => Some(&*row.label),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["main_other", "mainland", "maintain"]);

    app.dismiss_lsp_completion();
    app.show_lsp_hover();
    wait_for(&mut app, |app| app.lsp_hover_card().is_some());
    let hovered = |trace: &Path| methods(trace).iter().any(|m| m == "textDocument/hover");
    assert!(hovered(&quiet) && hovered(&trace));
    finish_server_fixture(app, dir);
}

/// 从实现类型与实现方法通过 `typeHierarchy` 向上跳转到接口与接口方法，并支持多实现回退。
#[test]
fn lsp_go_to_super_from_type_and_method() {
    let server = r#"#!/bin/sh
export LC_ALL=C
uri=$1
trace=$2
send() {
    printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
reply() {
    id=${body#*'"id":'}
    id=${id%%,*}
    send "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$1}"
}
line_num() {
    after_pos=${body#*'"position":'}
    val=${after_pos#*'"line":'}
    val=${val%%,*}
    val=${val%%\}*}
    echo "$val"
}
while IFS=' ' read -r header length && IFS= read -r blank; do
    body=$(/bin/dd bs=1 count="${length%?}" 2>/dev/null)
    printf '%s\n' "$body" >> "$trace"
    case "$body" in
        *'"method":"initialize"'*)
            send '{"jsonrpc":"2.0","id":0,"result":{"capabilities":{"positionEncoding":"utf-16","definitionProvider":true,"referencesProvider":true,"implementationProvider":true,"typeHierarchyProvider":true,"documentSymbolProvider":true,"textDocumentSync":{"openClose":true,"change":2}}}}'
            ;;
        *'"method":"textDocument/documentSymbol"'*)
            reply '[{"name":"Greeter","kind":11,"range":{"start":{"line":0,"character":0},"end":{"line":2,"character":1}},"selectionRange":{"start":{"line":0,"character":6},"end":{"line":0,"character":13}},"children":[{"name":"greet","kind":6,"range":{"start":{"line":1,"character":4},"end":{"line":1,"character":20}},"selectionRange":{"start":{"line":1,"character":7},"end":{"line":1,"character":12}}}]},{"name":"HelloGreeter","kind":23,"range":{"start":{"line":3,"character":0},"end":{"line":3,"character":20}},"selectionRange":{"start":{"line":3,"character":7},"end":{"line":3,"character":19}}},{"name":"Greeter","kind":19,"range":{"start":{"line":4,"character":0},"end":{"line":6,"character":1}},"selectionRange":{"start":{"line":4,"character":5},"end":{"line":4,"character":12}},"children":[{"name":"greet","kind":6,"range":{"start":{"line":5,"character":4},"end":{"line":5,"character":22}},"selectionRange":{"start":{"line":5,"character":7},"end":{"line":5,"character":12}}}]}]'
            ;;
        *'"method":"textDocument/prepareTypeHierarchy"'*)
            ln=$(line_num)
            case "$ln" in
                3|4|5)
                    reply "[{\"name\":\"HelloGreeter\",\"kind\":23,\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":3,\"character\":0},\"end\":{\"line\":6,\"character\":1}},\"selectionRange\":{\"start\":{\"line\":3,\"character\":7},\"end\":{\"line\":3,\"character\":19}}}]"
                    ;;
                *)
                    reply '[]'
                    ;;
            esac
            ;;
        *'"method":"typeHierarchy/supertypes"'*)
            reply "[{\"name\":\"Object\",\"kind\":5,\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":3,\"character\":0},\"end\":{\"line\":3,\"character\":20}},\"selectionRange\":{\"start\":{\"line\":3,\"character\":7},\"end\":{\"line\":3,\"character\":19}}},{\"name\":\"Greeter\",\"kind\":11,\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":0,\"character\":0},\"end\":{\"line\":2,\"character\":1}},\"selectionRange\":{\"start\":{\"line\":0,\"character\":6},\"end\":{\"line\":0,\"character\":13}}}]"
            ;;
        *'"method":"typeHierarchy/subtypes"'*)
            reply '[]'
            ;;
        *'"method":"textDocument/implementation"'*)
            reply "[{\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":4,\"character\":5},\"end\":{\"line\":4,\"character\":12}}},{\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":5,\"character\":7},\"end\":{\"line\":5,\"character\":12}}}]"
            ;;
        *'"method":"shutdown"'*)
            reply 'null'
            ;;
        *'"method":"exit"'*)
            exit 0
            ;;
        *'"id":'*)
            reply 'null'
            ;;
    esac
done
"#;

    let (mut app, dir, key, trace) = server_app("lsp-go-to-super", false);
    winc_backend::testing::write_script(&key.program, server);
    let source = concat!(
        "trait Greeter {\n",
        "    fn greet(&self);\n",
        "}\n",
        "struct HelloGreeter;\n",
        "impl Greeter for HelloGreeter {\n",
        "    fn greet(&self) {}\n",
        "}\n",
    );
    app.run(Command::SelectAll);
    app.run(Command::Insert(source.into()));
    let mut app = attach(app, key);

    assert!(app.lsp_super_available());
    assert!(app.lsp_implementation_available());

    // 先等待文档符号树就绪（用于方法向上跳转时查找所属外层类型）。
    let mut now = Instant::now();
    let until = now + TIMEOUT;
    loop {
        app.lsp_feature_tick(now);
        app.poll_lsp(None);
        let doc = app.editor.active().unwrap();
        if app.lsp_symbols(doc).is_some() {
            break;
        }
        assert!(
            Instant::now() < until,
            "symbol tree timed out; trace={}",
            std::fs::read_to_string(&trace).unwrap_or_default()
        );
        now += Duration::from_millis(500);
        std::thread::sleep(Duration::from_millis(10));
    }

    // 1. 从实现方法跳转到第 1 行接口方法（过滤掉不含该方法的 Object）。
    app.jump_to(5, 8, 0);
    app.go_to_super();
    wait_for(&mut app, |app| {
        let doc = app.editor.active().unwrap();
        doc.text().pos_to_line_col(doc.selection.head).0 == 1
    });

    // 2. 从实现类型跳转到第 0 行接口声明。
    app.jump_to(3, 8, 0);
    app.go_to_super();
    wait_for(&mut app, |app| {
        let doc = app.editor.active().unwrap();
        doc.text().pos_to_line_col(doc.selection.head).0 == 0
    });

    // 3. 多处实现时仍弹出 Implementations 列表。
    app.go_to_implementation();
    wait_for(&mut app, |app| {
        app.overlays
            .picker
            .places
            .as_ref()
            .is_some_and(|p| p.kind == PlacesKind::Implementations && p.items.len() == 2)
    });

    finish_server_fixture(app, dir);
}
