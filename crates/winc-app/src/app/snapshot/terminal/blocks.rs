//! 终端命令块（shell 集成）的测试：色带、折起输出、⌘↑ ⌘↓ 跳转、吸顶的命令行、长命令结束时
//! 的提醒、F8 在报错之间跳转。
//!
//! 屏幕内容由本地终端仿真读入带 OSC 133 标记的输出生成，命令块从仿真中取出，与辅助进程发来的
//! 数据相同。

use super::*;
use super::{NONCE, show_terminal};
use crate::app::terminal::{self};

/// 一条命令：提示符、命令行、输出的几行、退出码，与集成脚本发出的一致。
fn command(cmd: &str, output: &[&str], exit: i32) -> String {
    let mut out = format!(
        "\x1b]133;A\x07$ \x1b]133;B\x07{cmd}\r\n\x1b]133;C;nonce={NONCE};cmdline_url={}\x07",
        cmd.replace(' ', "%20")
    );
    for line in output {
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str(&format!("\x1b]133;D;{exit}\x07"));
    out
}

/// 当前目录（OSC 7）。
fn cwd(dir: &std::path::Path) -> String {
    format!("\x1b]7;file://host{}\x07", dir.display())
}

/// 把仿真中的命令块交给正在看的标签，等同于收到辅助进程的消息。
fn sync_blocks(app: &mut App, term: &mut winc_pty::Terminal) {
    let id = app.terminal.tab().unwrap().id;
    if let Some(blocks) = term.take_blocks() {
        let last = blocks.iter().rev().find(|b| b.end.is_some()).cloned();
        app.terminal_blocks(id, blocks, false);
        // 代替辅助进程回答认报错要的输出。
        if let Some(block) = last {
            app.answer_run_output(term, &block);
        }
    }
}

fn tab(app: &App) -> &terminal::TermTab {
    app.terminal.tab().unwrap()
}

#[test]
fn f8_walks_the_errors_of_the_last_failed_command() {
    let dir = sample_folder("terminal-errors");
    let mut app = app_with(&dir.join("a.txt"), false);
    let screen = [
        cwd(&dir),
        command(
            "cargo build",
            &["error[E0425]: oops", "  --> src/main.rs:2:5", "   |"],
            101,
        ),
        command(
            "cargo test",
            &[
                "error: first",
                "  --> short.rs:3:1",
                "warning: missing.rs:1:1 is not there",
                "error: second",
                "  --> src/main.rs:1:4",
            ],
            101,
        ),
        // 没有找到结果的 `lsof` 也退出 1，但没有输出：F8 跳过它，仍找上面的 cargo test。
        command("lsof -i :30030", &[], 1),
        command("echo ok", &["ok"], 0),
        "\x1b]133;A\x07$ ".to_string(),
    ]
    .concat();
    let mut term = show_terminal(&mut app, &screen);
    sync_blocks(&mut app, &mut term);

    // F8：最后一条失败的是 cargo test，不存在的文件跳过。
    app.step_terminal_error(true);
    let nav = app.terminal.errors.as_ref().unwrap();
    assert_eq!(nav.spots.len(), 2);
    assert_eq!(nav.current, Some(0));
    assert_eq!(
        tab(&app).selected_text().unwrap().as_deref(),
        Some("short.rs:3:1")
    );
    app.step_terminal_error(true);
    assert_eq!(
        tab(&app).selected_text().unwrap().as_deref(),
        Some("src/main.rs:1:4")
    );
    // ⇧F8 往回，绕到头。
    app.step_terminal_error(false);
    app.step_terminal_error(false);
    assert_eq!(app.terminal.errors.as_ref().unwrap().current, Some(1));

    // ↩ 打开那个文件的那一行那一列。
    assert!(app.terminal_error_key(true));
    let doc = app.editor.active().unwrap();
    let opened = winc_config::files::canonicalize(doc.path.as_deref().unwrap()).unwrap();
    assert_eq!(
        opened,
        winc_config::files::canonicalize(dir.join("src/main.rs")).unwrap()
    );
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (0, 3));
    assert_eq!(app.focus, Focus::Editor);

    // 其他按键结束跳转，并仍然交给 shell。
    app.focus = Focus::Terminal;
    assert!(!app.terminal_error_key(false));
    assert!(app.terminal.errors.is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}
