//! 诊断的显示：概览标尺上的标记、未使用与弃用的文字样式，以及合并悬停说明和快速修复的
//! 诊断卡片。

use super::interactive::{idle, show_actions, text};
use super::*;

/// 启动以指定模式 `mode` 运行的测试语言服务器，等到当前文档完成接入。
fn start_mode(name: &str, mode: &str) -> (App, PathBuf, PathBuf) {
    let (mut app, dir, key, trace) = server_app(name, false);
    let uri = key.args[0].to_string_lossy();
    let program = key.program.display();
    let command = format!("\"{program}\" \"{uri}\" \"{}\" {mode}", trace.display());
    app.config.lsp_commands.insert("rust".into(), vec![command]);
    app.config.lsp_auto_start = Some(true);
    app.forget_lsp_probes();
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
    (app, dir, trace)
}

/// 返回服务器收到的拉取诊断请求的原文，按收到的顺序排列。
fn pulls(trace: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(trace).unwrap_or_default();
    let lines = text
        .lines()
        .filter(|line| line.contains(r#""textDocument/diagnostic""#));
    lines.map(str::to_owned).collect()
}

/// 推进防抖计时，等到拉取请求都已应答并处理。
fn settle(app: &mut App) {
    idle(app);
    wait_for(app, |app| !app.lsp_pulls_waiting());
}

/// 返回当前文档的诊断范围和说明。
fn pulled(app: &App) -> Vec<(std::ops::Range<usize>, String)> {
    let doc = app.editor.active().unwrap();
    let items = doc.lsp_diagnostics(0..usize::MAX);
    items
        .map(|(range, item)| (range, item.message.clone()))
        .collect()
}

/// 声明拉取诊断的服务器（见 `SERVER` 的 `pull`）在文档打开后收到请求，完整结果成为文档的诊断。
/// 编辑后的请求带上前次结果的标识，服务器答复未变时诊断保留。服务器要求刷新诊断时客户端答复
/// 空结果并重新请求，新的完整结果替换原来的诊断。
#[test]
fn pulled_diagnostics_survive_an_unchanged_report_and_follow_a_refresh() {
    let (mut app, dir, trace) = start_mode("lsp-pull", "pull");
    let id = app.editor.active().unwrap().id;
    settle(&mut app);
    assert_eq!(pulled(&app), [(3..7, "Pulled problem".to_owned())]);
    let first = pulls(&trace);
    assert_eq!(first.len(), 1);
    assert!(first[0].contains(r#""identifier":"fake""#));
    assert!(!first[0].contains("previousResultId"));

    app.jump_to(1, 0, 0);
    app.run(winc_editor::Command::Insert("x".into()));
    settle(&mut app);
    let asked = pulls(&trace);
    assert_eq!(asked.len(), 2);
    assert!(asked[1].contains(r#""previousResultId":"r1""#));
    assert_eq!(pulled(&app), [(3..7, "Pulled problem".to_owned())]);

    app.lsp_saved(id);
    wait_for(&mut app, |app| app.lsp_pulls_waiting());
    settle(&mut app);
    assert_eq!(pulled(&app), [(3..7, "Pulled again".to_owned())]);
    let text = std::fs::read_to_string(&trace).unwrap();
    assert!(text.contains(r#"{"jsonrpc":"2.0","id":"refresh-1","result":null}"#));
    let asked = pulls(&trace);
    assert_eq!(asked.len(), 3);
    assert!(asked[2].contains(r#""previousResultId":"r1""#));
    finish_server_fixture(app, dir);
}

/// 不接收文档改动通知的服务器（`SyncKind::None`）在保存后发布携带自增版本号的诊断应正常显示，
/// 文档未修改时其工作区编辑可正常应用，存在未保存修改时拒绝应用。
#[test]
fn unsynced_servers_publish_diagnostics_and_apply_saved_edits() {
    let (mut app, dir, trace) = start_mode("lsp-nosync", "nosync");
    let id = app.editor.active().unwrap().id;
    app.lsp_saved(id);
    wait_for(&mut app, |app| {
        pulled(app) == [(3..7, "Saved problem".to_owned())]
    });

    // 文档尚未修改：服务器携带自增版本号的工作区编辑可以正常应用。
    app.jump_to(0, 7, 0);
    paint(&mut app);
    show_actions(&mut app);
    app.run_menu_command(MenuCommand::LspApplyAction(0));
    wait_for(&mut app, |app| text(app).starts_with("fn fixed("));

    // 上述编辑后文档已含未保存修改：不接收改动的服务器再次发来的编辑被拒绝。
    show_actions(&mut app);
    app.run_menu_command(MenuCommand::LspApplyAction(0));
    wait_for(&mut app, |_| {
        std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .contains(r#""applied":false"#)
    });
    assert!(text(&app).starts_with("fn fixed("));
    finish_server_fixture(app, dir);
}
