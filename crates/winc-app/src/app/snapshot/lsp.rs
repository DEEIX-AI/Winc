//! 通过真实子进程管道测试语言服务器的应用集成。

use std::time::{Duration, Instant};

use winc_i18n::t;

use crate::app::StatusItem;
use crate::app::input::context_menu::PopupRow;
use crate::app::lsp::ServerKey;

use super::*;

mod cards;
mod diagnostics;
mod interactive;
mod remote;
mod rename;
mod settings;
mod snippet;
mod windows;

/// 等待协议事件的测试时限（5 秒）。
///
/// 容纳首次启动和管道调度，服务器无响应时不会挂起测试。
const TIMEOUT: Duration = Duration::from_secs(5);

/// 固定应答初始化、打开文档和关闭请求的测试服务器。
///
/// 代码操作依次为来源、重构（不可用）和快速修复三类，菜单按类别分组后快速修复在前。
/// 在退出前将收到的消息逐条记录，供测试核对同步顺序。第三个参数为 `every` 时为每个打开的文档
/// 发布诊断，否则只为第一个参数的 URI 发布；为 `quiet` 时悬停没有结果，补全只有一个候选；
/// 为 `inlay` 时另外提供内联提示：第 0 行 `()` 之后的返回类型，带说明和写进代码的修改。为 `pull`
/// 时不发布诊断，改为声明拉取诊断：首次请求返回结果 `r1`，带上 `r1` 的请求返回未变。保存后
/// 要求客户端刷新诊断，此后的请求返回新的结果 `r2`。
const SERVER: &str = r#"#!/bin/sh
export LC_ALL=C
uri=$1
trace=$2
fail=$3
send() {
    printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
diagnose() {
    send "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"$1\",\"version\":1,\"diagnostics\":[{\"range\":{\"start\":{\"line\":0,\"character\":3},\"end\":{\"line\":0,\"character\":6}},\"severity\":1,\"message\":\"Unexpected token\",\"source\":\"fake\",\"code\":\"E0001\"},{\"range\":{\"start\":{\"line\":1,\"character\":4},\"end\":{\"line\":1,\"character\":9}},\"severity\":2,\"message\":\"Unused value\"}]}}"
}
reply() {
    id=${body#*'"id":'}
    id=${id%%,*}
    send "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$1}"
}
while IFS=' ' read -r header length && IFS= read -r blank; do
    body=$(/bin/dd bs=1 count="${length%?}" 2>/dev/null)
    printf '%s\n' "$body" >> "$trace"
    case "$body" in
        *'"method":"initialize"'*)
            if [ "$fail" = fail ]; then
                echo 'test server failure' >&2
                exit 1
            fi
            common='"positionEncoding":"utf-16","definitionProvider":true,"referencesProvider":true'
            sync='"textDocumentSync":{"openClose":true,"change":2,"save":{"includeText":true}}'
            edits='"documentFormattingProvider":true,"documentRangeFormattingProvider":true,"renameProvider":{"prepareProvider":true}'
            fix='"codeActionProvider":{"resolveProvider":true},"executeCommandProvider":{"commands":["sample.fix"]}'
            cards='"hoverProvider":true,"documentHighlightProvider":true,"completionProvider":{"resolveProvider":true,"triggerCharacters":["."]},"signatureHelpProvider":{"triggerCharacters":["(",","]}'
            symbols='"documentSymbolProvider":true,"semanticTokensProvider":{"legend":{"tokenTypes":["parameter","function"],"tokenModifiers":[]},"full":{"delta":true},"range":true}'
            inlays=''
            [ "$fail" = inlay ] && inlays=',"inlayHintProvider":{"resolveProvider":true}'
            [ "$fail" = pull ] && inlays=',"diagnosticProvider":{"identifier":"fake","interFileDependencies":false,"workspaceDiagnostics":false}'
            send "{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"capabilities\":{$common,$sync,$edits,$fix,$cards,$symbols$inlays}}}"
            ;;
        *'"method":"textDocument/didOpen"'*)
            opened=${body#*'"uri":"'}
            opened=${opened%%'"'*}
            case "$body" in
                *"$uri"*) [ "$fail" = pull ] || diagnose "$uri" ;;
                *) if [ "$fail" = every ]; then diagnose "$opened"; fi ;;
            esac
            send '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"index","value":{"kind":"begin","title":"Indexing","percentage":45}}}'
            ;;
        *'"method":"textDocument/didChange"'*)
            send '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"fetch","value":{"kind":"begin","title":"Fetching"}}}'
            ;;
        *'"method":"textDocument/didSave"'*)
            send '{"jsonrpc":"2.0","method":"$/progress","params":{"token":"index","value":{"kind":"end"}}}'
            if [ "$fail" = pull ]; then
                saved=1
                send '{"jsonrpc":"2.0","id":"refresh-1","method":"workspace/diagnostic/refresh"}'
            fi
            ;;
        *'"method":"textDocument/diagnostic"'*)
            problem='{"range":{"start":{"line":0,"character":3},"end":{"line":0,"character":7}},"severity":1,"message":'
            case "$saved:$body" in
                1:*) reply "{\"kind\":\"full\",\"resultId\":\"r2\",\"items\":[$problem\"Pulled again\"}]}" ;;
                *'"previousResultId":"r1"'*) reply '{"kind":"unchanged","resultId":"r1"}' ;;
                *) reply "{\"kind\":\"full\",\"resultId\":\"r1\",\"items\":[$problem\"Pulled problem\"}]}" ;;
            esac
            ;;
        *'"method":"textDocument/definition"'*|*'"method":"textDocument/references"'*)
            target="{\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":0,\"character\":3},\"end\":{\"line\":0,\"character\":7}}}"
            second="{\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":1,\"character\":4},\"end\":{\"line\":1,\"character\":11}}}"
            whole='{"start":{"line":0,"character":0},"end":{"line":3,"character":0}}'
            other="{\"uri\":\"${uri%/*}/a.txt\",\"range\":{\"start\":{\"line\":1,\"character\":4},\"end\":{\"line\":1,\"character\":11}}}"
            case "$uri:$body" in
                *lsp-empty-nav*) reply '[]' ;;
                *lsp-whole-nav*) reply "[{\"targetUri\":\"$uri\",\"targetRange\":$whole,\"targetSelectionRange\":$whole}]" ;;
                *lsp-self-nav*'"textDocument/definition"'*) reply "[$target]" ;;
                *lsp-self-nav*) reply "[$other,$second]" ;;
                *) reply "[$target,$target,$second]" ;;
            esac
            ;;
        *'"method":"textDocument/hover"'*)
            [ "$fail" = quiet ] && { reply null; continue; }
            reply '{"contents":{"kind":"markdown","value":"```rust\nfn main()\n```\n\n---\n\n**Application entry point** for `main`."}}'
            ;;
        *'"method":"textDocument/completion"'*)
            [ "$fail" = quiet ] && { reply '{"isIncomplete":false,"items":[{"label":"maintain","kind":3}]}'; continue; }
            reply '{"isIncomplete":false,"items":[{"label":"mainland","kind":3,"detail":"fn mainland(route: &Route) -> Option<Port>","textEdit":{"range":{"start":{"line":0,"character":3},"end":{"line":0,"character":7}},"newText":"mainland"}},{"label":"main_other","kind":6,"labelDetails":{"description":"Option<String>"}}]}'
            ;;
        *'"method":"completionItem/resolve"'*)
            reply '{"label":"mainland","documentation":{"kind":"markdown","value":"Finds the **mainland** port on `route`.\n\nReturns `None` when the route stays offshore."},"additionalTextEdits":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}},"newText":"// imported\n"}]}'
            ;;
        *'"method":"textDocument/documentHighlight"'*)
            highlight() {
                printf '{"range":{"start":{"line":%s,"character":%s},"end":{"line":%s,"character":%s}},"kind":%s}' "$1" "$2" "$1" "$3" "$4"
            }
            reply "[$(highlight 0 3 7 3),$(highlight 2 4 8 2),$(highlight 3 16 20 2)]"
            ;;
        *'"method":"textDocument/signatureHelp"'*)
            reply '{"signatures":[{"label":"main(value: i32, name: &str)","parameters":[{"label":[5,15],"documentation":"Value to display"},{"label":"name: &str"}]}],"activeParameter":0}'
            ;;
        *'"method":"textDocument/formatting"'*|*'"method":"textDocument/rangeFormatting"'*)
            reply '[{"range":{"start":{"line":0,"character":3},"end":{"line":0,"character":7}},"newText":"pretty_main"}]'
            ;;
        *'"method":"textDocument/prepareRename"'*)
            reply '{"range":{"start":{"line":0,"character":3},"end":{"line":0,"character":7}},"placeholder":"main"}'
            ;;
        *'"method":"textDocument/rename"'*)
            other=${uri%/*}/a.txt
            edit='[{"range":{"start":{"line":0,"character":3},"end":{"line":0,"character":7}},"newText":"renamed"}]'
            reply "{\"changes\":{\"$uri\":$edit,\"$other\":$edit}}"
            ;;
        *'"method":"textDocument/codeAction"'*)
            organize='{"title":"Organize declarations","kind":"source.organizeImports","command":{"command":"sample.fix","title":"Organize declarations"}}'
            extract='{"title":"Extract into function","kind":"refactor.extract","disabled":{"reason":"Select a complete expression"}}'
            replace='{"title":"Replace name with a preferred form","kind":"quickfix","isPreferred":true,"data":1}'
            reply "[$organize,$extract,$replace]"
            ;;
        *'"method":"codeAction/resolve"'*)
            reply '{"title":"Replace name with a preferred form","command":{"command":"sample.fix","title":"Replace name with a preferred form"}}'
            ;;
        *'"method":"workspace/executeCommand"'*)
            reply null
            case "$uri" in
                *lsp-stale-edit*) sleep 0.5 ;;
            esac
            edit='[{"range":{"start":{"line":0,"character":3},"end":{"line":0,"character":7}},"newText":"fixed"}]'
            send "{\"jsonrpc\":\"2.0\",\"id\":\"apply-1\",\"method\":\"workspace/applyEdit\",\"params\":{\"edit\":{\"changes\":{\"$uri\":$edit}}}}"
            ;;
        *'"method":"textDocument/documentSymbol"'*)
            reply '[{"name":"Server symbol","kind":12,"range":{"start":{"line":0,"character":0},"end":{"line":2,"character":1}},"selectionRange":{"start":{"line":0,"character":3},"end":{"line":0,"character":7}}}]'
            ;;
        *'"method":"textDocument/semanticTokens/range"'*)
            reply '{"data":[0,3,4,0,0]}'
            ;;
        *'"method":"textDocument/semanticTokens/full/delta"'*)
            reply '{"resultId":"2","edits":[{"start":3,"deleteCount":1,"data":[1]}]}'
            ;;
        *'"method":"textDocument/semanticTokens/full"'*)
            reply '{"resultId":"1","data":[0,3,4,0,0]}'
            ;;
        *'"method":"textDocument/inlayHint"'*)
            at='{"line":0,"character":9}'
            reply "[{\"position\":$at,\"label\":\" -> ()\",\"kind\":1,\"textEdits\":[{\"range\":{\"start\":$at,\"end\":$at},\"newText\":\" -> ()\"}],\"data\":1}]"
            ;;
        *'"method":"inlayHint/resolve"'*)
            at='{"line":0,"character":9}'
            reply "{\"position\":$at,\"label\":\" -> ()\",\"kind\":1,\"tooltip\":\"Return type\"}"
            ;;
        *'"method":"shutdown"'*) send '{"jsonrpc":"2.0","id":1,"result":null}' ;;
        *'"method":"exit"'*) exit 0 ;;
    esac
done
"#;

/// 提供带固定路径和配置的 Rust 文档及测试进程命令。
fn server_app(name: &str, fail: bool) -> (App, PathBuf, ServerKey, PathBuf) {
    let dir = sample_folder(name);
    let file = dir.join("short.rs");
    let script = dir.join("fake-ls");
    let trace = dir.join("messages.jsonl");
    let mode = if fail { "fail" } else { "ok" };
    let uri = winc_lsp::file_uri(&file).unwrap();
    winc_backend::testing::write_script(&script, SERVER);
    let mut app = app_with(&file, false);
    app.config.lsp_enabled = Some(true);
    app.config.lsp_commands.insert(
        "rust".into(),
        vec![format!(
            "\"{}\" \"{uri}\" \"{}\" {mode}",
            script.display(),
            trace.display(),
        )],
    );
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    let key = ServerKey {
        root: dir.clone(),
        program: script,
        args: vec![uri.into(), trace.clone().into_os_string(), mode.into()],
        options: None,
        user_options: None,
        env: Vec::new(),
    };
    (app, dir, key, trace)
}

/// 轮询应用接收的协议事件，直到断言条件满足。
///
/// 超时时报告状态项及其悬停提示，提示中含启动失败的原因。
fn wait_for(app: &mut App, mut done: impl FnMut(&App) -> bool) {
    let until = Instant::now() + TIMEOUT;
    loop {
        app.poll_lsp(None);
        if done(app) {
            return;
        }
        assert!(
            Instant::now() < until,
            "{:?} {:?}",
            app.lsp_status(),
            app.lsp_status_tip()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 从服务器的访问记录中返回已收到的协议方法。
fn methods(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let json = winc_config::Json::parse(line)?;
            Some(json.get("method")?.as_str()?.to_owned())
        })
        .collect()
}

/// 验证启用、诊断导航、增量同步、保存与关闭通知走正常的应用入口。
#[test]
fn lsp_session_sends_document_notifications_and_navigates_diagnostics() {
    let (mut app, dir, key, trace) = server_app("lsp-lifecycle", false);
    let id = app.editor.active().unwrap().id;
    assert!(methods(&trace).is_empty());
    let offer = t!("lsp-offer", server = "fake-ls", project = "lsp-lifecycle");
    assert_eq!(app.notices.text(), Some(&*offer));
    assert!(offer.contains("「lsp-lifecycle」") && offer.contains("「fake-ls」"));
    let previous_focus = app.focus;
    app.run_top_notice_action();
    assert_eq!(app.focus, previous_focus);
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    paint(&mut app);
    assert!(!app.hits.lsp_diagnostics.is_empty());

    assert!(app.run_action(crate::keymap::Action::LspNextProblem));
    assert_eq!(app.editor.active().unwrap().selection.head, 3);
    let card = app.jumps.name_hint.as_ref().unwrap().card.as_ref().unwrap();
    assert_eq!(card.entries[0].message, "Unexpected token");
    assert_eq!(card.entries[0].severity, Some(winc_lsp::Severity::Error));

    // 在状态项的服务器菜单里点「查看问题」：问题菜单接着弹出，不随服务器菜单一起关掉。
    let item = StatusItem::Lsp;
    let status = (app.hits.status.iter())
        .find(|&&(_, i)| i == item)
        .unwrap()
        .0;
    click(
        &mut app,
        (status.x + status.w / 2.0, status.y + status.h / 2.0),
    );
    paint(&mut app);
    let title = app.menu_label(MenuCommand::LspProblems).title;
    let popup = &app.popup().unwrap().levels[0];
    let index = (popup.rows.iter())
        .position(|row| matches!(row, PopupRow::Item { label, .. } if label.title == title))
        .unwrap();
    let row = popup.row_rects[index];
    click(&mut app, (row.x + row.w / 2.0, row.y + row.h / 2.0));
    assert_eq!(
        menu_commands(&app),
        [
            (MenuCommand::LspProblemFile(0), false),
            (MenuCommand::LspProblem(0), true),
            (MenuCommand::LspProblem(1), true),
        ]
    );

    // 菜单从状态项向上展开，不遮挡状态栏；菜单项文字与状态项文字左对齐，窗口右侧放不下时左移。
    paint(&mut app);
    let menu = app.popup().unwrap().levels[0].rect;
    let window = app.layout.window;
    // 问题菜单没有可打勾的行和图标：文字离菜单左边 12。
    assert_eq!(menu.x, (status.x - 12.0).min(window.right() - 8.0 - menu.w));
    assert!(menu.bottom() <= status.y, "{menu:?} {status:?}");
    assert_eq!(app.overlays.menu_button, Some(MenuButton::Status(item)));
    app.run_menu_command(MenuCommand::LspProblem(1));
    assert_eq!(app.editor.active().unwrap().selection.head, 16);

    app.run(winc_editor::Command::Insert("x".into()));
    app.track_lsp();
    app.lsp_saved(id);
    app.close_documents(&[id]);
    app.stop_lsp(&key, false);
    wait_for(&mut app, |_| {
        methods(&trace)
            .last()
            .is_some_and(|method| method == "exit")
    });
    let observed = methods(&trace);
    assert_eq!(
        observed,
        [
            "initialize",
            "initialized",
            "textDocument/didOpen",
            "textDocument/didChange",
            "textDocument/didSave",
            "textDocument/didClose",
            "shutdown",
            "exit",
        ]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证问题导航双向跳过提示诊断，在文档边界循环，且仅有提示时不移动光标。
#[test]
fn lsp_problem_navigation_skips_hints_in_both_directions() {
    use crate::keymap::KeyCode;
    use winc_lsp::{Diagnostic, Position, PositionEncoding, Range, Severity, SyncKind};

    use_vscode_keys();
    let dir = sample_folder("lsp-navigation-hints");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.lsp_enabled = Some(true);
    let doc = app.editor.active_mut().unwrap();
    doc.attach_lsp(1, PositionEncoding::Utf16, SyncKind::None)
        .unwrap();
    let mut diagnostics: Vec<_> = [
        Severity::Hint,
        Severity::Error,
        Severity::Hint,
        Severity::Information,
        Severity::Hint,
        Severity::Warning,
        Severity::Hint,
    ]
    .into_iter()
    .zip(1..)
    .map(|(severity, character)| Diagnostic {
        range: Range {
            start: Position { line: 0, character },
            end: Position {
                line: 0,
                character: character + 1,
            },
        },
        severity: Some(severity),
        message: character.to_string(),
        source: None,
        code: None,
        tags: Default::default(),
    })
    .collect();
    assert!(doc.set_lsp_diagnostics(1, doc.revision, diagnostics.clone()));

    for (mods, offsets) in [(&[][..], [2, 4, 6, 2]), (&["shift"][..], [6, 4, 2, 6])] {
        for offset in offsets {
            assert!(editor::navigation::press(&mut app, mods, KeyCode::F(8)));
            assert_eq!(app.editor.active().unwrap().selection.head, offset);
        }
    }

    diagnostics.retain(|item| item.severity == Some(Severity::Hint));
    let doc = app.editor.active_mut().unwrap();
    assert!(doc.set_lsp_diagnostics(1, doc.revision, diagnostics));
    for mods in [&[][..], &["shift"][..]] {
        assert!(editor::navigation::press(&mut app, mods, KeyCode::F(8)));
        assert_eq!(app.editor.active().unwrap().selection.head, 6);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证问题菜单最多列出 200 条诊断：超出时先舍去级别低的，并在末尾说明未列出的条数。
#[test]
fn lsp_problem_menu_is_capped() {
    use winc_lsp::{Diagnostic, Position, Range, Severity};

    let (mut app, dir, key, _) = server_app("lsp-problem-cap", false);
    let id = app.editor.active().unwrap().id;
    app.enable_lsp(key.clone());
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    let start = Position {
        line: 0,
        character: 0,
    };
    let items = (0..250)
        .map(|i: usize| Diagnostic {
            range: Range { start, end: start },
            severity: Some(if i == 249 {
                Severity::Error
            } else {
                Severity::Hint
            }),
            message: i.to_string(),
            source: None,
            code: None,
            tags: Default::default(),
        })
        .collect();
    let wake = app.lsp_wake(&key).unwrap();
    let doc = app.editor.active_mut().unwrap();
    assert!(doc.set_lsp_diagnostics(wake, doc.revision, items));
    paint(&mut app);
    app.run_lsp_command(MenuCommand::LspProblems, id);
    let listed = menu_commands(&app)
        .iter()
        .filter(|(command, _)| matches!(command, MenuCommand::LspProblem(_)))
        .count();
    assert_eq!(listed, 200);
    let labels: Vec<_> = (0..200)
        .map(|i| app.menu_label(MenuCommand::LspProblem(i)).title)
        .collect();
    assert!(labels.iter().any(|label| label == "249"));
    assert_eq!(
        menu_commands(&app).last(),
        Some(&(MenuCommand::LspProblemsHidden, false))
    );
    assert_eq!(
        app.menu_label(MenuCommand::LspProblemsHidden).title,
        t!("lsp-problems-hidden", count = 50)
    );

    assert_eq!(
        app.overlays.menu_button,
        Some(MenuButton::Status(StatusItem::Lsp))
    );
    // 服务器停止后诊断不再有效，菜单随之关闭。
    app.stop_lsp(&key, false);
    assert!(app.overlays.context_menu.is_none());
    wait_for(&mut app, |app| !app.lsp_running());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证本项目不再询问的选择可通过应用状态文件往返：重新查找时不再自动给出启用提示，状态栏仍可
/// 重新弹出提示。
#[test]
fn lsp_project_preferences_survive_state_serialization() {
    let (mut app, dir, key, _) = server_app("lsp-state", false);
    let id = app.editor.active().unwrap().id;
    use crate::app::NoticeAction::{self, EnableLsp};
    let ours = |a: &Option<NoticeAction>| matches!(a, Some(EnableLsp(k)) if *k == key);
    let offers = |app: &App| {
        let cards = app.notices.cards();
        cards.iter().filter(|notice| ours(&notice.action)).count()
    };
    let offered = |app: &App| offers(app) > 0;
    app.show_setting(Setting::LspCommand("rust", 0));
    assert_eq!(app.settings_layout().page, SettingsPage::LanguageServices);
    app.track_lsp_settings();
    let row = app
        .settings
        .tool_row(Setting::LspCommand("rust", 0))
        .unwrap();
    assert_eq!(row.detail, app.config.lsp_commands["rust"][0]);
    assert_eq!(row.warning, None);
    app.close_settings();
    assert!(offered(&app));
    app.run_lsp_command(MenuCommand::LspSilence, id);
    assert!(!offered(&app));
    let state = winc_config::State::parse(&app.state.to_json());
    assert_eq!(
        state.lsp_ignored.as_slice(),
        std::slice::from_ref(&key.root)
    );
    app.state = state;

    // 关闭再开启模块会清除本次会话的已询问记录并重新查找，只有不再询问的记录阻止提示。
    app.settings_toggle(Setting::LspModule);
    app.settings_toggle(Setting::LspModule);
    assert!(app.lsp_enabled());
    assert!(app.lsp_status().is_some());
    assert!(!offered(&app));

    app.open_status_menu(crate::app::StatusItem::Lsp);
    assert!(offered(&app));
    let detail = app.notices.top().unwrap().detail.as_deref();
    assert_eq!(detail, Some(t!("lsp-offer-trust")));
    // 提示已在显示时再从状态栏打开，不重复添加。
    app.open_status_menu(crate::app::StatusItem::Lsp);
    assert_eq!(offers(&app), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 返回测试服务器进程的启动次数。
fn starts(trace: &Path) -> usize {
    methods(trace).iter().filter(|m| *m == "initialize").count()
}

/// 是否正在显示 `key` 的启用提示。
fn offers(app: &App, key: &ServerKey) -> bool {
    let action = Some(crate::app::NoticeAction::EnableLsp(key.clone()));
    (app.notices.cards().iter()).any(|notice| notice.live() && notice.action == action)
}

/// 模拟重新运行：清除本次运行已询问的记录、显示中的提示和查找结果，保留持久化的选择。
fn next_run(app: &mut App) {
    app.link.shared.lsp_asked.borrow_mut().clear();
    app.notices.clear();
    app.forget_lsp_probes();
}

/// 验证用户为项目启用过的服务器此后直接启动，不再询问，与「启动所有项目的语言服务器」无关；
/// 参数不同即为另一个服务器，原有的启用记录不适用。
#[test]
fn lsp_approved_servers_start_without_asking() {
    let (mut app, dir, key, trace) = server_app("lsp-approved", false);
    assert!(!app.switch_on(Setting::LspAutoStart));
    assert!(offers(&app, &key));
    assert_eq!(starts(&trace), 0);
    app.run_top_notice_action();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    assert_eq!(app.state.lsp_approved.len(), 1);
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());

    next_run(&mut app);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    assert!(!offers(&app, &key));
    wait_for(&mut app, |_| starts(&trace) == 2);
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());

    // 同一项目中新打开的文件同样直接启动。
    let other = dir.join("second.rs");
    std::fs::write(&other, "fn other() {}\n").unwrap();
    app.open_path(&other);
    let second = app.editor.active().unwrap().id;
    app.probe_lsp(second, false);
    assert!(app.notices.is_empty());
    wait_for(&mut app, |_| starts(&trace) == 3);
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());

    let command = &app.config.lsp_commands["rust"][0];
    let command = format!("{} changed", command.strip_suffix(" ok").unwrap());
    app.config.lsp_commands.insert("rust".into(), vec![command]);
    app.probe_lsp(second, false);
    let changed = matches!(
        &app.notices.top().unwrap().action,
        Some(crate::app::NoticeAction::EnableLsp(key)) if key.args.last().unwrap() == "changed"
    );
    assert!(changed);
    assert!(!app.lsp_running());
    assert_eq!(starts(&trace), 3);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证关闭启用提示即为暂不启用：本次运行不再询问，不记录选择，下次运行再次询问；提示到期
/// 同样如此。
#[test]
fn lsp_not_now_asks_again_on_the_next_run() {
    let (mut app, dir, key, trace) = server_app("lsp-not-now", false);
    paint(&mut app);
    let close = app.hits.notices[0].close.unwrap();
    click(&mut app, (close.x + 4.0, close.y + 4.0));
    app.on_mouse_move(4.0, 4.0);
    assert!(!offers(&app, &key));
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    assert!(!offers(&app, &key));
    assert!(app.state.lsp_approved.is_empty() && app.state.lsp_ignored.is_empty());

    next_run(&mut app);
    app.probe_lsp(id, false);
    assert!(offers(&app, &key));
    app.notice_tick(Instant::now() + Duration::from_secs(60));
    assert!(!offers(&app, &key));
    app.probe_lsp(id, false);
    assert!(!offers(&app, &key));
    next_run(&mut app);
    app.probe_lsp(id, false);
    assert!(offers(&app, &key));
    assert_eq!(starts(&trace), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证「启动所有项目的语言服务器」默认关闭；打开后收起启用提示，直接启动找到的服务器而不记录
/// 启用，设为不再询问的项目除外。
#[test]
fn lsp_start_all_switch_skips_only_silenced_projects() {
    let (mut app, dir, key, trace) = server_app("lsp-start-all", false);
    assert!(offers(&app, &key));
    app.open_settings();
    app.settings_show_page(SettingsPage::LanguageServices);
    click_part(&mut app, SettingsPart::Switch(Setting::LspAutoStart));
    assert_eq!(app.config.lsp_auto_start, Some(true));
    app.close_settings();
    assert!(!offers(&app, &key));
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    assert!(app.state.lsp_approved.is_empty());
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());

    next_run(&mut app);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    assert!(app.notices.is_empty());
    wait_for(&mut app, |_| starts(&trace) == 2);
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());

    app.run_lsp_command(MenuCommand::LspSilence, id);
    next_run(&mut app);
    app.probe_lsp(id, false);
    assert!(app.notices.is_empty());
    assert!(!app.lsp_running());
    assert_eq!(starts(&trace), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证插件语言服务器在 `localBin` 指定的项目目录中找到程序：这样的程序来自项目，打开「启动
/// 所有项目的语言服务器」时也先询问，用户启用后才启动。
#[test]
fn plugin_servers_found_in_project_folders_ask_before_starting() {
    use winc_config::plugin::Permission;

    use crate::app::plugins::PluginCatalog;

    let dir = sample_folder("lsp-local-bin");
    let file = dir.join("short.rs");
    let script = dir.join("node_modules/.bin/fake-ls");
    let trace = dir.join("messages.jsonl");
    let uri = winc_lsp::file_uri(&file).unwrap();
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    winc_backend::testing::write_script(&script, SERVER);
    let command = format!("fake-ls {uri} {} ok", trace.display());
    let plugins = dir.join("plugins/ls");
    std::fs::create_dir_all(&plugins).unwrap();
    let manifest = format!(
        r#"{{"id":"ls","name":"LS","version":"1.0.0","winc":">=0.2.0","permissions":["process"],
        "contributes":{{"languageServers":[
            {{"language":"rust","command":{},"localBin":["node_modules/.bin"]}}
        ]}}}}"#,
        winc_config::Json::String(command).compact()
    );
    std::fs::write(plugins.join("plugin.json"), manifest).unwrap();
    let mut app = app_with(&file, false);
    app.config.lsp_enabled = Some(true);
    app.config.lsp_auto_start = Some(true);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("ls".into(), true);
    app.state
        .approve_plugin("ls", "1.0.0", &[Permission::Process]);
    let catalog = PluginCatalog::load(dir.join("plugins"), &[], || true);
    app.receive_plugins(Some(Arc::new(catalog)));
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    let key = ServerKey {
        root: dir.clone(),
        program: script,
        args: vec![uri.into(), trace.clone().into_os_string(), "ok".into()],
        options: None,
        user_options: None,
        env: Vec::new(),
    };
    assert!(offers(&app, &key));
    assert_eq!(starts(&trace), 0);
    app.run_top_notice_action();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    assert_eq!(app.state.lsp_approved.len(), 1);
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证状态栏菜单在服务器运行或项目已启用时列出「停用此项目的语言服务器」：停止服务器，清除
/// 启用记录，再次打开时重新询问。
#[test]
fn lsp_revoke_stops_the_server_and_asks_again() {
    use crate::app::input::context_menu::MenuEntry;

    let (mut app, dir, key, _) = server_app("lsp-revoke", false);
    let id = app.editor.active().unwrap().id;
    let revoke = MenuEntry::Item(MenuCommand::LspRevoke, true);
    assert!(!app.lsp_menu(id, true).contains(&revoke));
    app.run_top_notice_action();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    assert_eq!(app.state.lsp_approved.len(), 1);
    // 已启用时只提供停用，不再询问对已启用的项目没有意义。
    let menu = app.lsp_menu(id, true);
    let silence = MenuEntry::Item(MenuCommand::LspSilence, true);
    assert_eq!(menu.last(), Some(&revoke));
    assert!(!menu.contains(&silence));
    assert_eq!(menu[menu.len() - 2], MenuEntry::Separator);
    assert!(!app.lsp_menu(id, false).iter().any(|entry| match entry {
        MenuEntry::Submenu(_, items) => items.contains(&revoke),
        _ => *entry == revoke,
    }));

    paint(&mut app);
    app.open_status_menu(StatusItem::Lsp);
    assert!(menu_commands(&app).contains(&(MenuCommand::LspRevoke, true)));
    app.run_menu_command(MenuCommand::LspRevoke);
    assert!(app.state.lsp_approved.is_empty());
    wait_for(&mut app, |app| !app.lsp_running());
    let menu = app.lsp_menu(id, true);
    assert!(!menu.contains(&revoke) && menu.contains(&silence));

    // 本次运行已询问过，停用后再次打开同样重新询问。
    app.forget_lsp_probes();
    app.probe_lsp(id, false);
    assert!(offers(&app, &key));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证启动失败的服务器不随新打开的文件反复自动启动，只在用户重新启动时再次尝试。
#[test]
fn lsp_auto_start_skips_a_server_that_failed_to_start() {
    let (mut app, dir, key, trace) = server_app("lsp-start-failure", true);
    let failed = t!("lsp-failed", server = key.name());
    app.run_top_notice_action();
    wait_for(&mut app, |app| !app.lsp_running());
    assert_eq!(app.lsp_status(), Some(failed.clone()));
    // 状态栏只写「无法启动」，原因在悬停提示中。
    let tip = app.lsp_status_tip().unwrap();
    assert!(tip.starts_with("无法启动「fake-ls」："), "{tip}");
    assert_eq!(starts(&trace), 1);

    let other = dir.join("second.rs");
    std::fs::write(&other, "fn other() {}\n").unwrap();
    app.open_path(&other);
    let second = app.editor.active().unwrap().id;
    app.probe_lsp(second, false);
    assert!(!app.lsp_running());
    assert_eq!(app.lsp_status(), Some(failed));

    app.run_lsp_command(MenuCommand::LspRestart, second);
    assert!(app.lsp_running());
    wait_for(&mut app, |app| !app.lsp_running());
    assert_eq!(starts(&trace), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证 IDEA 方案中 `⌥↩` 只在服务器支持代码操作时打开代码操作，否则仍选中全部匹配。
#[test]
fn lsp_code_actions_key_falls_back_to_selecting_all_matches() {
    use crate::keymap::KeyCode;

    crate::keymap::install(crate::keymap::Preset::Idea, &Default::default());
    let (mut app, dir, key, trace) = server_app("lsp-alt-enter", false);
    let select_all = |app: &mut App| {
        app.focus = Focus::Editor;
        (app.editor.active_mut().unwrap()).set_selections(vec![winc_core::Selection::point(0)], 0);
        app.open_search(false);
        app.bars.search.query = "l".into();
        app.search_changed();
        app.focus = Focus::Editor;
        assert!(editor::navigation::press(app, &["alt"], KeyCode::Enter));
        app.editor.active().unwrap().selections().0.len()
    };
    assert!(!app.action_available(crate::keymap::Action::LspCodeActions));
    assert_eq!(select_all(&mut app), 3);

    app.enable_lsp(key.clone());
    wait_for(&mut app, |app| {
        app.action_available(crate::keymap::Action::LspCodeActions)
    });
    assert_eq!(select_all(&mut app), 1);
    wait_for(&mut app, |_| {
        methods(&trace)
            .iter()
            .any(|method| method == "textDocument/codeAction")
    });
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证焦点在 Git 面板中时，IDEA 方案的 `F2`、`⇧F2` 不转到编辑区文档中的问题。
#[test]
fn lsp_problem_keys_do_not_move_the_caret_from_the_git_panel() {
    use crate::keymap::{Action, KeyCode};
    use winc_lsp::{Diagnostic, Position, PositionEncoding, Range, Severity, SyncKind};

    crate::keymap::install(crate::keymap::Preset::Idea, &Default::default());
    let dir = sample_folder("lsp-problem-git-panel");
    let mut app = app_with(&dir.join("short.rs"), false);
    let doc = app.editor.active_mut().unwrap();
    doc.attach_lsp(1, PositionEncoding::Utf16, SyncKind::None)
        .unwrap();
    let at = |character| Position { line: 0, character };
    let diagnostic = Diagnostic {
        range: Range {
            start: at(3),
            end: at(7),
        },
        severity: Some(Severity::Error),
        message: "error".into(),
        source: None,
        code: None,
        tags: Default::default(),
    };
    assert!(doc.set_lsp_diagnostics(1, doc.revision, vec![diagnostic]));
    app.config.lsp_enabled = Some(true);

    app.focus = Focus::GitPanel;
    for action in [Action::LspNextProblem, Action::LspPreviousProblem] {
        assert!(!app.action_available(action), "{action:?}");
    }
    for mods in [&[][..], &["shift"][..]] {
        editor::navigation::press(&mut app, mods, KeyCode::F(2));
        assert_eq!(app.editor.active().unwrap().selection.head, 0);
    }

    app.focus = Focus::Editor;
    assert!(editor::navigation::press(&mut app, &[], KeyCode::F(2)));
    assert_eq!(app.editor.active().unwrap().selection.head, 3);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证关闭语言服务器模块后不再列出设置页和状态栏项，停止服务器并收起启用提示。重新开启后无需
/// 重新打开文件即可再次给出启用提示，已启用过的服务器直接启动。
#[test]
fn lsp_module_switch_stops_servers_and_offers_again() {
    let (mut app, dir, key, trace) = server_app("lsp-module", false);
    let listed = |app: &App| {
        (app.settings_layout().pages.iter())
            .any(|&(page, _)| page == SettingsPage::LanguageServices)
    };
    let item = |app: &mut App| {
        paint(app);
        (app.hits.status.iter()).any(|(_, item)| *item == crate::app::StatusItem::Lsp)
    };
    assert!(app.switch_on(Setting::LspModule));
    assert!(item(&mut app));
    assert!(offers(&app, &key));

    app.open_settings();
    app.settings_show_page(SettingsPage::Modules);
    assert!(listed(&app));
    click_part(&mut app, SettingsPart::Switch(Setting::LspModule));
    assert_eq!(app.config.lsp_enabled, Some(false));
    assert!(!listed(&app));
    assert!(!offers(&app, &key));
    app.close_settings();
    assert!(app.lsp_status().is_none());
    assert!(!item(&mut app));

    app.settings_toggle(Setting::LspModule);
    assert!(app.lsp_enabled());
    // 已找到服务器：状态项写服务器名称，不写笼统的「语言服务器」。
    let idle = t!("lsp-idle-name", server = "fake-ls");
    assert_eq!(app.lsp_status(), Some(idle));
    assert!(item(&mut app));
    assert!(offers(&app, &key));

    app.run_top_notice_action();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    app.settings_toggle(Setting::LspModule);
    wait_for(&mut app, |app| !app.lsp_running());
    assert_eq!(methods(&trace).last().map(String::as_str), Some("exit"));
    app.settings_toggle(Setting::LspModule);
    assert!(!offers(&app, &key));
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    assert_eq!(starts(&trace), 2);
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 验证同根文件共用进程，重载与更名先同步全文再切换 URI。
#[test]
fn lsp_shares_a_session_and_reopens_a_renamed_document() {
    let (mut app, dir, key, trace) = server_app("lsp-rename", false);
    app.enable_lsp(key.clone());
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
    let old = dir.join("short.rs");
    let other = dir.join("second.rs");
    std::fs::write(&other, "fn other() {}\n").unwrap();
    app.open_path(&other);
    wait_for(&mut app, |app| {
        app.editor
            .documents
            .iter()
            .filter(|doc| doc.lsp_attached())
            .count()
            == 2
    });
    assert_eq!(
        methods(&trace)
            .iter()
            .filter(|method| *method == "initialize")
            .count(),
        1
    );

    std::fs::write(&old, "fn changed() {}\n").unwrap();
    app.sync_documents(|path| path == old);
    wait_for(&mut app, |_| {
        methods(&trace)
            .iter()
            .any(|method| method == "textDocument/didChange")
    });
    let frames = std::fs::read_to_string(&trace).unwrap();
    let change = frames
        .lines()
        .filter_map(winc_config::Json::parse)
        .find(|frame| {
            frame.get("method").and_then(winc_config::Json::as_str)
                == Some("textDocument/didChange")
        })
        .unwrap();
    let item = &change
        .get("params")
        .unwrap()
        .get("contentChanges")
        .unwrap()
        .as_array()
        .unwrap()[0];
    assert!(item.get("range").is_none());
    assert_eq!(
        item.get("text").and_then(winc_config::Json::as_str),
        Some("fn changed() {}\n")
    );

    let renamed = dir.join("renamed.rs");
    std::fs::rename(&old, &renamed).unwrap();
    app.paths_moved(&old, &renamed);
    wait_for(&mut app, |_| {
        methods(&trace)
            .iter()
            .filter(|method| *method == "textDocument/didOpen")
            .count()
            == 3
    });
    let frames = std::fs::read_to_string(&trace).unwrap();
    assert!(frames.contains(&winc_lsp::file_uri(&renamed).unwrap()));
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 同一 Cargo 工作区中不同成员的文件解析到工作区根目录，共用一个服务器进程。
#[test]
fn lsp_workspace_members_share_one_server() {
    let (mut app, dir, key, trace) = server_app("lsp-workspace-members", false);
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
    let mut members = Vec::new();
    for name in ["app", "core"] {
        let file = dir.join(format!("crates/{name}/src/lib.rs"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(dir.join(format!("crates/{name}/Cargo.toml")), "").unwrap();
        std::fs::write(&file, "fn member() {}\n").unwrap();
        app.open_path(&file);
        members.push(app.editor.active().unwrap().id);
    }
    for &id in &members {
        app.probe_lsp(id, false);
        assert_eq!(app.lsp_probed_server(id), Some(&key));
    }
    app.enable_lsp(key);
    wait_for(&mut app, |app| {
        members
            .iter()
            .all(|&id| app.editor.document(id).unwrap().lsp_attached())
    });
    assert_eq!(starts(&trace), 1);
    finish_server_fixture(app, dir);
}

/// 验证服务器的设置（`lsp.servers`）：设置的改动通知运行中的服务器，不重新启动；环境变量的
/// 改动重新启动服务器，新的进程初始化后同样收到设置。
#[test]
fn lsp_server_settings_reach_the_running_server() {
    let (mut app, dir, _, trace) = server_app("lsp-server-settings", false);
    app.run_top_notice_action();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    let notified = |trace: &Path| {
        (methods(trace).iter())
            .filter(|m| *m == "workspace/didChangeConfiguration")
            .count()
    };
    let mut config = app.config.clone();
    let settings = winc_config::Json::parse(r#"{"fake":{"level":2}}"#);
    let server = config.lsp_servers.entry("fake-ls".into()).or_default();
    server.settings = settings;
    app.adopt_config(config.clone());
    wait_for(&mut app, |_| notified(&trace) == 1);
    assert_eq!(starts(&trace), 1);

    let server = config.lsp_servers.get_mut("fake-ls").unwrap();
    server.env.insert("FAKE_LEVEL".into(), "2".into());
    app.adopt_config(config);
    wait_for(&mut app, |_| starts(&trace) == 2 && notified(&trace) == 2);
    // 原来的进程已经关闭，不与新的同时运行。
    assert!(methods(&trace).iter().any(|m| m == "shutdown"));
    finish_server_fixture(app, dir);
}

/// 停止测试服务器并等到其进程退出，再删除记录和样本文件。
fn finish_server_fixture(mut app: App, dir: PathBuf) {
    app.stop_all_lsp();
    wait_for(&mut app, |app| !app.lsp_running());
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}
