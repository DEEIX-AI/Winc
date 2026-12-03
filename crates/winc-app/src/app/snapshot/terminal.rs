//! 终端面板的测试：与编辑区分配空间、焦点、拖动改高度、终端里生效的快捷键、多个标签、翻回滚、
//! 选字和复制、查找、绘制结果，以及（手动运行的）连上真实的辅助进程执行命令。

mod blocks;
mod docks;
mod editor;
mod find;
mod groups;
mod input;
mod python;
mod reopen;
mod resize;
mod run;
mod shortcuts;
mod sidebar;
mod tabs;

use super::editor::navigation::press;
use super::*;
use crate::app::terminal::{self, TermTab};
use crate::keymap::KeyCode::Char;
use winc_pty::protocol::{Event, FromHelper};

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
fn only_messages_for_what_is_shown_need_a_repaint() {
    let dir = sample_folder("terminal-shown");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "");
    add_tab(&mut app, "bash", "");
    let tabs: Vec<u16> = app.terminal.tabs.iter().map(|tab| tab.id).collect();
    let (hidden, active) = (tabs[0], tabs[1]);
    let blocks = |tab| FromHelper::Blocks {
        tab,
        blocks: Vec::new(),
        early: false,
    };
    let t = &app.terminal;
    assert!(t.message_is_shown(&blocks(active)));
    assert!(!t.message_is_shown(&blocks(hidden)));
    let bell = FromHelper::Event {
        tab: active,
        event: Event::Bell,
    };
    assert!(!t.message_is_shown(&bell));

    // 面板收起后，正在看的标签也不显示。
    app.terminal.primary.open = false;
    assert!(!app.terminal.message_is_shown(&blocks(active)));
}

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

#[test]
fn tabs_switch_close_and_take_the_panel_with_the_last_one() {
    let dir = sample_folder("terminal-tabs");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "one");
    let _ = add_tab(&mut app, "cargo", "two");
    let _ = add_tab(&mut app, "vim", "three");
    assert_eq!(app.terminal.active, 2);

    // ⌘⇧] 和 ⌘⇧[（其他系统 Ctrl+Shift+]、Ctrl+Shift+[）在终端里切终端的标签，到头绕回去；
    // 编辑区的标签不动。
    let step = |app: &mut App, next: bool| {
        press(app, &["cmd", "shift"], Char(if next { ']' } else { '[' }))
    };
    let doc = app.editor.active;
    assert!(step(&mut app, true));
    assert_eq!(app.terminal.active, 0);
    assert!(step(&mut app, false));
    assert_eq!(app.terminal.active, 2);
    assert_eq!(app.editor.active, doc);

    // 点标签栏上的标签和关闭按钮。
    paint(&mut app);
    let hit = |app: &App, want: terminal::HeaderHit| {
        let rect = app
            .hits
            .terminal
            .iter()
            .find(|(_, h)| *h == want)
            .unwrap()
            .0;
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    let at = hit(&app, terminal::HeaderHit::Tab(1));
    click(&mut app, at);
    assert_eq!(app.terminal.active, 1);
    paint(&mut app);
    let at = hit(&app, terminal::HeaderHit::Close(1));
    click(&mut app, at);
    let names: Vec<&str> = app.terminal.tabs.iter().map(|t| t.label()).collect();
    assert_eq!(names, ["zsh", "vim"]);
    assert_eq!(app.terminal.active, 1);

    // ⌘W（其他系统 Ctrl+Shift+W）关终端的标签，不关编辑区的；最后一个关了面板收起，焦点回
    // 编辑区。
    let documents = app.editor.documents.len();
    assert!(press(&mut app, &["term"], Char('w')));
    assert!(press(&mut app, &["term"], Char('w')));
    assert_eq!(app.editor.documents.len(), documents);
    assert!(app.terminal.tabs.is_empty());
    assert!(!app.terminal.primary.open);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.layout.terminal.h, 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dragging_selects_and_command_c_copies() {
    let dir = sample_folder("terminal-select");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(
        &mut app,
        "$ cargo build\r\nerror: src/main.rs:12:5 failed\r\n$ ",
    );
    paint(&mut app);

    // 从第 0 行第 2 格拖到第 1 行第 4 格（按两格之间的缝隙判定）。
    let (x0, y0) = cell_center(&app, 0, 2);
    let (x1, y1) = cell_center(&app, 1, 4);
    app.on_mouse_move(x0 - app.metrics.terminal_cell / 2.0, y0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x1 + app.metrics.terminal_cell / 2.0, y1);
    app.on_mouse_up(MouseButton::Left);
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(app.clipboard.copied.as_deref(), Some("cargo build\nerror"));

    // 双击选中整个 `文件:行:列`。
    let at = cell_center(&app, 1, 12);
    double_click(&mut app, at);
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(app.clipboard.copied.as_deref(), Some("src/main.rs:12:5"));

    // 三击选中整行；单击清掉选区，⌘C 什么也不复制。
    click(&mut app, at);
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("error: src/main.rs:12:5 failed")
    );
    let blank = cell_center(&app, 2, 0);
    click(&mut app, blank);
    assert!(app.terminal.tab().unwrap().selection.is_none());

    // ⌘A 选中全部。
    assert!(press(&mut app, &["term"], Char('a')));
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("$ cargo build\nerror: src/main.rs:12:5 failed\n$")
    );
    paint(&mut app);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "截图，手动运行"]
fn snapshot_terminal() {
    let dir = sample_folder("terminal-shot");
    let screen = concat!(
        "\x1b[1;32m➜\x1b[0m  \x1b[36mwinc\x1b[0m \x1b[34mgit:(\x1b[31mmain\x1b[34m)\x1b[0m ls\r\n",
        "Cargo.toml  \x1b[35mlink\x1b[0m@  README.md  \x1b[31mrun.sh\x1b[0m*  \x1b[1;34msrc\x1b[0m/\r\n",
        "\x1b[1;31merror\x1b[0m\x1b[1m: 未找到文件\x1b[0m \x1b[4msrc/main.rs\x1b[0m:\x1b[33m12\x1b[0m:5\r\n",
        "\x1b[38;5;208m256 色\x1b[0m \x1b[38;2;120;200;255m真彩色\x1b[0m \x1b[7m 反色 \x1b[0m ",
        "\x1b[2m淡色\x1b[0m \x1b[3m斜体\x1b[0m \x1b[9m删除线\x1b[0m \x1b[4:3;58;5;1m波浪线\x1b[0m\r\n",
        "\x1b[42;30m 全部通过 \x1b[0m 731 passed\r\n",
        "\x1b[1;32m➜\x1b[0m  \x1b[36mwinc\x1b[0m echo 中文和 emoji 😀 ",
        // emoji 序列各占两格：变体选择符、肤色、连接符连起来的组合、国旗。
        "❤\u{fe0f} 👍\u{1f3fd} 👨\u{200d}👩\u{200d}👧 🇨🇳|",
    );
    for dark in [false, true] {
        let mut app = app_with(&dir.join("short.rs"), dark);
        show_terminal(&mut app, screen);
        let _ = add_tab(&mut app, "cargo", screen);
        let _ = add_tab(&mut app, "htop", screen);
        app.terminal.active = 0;
        if let Some(tab) = app.terminal.tab_mut() {
            use crate::app::terminal::{Point, Selection, Unit};
            let line = tab.top() + 1;
            tab.selection = Some(Selection {
                anchor: Point { line, col: 0 },
                head: Point { line, col: 10 },
                unit: Unit::Char,
            });
        }
        let theme = if dark { "dark" } else { "light" };
        shoot(&mut app, &format!("terminal-{theme}"));
        app.focus = Focus::Editor;
        shoot(&mut app, &format!("terminal-unfocused-{theme}"));

        // 终端单独的字体和字号，编辑区不变；新标签按新的网格尺寸建立。
        app.config.terminal_font = Some("Courier New".to_owned());
        app.config.terminal_size = Some(15.0);
        app.apply_fonts().unwrap();
        let _ = add_tab(&mut app, "zsh", screen);
        shoot(&mut app, &format!("terminal-font-{theme}"));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 连上真实的辅助进程：在登录 shell 中执行一条命令，等待输出出现在面板里。
///
/// 需要先构建辅助进程，并用 `WINC_PTY` 指向它：
///
/// ```text
/// cargo build -p winc-pty
/// WINC_PTY=$PWD/target/debug/winc-pty cargo test -p winc-app terminal_runs -- --ignored
/// ```
#[test]
#[ignore = "要先构建 winc-pty，见上面的说明"]
fn terminal_runs_a_command_in_the_login_shell() {
    let dir = sample_folder("terminal-live");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.terminal_enabled = Some(true);
    app.toggle_terminal();
    assert!(app.terminal.error.is_none(), "{:?}", app.terminal.error);

    let screen = |app: &App| {
        app.terminal.tab().map_or_else(String::new, |tab| {
            let lines: Vec<&str> = tab.rows.iter().map(winc_pty::Line::trimmed).collect();
            lines.join("\n")
        })
    };
    let wait = |app: &mut App, done: &dyn Fn(&App) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !done(app) {
            assert!(
                std::time::Instant::now() < deadline,
                "等太久了，屏幕上是：\n{}",
                screen(app)
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
            // 测试里没有事件循环：自行收取消息、绘制一帧、分配时间额度。
            app.poll_terminal();
            paint(app);
            app.after_terminal_frame();
        }
    };
    wait(&mut app, &|app| app.terminal.tab().is_some());
    app.terminal_input(b"echo winc-$((6*7))\r".to_vec());
    wait(&mut app, &|app| screen(app).contains("winc-42"));
    // shell 集成（登录 shell 是 zsh、bash、fish 时注入）：这条命令成了一个成功结束的块。
    let shell = std::env::var("SHELL").unwrap_or_default();
    if ["zsh", "bash", "fish"].iter().any(|s| shell.ends_with(s)) {
        wait(&mut app, &|app| {
            app.terminal
                .tab()
                .unwrap()
                .blocks
                .iter()
                .any(|b| b.text == "echo winc-$((6*7))" && b.exit == Some(0))
        });
    }
    // 刷出一屏以上的输出后往上翻：缺的历史行向辅助进程请求，返回后即可见。
    app.terminal_input(b"seq 1 300\r".to_vec());
    // 等单独一行的 300（命令本身也带着「300」）：回显不算，输出到了才往上翻。
    wait(&mut app, &|app| screen(app).lines().any(|l| l == "300"));
    app.scroll_terminal(150);
    wait(&mut app, &|app| {
        let tab = app.terminal.tab().unwrap();
        (0..tab.rows.len() as u64).all(|r| tab.line(tab.top() + r).is_some())
    });
    let tab = app.terminal.tab().unwrap();
    let top: u32 = tab.line(tab.top()).unwrap().trimmed().parse().unwrap();
    assert!(top < 300 - tab.rows.len() as u32, "{top}");

    // 第二个标签：新的 shell，切回第一个还在。
    app.new_terminal_tab();
    wait(&mut app, &|app| app.terminal.tabs.len() == 2);
    app.terminal_input(b"echo second-$((1+1))\r".to_vec());
    wait(&mut app, &|app| screen(app).contains("second-2"));
    app.activate_terminal_tab(0);
    app.terminal_input(b"exit\r".to_vec());
    wait(&mut app, &|app| {
        app.terminal.tab().is_some_and(|t| t.ended.is_some())
    });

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

/// 拖动分隔条改面板高度：拖动期间不发新尺寸，辅助进程不重排、shell 不重画提示符，画面不闪；
/// 网格贴着面板下边，上面露出的历史行取来后不留空。松开并稳定后只发一次最终的尺寸，重排好的
/// 一帧回来时光标那一行不跳。
#[test]
fn dragging_the_divider_resizes_once_it_settles() {
    let dir = sample_folder("terminal-drag-resize");
    let mut app = app_with(&dir.join("short.rs"), false);
    let mut screen = String::new();
    for i in 0..40 {
        screen.push_str(&format!("line {i}\r\n"));
    }
    // 提示符下面还空着几行（清过屏下半截）：辅助进程重排时去掉这些空行。
    screen.push_str("\x1b[3A\x1b[J$ ");
    let mut term = show_terminal(&mut app, &screen);
    app.attach_idle_helper();
    paint(&mut app);
    let line = {
        let tab = app.terminal.tab().unwrap();
        tab.history.1 + u64::from(tab.cursor.row)
    };
    // 光标那一行在网格的第几行；网格上的历史行都已经有了（没有先空着的行）。
    let cursor_row = |app: &App| {
        let tab = app.terminal.tab().unwrap();
        let view = tab.view();
        for row in &view {
            if let terminal::ViewRow::Line(l) = row {
                assert!(tab.line(*l).is_some(), "第 {l} 行空着");
            }
        }
        view.iter()
            .position(|row| *row == terminal::ViewRow::Line(line))
            .expect("光标那一行在网格上")
    };

    // 往上拖高：网格贴着面板下边，最后一行的位置不动（零头留在上面）；尺寸一直不发。
    let gap = app.layout.terminal_divider;
    let (x, y) = (gap.x + 200.0, gap.y + gap.h / 2.0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    serve(&mut app, &term);
    let lh = app.fonts.terminal_line_height;
    let bottom = |app: &App| {
        let grid = terminal::grid_rect(app.layout.terminal, lh);
        grid.y + (grid.h / lh).floor() * lh
    };
    let (fixed, size) = (bottom(&app), app.terminal.tab().unwrap().size);
    for step in 1..=8 {
        app.on_mouse_move(x, y - 1.5 * lh * step as f32);
        assert!((bottom(&app) - fixed).abs() < 0.05, "第 {step} 步网格动了");
        serve(&mut app, &term);
        cursor_row(&app);
        let tab = app.terminal.tab().unwrap();
        assert_eq!(tab.size, size, "第 {step} 步就发了新尺寸");
        assert!(tab.resizing.is_none());
        paint(&mut app);
    }
    // 按住不动也不发：松开以前大小随时可能再变。
    settle_terminal_size(&mut app);
    assert_eq!(app.terminal.tab().unwrap().size, size);

    // 松开并稳定：发出最终的尺寸，只发一次。
    app.on_mouse_up(MouseButton::Left);
    settle_terminal_size(&mut app);
    let (id, sent) = {
        let tab = app.terminal.tab().unwrap();
        assert!(tab.resizing.is_some());
        assert_eq!(usize::from(tab.size.rows), tab.grid_rows());
        (tab.id, tab.size)
    };
    serve(&mut app, &term);
    let before = cursor_row(&app);
    term.resize(sent);
    let frame = term.take_frame().unwrap();
    app.terminal_message(winc_pty::protocol::FromHelper::Frame { tab: id, frame });
    serve(&mut app, &term);
    app.terminal_resize_tick(std::time::Instant::now());
    let tab = app.terminal.tab().unwrap();
    assert!(tab.resizing.is_none() && tab.size == sent, "只发一次");
    assert_eq!(cursor_row(&app), before, "帧回来时不跳");
    assert_eq!(
        cursor_row(&app),
        tab.grid_rows() - 1,
        "空行去掉了，提示符在最下面"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn shortcuts_in_the_terminal_fields_stay_with_the_terminal() {
    use super::editor::navigation::press;
    let dir = sample_folder("terminal-field-keys");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ echo hi\r\nhi\r\n$ ");
    app.open_terminal_find();
    app.edit_field(|f| f.insert("hi"));

    // 编辑用的快捷键作用于输入框：全选、复制以后清空，再粘贴回来。
    assert!(press(&mut app, &["term"], Char('a')));
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(app.clipboard.copied.as_deref(), Some("hi"));
    app.edit_field(|f| {
        f.set_text("");
        true
    });
    app.run_action(crate::keymap::Action::Paste);
    assert_eq!(app.terminal.find.as_ref().unwrap().field.text(), "hi");
    app.edit_field(|f| {
        f.select_all();
        false
    });
    // ⌘F 关闭查找条，焦点回到终端，不会转到编辑区的查找条。
    assert!(press(&mut app, &["term"], Char('f')));
    assert!(app.terminal.find.is_none());
    assert_eq!(app.focus, Focus::Terminal);
    // 再按一次打开。
    assert!(press(&mut app, &["term"], Char('f')));
    assert_eq!(app.focus, Focus::TerminalFind);
    // 查找条开着、焦点在终端时，⌘F 回到查找框并全选，不关闭。
    app.edit_field(|f| f.insert("hi"));
    app.focus = Focus::Terminal;
    assert!(press(&mut app, &["term"], Char('f')));
    assert_eq!(app.focus, Focus::TerminalFind);
    let find = app.terminal.find.as_ref().unwrap();
    assert_eq!(find.field.selection(), (0, 2));
    // ⌘W 关的是终端标签，编辑区的文件还开着。
    assert!(press(&mut app, &["term"], Char('w')));
    assert!(app.terminal.tabs.is_empty());
    assert_eq!(app.editor.documents.len(), 1);

    // 标签上改名字时也一样。
    show_terminal(&mut app, "$ ");
    app.open_terminal_rename(0);
    assert!(press(&mut app, &["term"], Char('a')));
    assert!(press(&mut app, &["term"], Char('w')));
    assert!(app.terminal.tabs.is_empty());
    assert_eq!(app.editor.documents.len(), 1);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_hidden_panel_does_not_keep_the_resize_timer_spinning() {
    let dir = sample_folder("terminal-resize-spin");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    // 改了尺寸、还在等那一帧时收起面板：过了期限以后不再返回过去的时刻（事件循环会空转）。
    app.terminal.resize_due = Some(Instant::now());
    app.set_terminal_open(false);
    let later = Instant::now() + std::time::Duration::from_secs(1);
    assert_eq!(app.terminal_resize_tick(later), None);
    assert_eq!(app.terminal.resize_due, None);
    std::fs::remove_dir_all(&dir).unwrap();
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

/// 能选的 shell 不止一个时才有下拉箭头；选中的 shell 用来启动，重新启动和现场都带着它。
#[test]
fn the_shell_menu_starts_the_chosen_shell_and_remembers_it() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use crate::app::terminal::shells::ShellChoice;
    use winc_pty::protocol::ToHelper;
    let dir = sample_folder("terminal-shells");
    let mut app = app_with(&dir.join("short.rs"), true);
    show_terminal(&mut app, "$ ");
    let log = app.attach_recording_helper(&dir);
    let has_menu = |app: &App| {
        let hits = &app.hits.terminal;
        hits.iter()
            .any(|(_, h)| *h == terminal::HeaderHit::ShellMenu)
    };
    let choice = |name: &str| ShellChoice {
        name: name.to_owned(),
        command: format!("/bin/{name}"),
    };

    // 只有一个可选时不显示。
    app.terminal.shells = vec![choice("zsh")];
    paint(&mut app);
    assert!(!has_menu(&app));

    app.terminal.shells = vec![choice("zsh"), choice("bash")];
    paint(&mut app);
    assert!(has_menu(&app));

    // 菜单列出两个，第二个的副标题是启动命令。
    let menu = (app.hits.terminal.iter())
        .find(|(_, h)| *h == terminal::HeaderHit::ShellMenu)
        .unwrap()
        .0;
    // 尺寸和间距与标签栏上其他按钮相同。
    let new = (app.hits.terminal.iter())
        .find(|(_, h)| *h == terminal::HeaderHit::New)
        .unwrap()
        .0;
    assert_eq!(menu.w, crate::theme::BUTTON);
    assert_eq!(menu.x - new.right(), crate::theme::TAB_GAP);
    click(&mut app, (menu.x + menu.w / 2.0, menu.y + menu.h / 2.0));
    assert_eq!(
        app.overlays.menu_button,
        Some(crate::app::MenuButton::TerminalShells)
    );
    assert_eq!(
        app.overlays
            .context_menu
            .as_ref()
            .expect("弹出了菜单")
            .entries,
        [
            MenuEntry::Item(MenuCommand::NewTerminalShell(0), true),
            MenuEntry::Item(MenuCommand::NewTerminalShell(1), true),
        ]
    );
    let label = app.menu_label(MenuCommand::NewTerminalShell(1));
    assert_eq!(label.title, "bash");
    assert_eq!(label.subtitle.as_deref(), Some("/bin/bash"));

    // 选中第二个：用它启动。
    app.new_terminal_with_shell(1);
    app.relayout();
    let started = |app: &App, log: &std::path::Path, shell: &[u8]| {
        let sent = app.sent_to_helper(log);
        let spawns = sent
            .iter()
            .filter(|m| matches!(m, ToHelper::Spawn { program: Some(p), .. } if p == shell));
        spawns.count()
    };
    assert_eq!(started(&app, &log, b"/bin/bash"), 1);
    assert_eq!(
        app.terminal.tab().unwrap().shell.as_deref(),
        Some("/bin/bash")
    );

    // 现场记下：默认 shell 的是空的。
    let session = app.terminal_session_with_tabs(&[]).unwrap();
    assert_eq!(session.shells, ["", "/bin/bash"]);

    // 异常退出的标签留着，重新启动后还是这个 shell（正常退出的标签直接关闭）。
    let id = app.terminal.tab().unwrap().id;
    app.terminal_message(FromHelper::Exited { tab: id, code: 1 });
    app.restart_terminal_tab();
    app.relayout();
    assert_eq!(started(&app, &log, b"/bin/bash"), 2);
    assert_eq!(
        app.terminal.tab().unwrap().shell.as_deref(),
        Some("/bin/bash")
    );

    // ⌘T 仍然是默认 shell。
    app.new_terminal_tab();
    app.relayout();
    assert_eq!(app.terminal.tab().unwrap().shell, None);

    // 恢复现场：卸载了的 shell 改用默认的，不报启动失败。
    let mut restored = blank_app(true);
    restored.config.terminal_enabled = Some(true);
    restored.restore_terminal(&winc_config::TerminalSession {
        tabs: vec!["/tmp".into(), "/tmp".into()],
        shells: vec!["/bin/winc-no-such-shell".into(), "/bin/sh".into()],
        ..winc_config::TerminalSession::default()
    });
    let shells = &restored.terminal.want_shells;
    assert_eq!(shells[0], None);
    assert_eq!(shells[1].as_deref(), Some("/bin/sh"));

    // `terminal.shell` 是默认的，排在最前面，同名的不重复。
    app.config.terminal_shell = Some("/usr/local/bin/bash --norc".into());
    let list = app.terminal_shell_list();
    let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["bash", "zsh"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 拖选超出内容区时持续滚动，鼠标静止时同样滚动，到达顶部后停止。
#[test]
fn dragging_past_the_edge_keeps_scrolling() {
    let mut app = blank_app(true);
    let output: String = (1..=80).map(|i| format!("line {i}\r\n")).collect();
    let term = show_terminal(&mut app, &output);
    serve(&mut app, &term);
    paint(&mut app);
    let (x, y) = cell_center(&app, 3, 1);
    app.on_mouse_move(x, y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert!(!app.drag_autoscrolling());

    let top = app.terminal_view().y - 40.0;
    app.on_mouse_move(x, top);
    assert!(app.drag_autoscrolling());
    let (before, limit) = app.terminal.tab().unwrap().scroll_position();
    // 鼠标静止时下一帧继续滚动。
    app.continue_drag_scroll();
    let (after, _) = app.terminal.tab().unwrap().scroll_position();
    assert!(after > before, "{after} > {before}");

    // 到达顶部后不再请求绘制下一帧。
    app.terminal.tab_mut().unwrap().set_scroll_position(limit);
    assert!(!app.drag_autoscrolling());
    app.on_mouse_up(winit::event::MouseButton::Left);
}

/// ⌥ 单击只在 shell 等输入、点在光标那一行时生效，发相应次数的方向键。
#[test]
fn option_click_moves_the_shell_cursor_at_the_prompt() {
    use winc_pty::protocol::ToHelper;
    let dir = sample_folder("terminal-option-click");
    let mut app = blank_app(true);
    let prompt = format!("\x1b]133;A;{NONCE}\x07$ \x1b]133;B;{NONCE}\x07echo hi");
    show_terminal(&mut app, &prompt);
    let log = app.attach_recording_helper(&dir);
    paint(&mut app);
    app.terminal.tab_mut().unwrap().blocks = vec![winc_pty::protocol::Block {
        id: 1,
        ..Default::default()
    }];
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    let inputs = |app: &App| -> Vec<Vec<u8>> {
        let sent = app.sent_to_helper(&log);
        let bytes = sent.into_iter().filter_map(|m| match m {
            ToHelper::Input { bytes, .. } => Some(bytes),
            _ => None,
        });
        bytes.collect()
    };

    // 光标在第 9 格（行尾），点第 2 格：左移 7 次。
    let (x, y) = cell_center(&app, 0, 2);
    app.on_mouse_move(x - app.metrics.terminal_cell / 2.0 + 0.5, y);
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert_eq!(inputs(&app).concat(), b"\x1b[D".repeat(7));
    assert!(app.terminal.tab().unwrap().selection.is_none());

    // 命令在运行时不发。
    let tab = app.terminal.tab_mut().unwrap();
    tab.blocks[0].output = Some(1);
    let sent = inputs(&app).len();
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert_eq!(inputs(&app).len(), sent);
    std::fs::remove_dir_all(&dir).unwrap();
}
