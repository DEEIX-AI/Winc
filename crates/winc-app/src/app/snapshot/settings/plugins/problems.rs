//! 插件命令的诊断发布及其与服务器诊断的并存测试。

use winc_config::plugin::Permission;
use winc_lsp::{Diagnostic, Position, PositionEncoding, Range, Severity, SyncKind};

use super::*;
use crate::app::plugins::problems::{PluginProblemRun, PluginProblemsResult};
use crate::app::terminal::run::RunEntry;

/// 把标准输出 `stdout` 和标准错误 `stderr` 交给 `run` 匹配，返回结果。
fn collect(run: PluginProblemRun, stdout: &str, stderr: &str) -> PluginProblemsResult {
    run.push(0, stdout.as_bytes());
    run.push(1, stderr.as_bytes());
    run.finish()
}

#[test]
fn plugin_command_problems_replace_only_their_previous_diagnostics() {
    let dir = search_folder("plugin-command-problems");
    let root = dir.join("plugins");
    manifest(
        &root,
        "example",
        r#"{
            "id":"example","name":"Example checker","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{"commands":[{
                "id":"check","title":"Check","command":"checker","in":"background","cwd":"src",
                "problemPattern":{
                    "regexp":"^([^|]+)\\|(\\d+)\\|(\\d+)\\|(\\d+)\\|([^|]+)\\|([^|]+)\\|(.*)$",
                    "file":1,"line":2,"column":3,"endColumn":4,"severity":5,"code":6,"message":7
                }
            }]}
        }"#,
    );
    let src = dir.join("src");
    winc_backend::fs::create_dir_all(&src).unwrap();
    let file = src.join("a.txt");
    winc_backend::fs::write(&file, b"first\nsecond line\n").unwrap();
    let mut app = app_with(&dir, false);
    app.editor.open(&file);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("example".into(), true);
    app.state
        .approve_plugin("example", "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    let command = app.plugin_command(0).unwrap();
    let entry = RunEntry {
        config: command.command.run.clone(),
        folder: dir.clone(),
        detected: false,
        plugin: Some(Box::new(command.clone())),
    };

    let first = app.begin_plugin_problems(&entry).unwrap();
    let first = collect(first, "", "\x1b[31ma.txt|2|2|5|WARN|W12|Check this\x1b[0m");
    assert_eq!(first.count(), 1);
    app.finish_plugin_problems(first);
    let doc = app.editor.active_mut().unwrap();
    assert!(!doc.lsp_attached());
    let (range, item) = doc.diagnostics(0..2).next().unwrap();
    assert_eq!(range, 7..10);
    assert_eq!(item.severity, Some(Severity::Warning));
    assert_eq!(item.code.as_deref(), Some("W12"));
    assert_eq!(item.source.as_deref(), Some("Example checker"));
    assert_eq!(item.message, "Check this");

    let point = Position {
        line: 0,
        character: 0,
    };
    let server_item = Diagnostic {
        range: Range {
            start: point,
            end: point,
        },
        severity: Some(Severity::Error),
        message: "Server error".into(),
        source: Some("Server".into()),
        code: None,
        tags: Default::default(),
    };
    doc.attach_lsp(1, PositionEncoding::Utf32, SyncKind::None)
        .unwrap();
    assert!(doc.set_lsp_diagnostics(1, doc.revision, vec![server_item]));
    assert_eq!(doc.diagnostics(0..2).count(), 2);

    let older = app.begin_plugin_problems(&entry).unwrap();
    let newer = app.begin_plugin_problems(&entry).unwrap();
    app.finish_plugin_problems(collect(newer, "a.txt|1|2|3|note|N20|A note", ""));
    app.finish_plugin_problems(collect(older, "", "a.txt|2|1|2|error|E12|Old result"));
    let doc = app.editor.active().unwrap();
    let diagnostic = doc.plugin_diagnostics(0..2).next().unwrap();
    assert_eq!(diagnostic.0, 1..2);
    assert_eq!(diagnostic.1.severity, Some(Severity::Information));
    assert_eq!(doc.diagnostics(0..2).count(), 2);

    let clear = app.begin_plugin_problems(&entry).unwrap();
    app.finish_plugin_problems(collect(clear, "No problems", ""));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.diagnostics(0..2).count(), 1);
    assert_eq!(
        doc.lsp_diagnostics(0..2).next().unwrap().1.message,
        "Server error"
    );

    let last = app.begin_plugin_problems(&entry).unwrap();
    app.finish_plugin_problems(collect(last, "a.txt|1|2|3|hint|H12|Current", ""));
    assert_eq!(app.editor.active().unwrap().diagnostics(0..2).count(), 2);
    let late = app.begin_plugin_problems(&entry).unwrap();
    app.config.plugins_active.insert("example".into(), false);
    app.refresh_plugins();
    assert_eq!(app.editor.active().unwrap().diagnostics(0..2).count(), 1);
    app.finish_plugin_problems(collect(late, "a.txt|1|2|3|hint|H12|Disabled", ""));
    assert_eq!(app.editor.active().unwrap().diagnostics(0..2).count(), 1);
    delete_for_test(&dir).unwrap();
}

#[test]
fn terminal_commands_run_in_the_background_publish_problems_when_the_terminal_is_off() {
    let dir = search_folder("plugin-terminal-problems");
    let root = dir.join("plugins");
    manifest(
        &root,
        "example",
        r#"{
            "id":"example","name":"Example runner","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{"commands":[{
                "id":"run","title":"Run","command":"runner","in":"terminal",
                "problemPattern":{"regexp":"^(.+):(\\d+): (.*)$","file":1,"line":2,"message":3}
            }]}
        }"#,
    );
    let file = dir.join("a.txt");
    winc_backend::fs::write(&file, b"first\nsecond\n").unwrap();
    let mut app = app_with(&dir, false);
    app.editor.open(&file);
    app.config.terminal_enabled = Some(false);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("example".into(), true);
    app.state
        .approve_plugin("example", "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));

    assert!(app.run_plugin_command(0));
    let run = app.plugin_command_runs.background.pop_front().unwrap();
    let problems = run.problems.expect("后台运行的终端命令应发布诊断");
    let problems = collect(problems, "", "a.txt:2: broken");
    assert_eq!(problems.count(), 1);
    app.finish_plugin_problems(problems);
    let doc = app.editor.active_mut().unwrap();
    assert_eq!(doc.diagnostics(0..2).next().unwrap().1.message, "broken");
}

#[test]
fn plugin_problem_columns_count_bytes() {
    let dir = search_folder("plugin-problem-bytes");
    let root = dir.join("plugins");
    manifest(
        &root,
        "bytes",
        r#"{
            "id":"bytes","name":"Bytes","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],
            "contributes":{"commands":[{
                "id":"check","title":"Check","command":"checker","in":"background",
                "problemPattern":{"regexp":"^([^:]+):(\\d+):(\\d+):(\\d+):(.*)$",
                    "file":1,"line":2,"column":3,"endColumn":4,"message":5}
            }]}
        }"#,
    );
    let file = dir.join("a.txt");
    winc_backend::fs::write(&file, "界面 xy\n".as_bytes()).unwrap();
    let mut app = app_with(&dir, false);
    app.editor.open(&file);
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("bytes".into(), true);
    app.state
        .approve_plugin("bytes", "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    let command = app.plugin_command(0).unwrap();
    let entry = RunEntry {
        config: command.command.run.clone(),
        folder: dir.clone(),
        detected: false,
        plugin: Some(Box::new(command.clone())),
    };

    let run = app.begin_plugin_problems(&entry).unwrap();
    // 一行分两次读到时仍按整行匹配。
    run.push(0, b"a.txt:1:8:10:at x\na.txt:1:");
    run.push(0, b"2:3:inside\n");
    app.finish_plugin_problems(run.finish());
    let doc = app.editor.active().unwrap();
    let ranges: Vec<_> = doc.diagnostics(0..8).map(|(range, _)| range).collect();
    assert_eq!(ranges, [0..0, 3..5]);
    delete_for_test(&dir).unwrap();
}
