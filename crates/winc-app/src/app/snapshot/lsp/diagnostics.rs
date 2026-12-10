//! 诊断的显示：概览标尺上的标记、未使用与弃用的文字样式，以及合并悬停说明和快速修复的
//! 诊断卡片。

use super::interactive::idle;
use super::*;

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
    let (mut app, dir, key, trace) = server_app("lsp-pull", false);
    let uri = key.args[0].to_string_lossy();
    let program = key.program.display();
    let command = format!("\"{program}\" \"{uri}\" \"{}\" pull", trace.display());
    app.config.lsp_commands.insert("rust".into(), vec![command]);
    app.config.lsp_auto_start = Some(true);
    app.forget_lsp_probes();
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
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
