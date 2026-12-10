//! 终端面板的测试：与编辑区分配空间、焦点、拖动改高度、终端里生效的快捷键、多个标签、翻回滚、
//! 选字和复制、查找、绘制结果，以及（手动运行的）连上真实的辅助进程执行命令。

mod blocks;
mod docks;
mod editor;
mod find;
mod groups;
mod input;
mod outputs;
mod resize;
mod run;
mod shortcuts;
mod tabs;

use super::editor::navigation::press;
use super::*;
use crate::app::terminal::{self, TermTab};
use crate::keymap::KeyCode::Char;
use winc_pty::protocol::FromHelper;

/// 本地仿真按开启 shell 集成处理时，集成脚本在 OSC 133 标记中带回的随机数。
///
/// 取 16 位十六进制字符：协议要求命令行带回集成脚本启动时收到的值，长度不影响解析，用固定值即可。
const NONCE: &str = "0123456789abcdef";

/// 打开终端面板，屏幕内容是本地终端仿真读入 `bytes` 之后的结果（不启动辅助进程）。
pub(super) fn show_terminal(app: &mut App, bytes: &str) -> winc_pty::Terminal {
    app.config.terminal_enabled = Some(true);
    app.terminal.primary.open = true;
    app.terminal.height = terminal::DEFAULT_HEIGHT;
    app.relayout();
    let term = add_tab(app, "zsh", bytes);
    app.focus = Focus::Terminal;
    term
}

/// 新开一个本地仿真的标签并切换到它，返回该仿真。
///
/// 测试用返回的仿真响应取历史行的请求，见 [`serve`]。
pub(super) fn add_tab(app: &mut App, process: &str, bytes: &str) -> winc_pty::Terminal {
    let size = app.terminal_size();
    let mut term = winc_pty::Terminal::new(usize::from(size.cols), usize::from(size.rows), 1000);
    term.set_nonce(NONCE.into());
    term.feed(bytes.as_bytes());
    let id = app.terminal.tabs.len() as u16 + 1;
    let mut tab = TermTab::new(id, size);
    tab.apply(term.take_frame().unwrap());
    tab.process = process.into();
    app.terminal.tabs.push(tab);
    app.terminal.active = app.terminal.tabs.len() - 1;
    term
}

/// 测试里没有辅助进程：正在看的标签缺少历史行时，从本地仿真中取出补上，等同于收到辅助进程的
/// 回答。
pub(super) fn serve(app: &mut App, term: &winc_pty::Terminal) {
    let tab = app.terminal.tab_mut().unwrap();
    if let Some((start, end)) = tab.missing() {
        let (start, lines) = term.history(start, end);
        tab.store_history(start, lines);
    }
}

/// 网格上第 `row` 行第 `col` 格的中心。
pub(super) fn cell_center(app: &App, row: usize, col: usize) -> (f32, f32) {
    let grid = app.terminal_grid();
    (
        grid.x + (col as f32 + 0.5) * app.metrics.terminal_cell,
        grid.y + (row as f32 + 0.5) * app.fonts.terminal_line_height,
    )
}

pub(super) use super::click;

#[test]
fn only_command_shortcuts_reach_past_the_terminal() {
    crate::app::snapshot::use_vscode_keys();
    let dir = sample_folder("terminal-keys");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");

    // 编辑类的命令改的是看不见的文档，交给终端：⌘Z（其他系统 Ctrl+Z）不撤销编辑区。
    assert!(!press(&mut app, &["cmd"], Char('z')));
    if cfg!(target_os = "macos") {
        // ⌃ 组合交给 shell：⌃⇧G（显示提交）在终端里不是快捷键。
        assert!(!press(&mut app, &["ctrl", "shift"], Char('g')));
        // 其余带 ⌘ 的全局快捷键仍然生效：⌘B 收起侧栏。
        let shown = app.panels.sidebar.visible;
        assert!(press(&mut app, &["cmd"], Char('b')));
        assert_ne!(app.panels.sidebar.visible, shown);
        assert_eq!(app.focus, Focus::Terminal, "收起侧栏不动终端的焦点");
    } else {
        // 单按 Ctrl 的组合交给 shell：Ctrl+B（收起侧栏）在终端里不是快捷键。
        assert!(!press(&mut app, &["ctrl"], Char('b')));
        // 带 Ctrl+Shift 的全局快捷键仍然生效：Ctrl+Shift+E 显示文件树（焦点随之到文件树）。
        app.panels.sidebar.view = SidebarView::Search;
        assert!(press(&mut app, &["ctrl", "shift"], Char('e')));
        assert_eq!(app.panels.sidebar.view, SidebarView::Files);
        app.focus = Focus::Terminal;
    }
    // ⌘K（其他系统 Ctrl+Shift+K）在终端里是清屏，不是组合键的第一段。
    assert!(press(&mut app, &["term"], Char('k')));
    assert!(app.pending_chord.is_none());

    // ⌃` 在终端里也认：焦点在终端时收起面板，焦点回编辑区；再按一次又打开。
    assert!(press(&mut app, &["ctrl"], Char('`')));
    assert!(!app.terminal.primary.open);
    assert_eq!(app.focus, Focus::Editor);
    assert!(press(&mut app, &["ctrl"], Char('`')));
    assert!(app.terminal.primary.open);
    assert_eq!(app.focus, Focus::Terminal);

    // 模块关着时 ⌃` 不是快捷键，什么也不发生。
    app.stop_terminal();
    app.config.terminal_enabled = Some(false);
    assert!(!press(&mut app, &["ctrl"], Char('`')));
    assert!(!app.terminal.primary.open);
    assert_eq!(app.layout.terminal.h, 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 把各终端按面板算出的最新尺寸记为已稳定满 `RESIZE_SETTLE`，并重新同步：代替等待。
pub(super) fn settle_terminal_size(app: &mut App) {
    // 先同步一次，记下按面板算出的最新尺寸。
    app.sync_terminal();
    let settle = crate::app::terminal::RESIZE_SETTLE;
    let mut backdate = |tab: &mut terminal::TermTab| {
        if let Some((_, at)) = &mut tab.settling {
            *at = at.checked_sub(settle).unwrap_or(*at);
        }
    };
    let groups = app.terminal.groups.iter_mut().map(|group| &mut group.tabs);
    for tabs in std::iter::once(&mut app.terminal.tabs).chain(groups) {
        for tab in tabs {
            backdate(tab);
            if let Some(split) = &mut tab.split {
                split.others.iter_mut().for_each(&mut backdate);
            }
        }
    }
    app.sync_terminal();
}

#[test]
fn only_the_tab_in_view_reflows_when_the_width_changes() {
    let dir = sample_folder("terminal-resize-hidden");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    add_tab(&mut app, "zsh", "$ ");
    let log = app.attach_recording_helper(&dir);
    let resized = |app: &App| {
        (app.sent_to_helper(&log).iter())
            .filter_map(|m| match m {
                winc_pty::protocol::ToHelper::Resize { tab, size } => Some((*tab, size.cols)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (first, second) = (app.terminal.tabs[0].id, app.terminal.tabs[1].id);
    let before = app.terminal_size().cols;

    // 改宽度要重排整个回滚缓冲：只改正在看的第二个标签，第一个在后台不重排。
    app.toggle_sidebar();
    app.relayout();
    let cols = app.terminal_size().cols;
    assert_ne!(cols, before);
    assert_eq!(resized(&app), [(second, cols)]);
    assert_eq!(app.terminal.tabs[0].size.cols, before);

    // 切过去时再改。
    app.activate_terminal_tab(0);
    app.relayout();
    assert_eq!(resized(&app), [(second, cols), (first, cols)]);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 回归：远端主机的集成脚本和 shell 列表尚未准备完时恢复终端标签。
#[cfg(unix)]
#[test]
fn restored_remote_tabs_wait_for_the_shell_setup() {
    use crate::app::remote;
    use crate::app::terminal::shells::ShellChoice;
    use std::os::unix::ffi::OsStrExt;
    use winc_pty::protocol::ToHelper;
    let dir = sample_folder("terminal-remote-setup");
    let mut app = app_with(&dir.join("short.rs"), true);
    app.config.terminal_enabled = Some(true);
    app.terminal.primary.open = true;
    app.terminal.height = terminal::DEFAULT_HEIGHT;
    let log = app.attach_recording_helper(&dir);
    let started = |app: &App| -> Vec<String> {
        let sent = app.sent_to_helper(&log);
        let commands = sent.iter().filter_map(|m| match m {
            ToHelper::Spawn { args, .. } => args.last(),
            _ => None,
        });
        commands
            .map(|command| String::from_utf8_lossy(command).into_owned())
            .collect()
    };
    let restore = |app: &mut App, host: &str| {
        let target = winc_backend::Target::new(host).unwrap();
        let folder = winc_backend::virtual_path(&target, b"/srv");
        app.terminal
            .want
            .push(folder.as_os_str().as_bytes().to_vec());
        app.terminal.want_shells = vec![Some("/usr/bin/fish".to_owned())];
        let setup = remote::Setup::begin(&target, None);
        app.relayout();
        (target, setup)
    };

    let (host, setup) = restore(&mut app, "me@setup-host");
    assert_eq!(started(&app), [""; 0]);
    assert_eq!(app.terminal.want.len(), 1);
    // 等待期间面板中有一行说明。
    let shot = |app: &mut App| {
        paint(app);
        let renderer = app.frame.renderer.as_ref().unwrap();
        renderer.snapshot().unwrap().pixels.clone()
    };
    let waiting = shot(&mut app);
    let want = std::mem::take(&mut app.terminal.want);
    assert_ne!(shot(&mut app), waiting);
    app.terminal.want = want;
    remote::set_shell_ready(&host, true);
    let fish = ShellChoice {
        name: "fish".into(),
        command: "/usr/bin/fish".into(),
    };
    remote::set_shells(&host, vec![fish]);
    drop(setup);
    app.relayout();
    let commands = started(&app);
    assert_eq!(commands.len(), 1);
    assert!(
        commands[0].contains(winc_pty::scripts::REMOTE_DIR),
        "{commands:?}"
    );
    assert!(commands[0].contains("/usr/bin/fish"), "{commands:?}");
    let shell = app.terminal.tab().unwrap().shell.as_deref();
    assert_eq!(shell, Some("/usr/bin/fish"));

    let (_, setup) = restore(&mut app, "me@setup-failed");
    assert_eq!(started(&app).len(), 1);
    drop(setup);
    app.relayout();
    assert_eq!(started(&app)[1], "cd '/srv' && exec $SHELL -l");
}
