//! 竖向终端标签的布局、滚动与拖动，及终端内容区域的隔离。

use super::*;
use crate::app::terminal::HeaderHit;
use crate::app::terminal::python::TermPython;

fn tab_hit(app: &App, index: usize) -> Rect {
    app.hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Tab(index))
        .unwrap()
        .0
}

#[test]
fn vertical_tabs_reorder_vertically_and_keep_rename_and_close() {
    let dir = sample_folder("terminal-vertical-drag");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.terminal_vertical_tabs = Some(true);
    show_terminal(&mut app, "$ ");
    add_tab(&mut app, "python", "$ ");
    add_tab(&mut app, "cargo", "$ ");
    paint(&mut app);
    let ids: Vec<_> = app.terminal.tabs.iter().map(|tab| tab.id).collect();
    let first = tab_hit(&app, 0);
    let at = (first.x + 16.0, first.y + first.h / 2.0);
    app.on_mouse_move(at.0, at.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(at.0 + 20.0, at.1);
    assert_eq!(app.terminal.active, 0);
    app.on_mouse_move(at.0, at.1 + first.h);
    paint(&mut app);
    assert_eq!(
        app.terminal
            .tabs
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [ids[1], ids[0], ids[2]]
    );
    assert_eq!(app.terminal.active, 1);
    app.on_mouse_up(MouseButton::Left);
    app.open_terminal_rename(1);
    paint(&mut app);
    let caret = app.ime.cursor.unwrap();
    let renamed = tab_hit(&app, 1);
    assert!(caret.x >= renamed.x && caret.right() <= renamed.right());
    app.edit_field(|field| field.insert("server"));
    app.finish_terminal_rename(true);
    assert_eq!(app.terminal.tabs[1].name, "server");
    app.close_terminal_tab(1);
    paint(&mut app);
    assert_eq!(app.terminal.tabs.len(), 2);
    assert!(app.dragged_terminal_tab().is_none());
    let last = tab_hit(&app, 1);
    app.on_mouse_move(last.x + 16.0, last.y + last.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(last.x + 16.0, last.bottom() + last.h);
    assert_eq!(app.dragged_terminal_tab().unwrap().1, last.y);
    app.on_mouse_up(MouseButton::Left);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn changing_tab_orientation_preserves_terminals_and_ends_the_old_drag() {
    let dir = sample_folder("terminal-tabs-orientation");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    add_tab(&mut app, "python", "$ ");
    paint(&mut app);
    let size = app.terminal_size();
    let ids: Vec<_> = app.terminal.tabs.iter().map(|tab| tab.id).collect();
    app.set_terminal_tab_position(true);
    paint(&mut app);
    assert!(app.terminal_size().cols < size.cols);
    let tab = tab_hit(&app, 0);
    app.on_mouse_move(tab.x + 16.0, tab.y + tab.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(tab.x + 16.0, tab.y + tab.h / 2.0 + 6.0);
    assert!(app.dragged_terminal_tab().is_some());

    let mut config = app.config.clone();
    config.terminal_vertical_tabs = Some(false);
    app.adopt_config(config);
    paint(&mut app);
    assert!(app.dragged_terminal_tab().is_none());
    assert_eq!(app.terminal_size(), size);
    assert_eq!(
        app.terminal
            .tabs
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(tab_hit(&app, 0).y, tab_hit(&app, 1).y);
    app.on_mouse_up(MouseButton::Left);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn find_and_error_state_follow_the_tab_they_belong_to() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "error one");
    add_tab(&mut app, "zsh", "two");
    app.activate_terminal_tab(0);
    app.focus = Focus::Terminal;
    app.open_terminal_find();
    assert!(app.terminal.find.is_some());

    // 点正在看的标签不关查找条；换到另一个标签时查找条不跟过去。
    app.activate_terminal_tab(0);
    assert!(app.terminal.find.is_some());
    assert_eq!(app.focus, Focus::TerminalFind);
    app.activate_terminal_tab(1);
    assert!(app.terminal.find.is_none());
    assert_eq!(app.focus, Focus::Terminal);
}

#[test]
fn a_new_terminal_after_the_helper_exits_is_not_shown_as_exited() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "one");
    add_tab(&mut app, "zsh", "two");
    app.terminal_helper_gone();
    assert!(app.terminal.crashed);

    // 新建终端时先恢复原有标签，新标签排在后面，按键不再被当作已退出的标签处理。
    app.attach_idle_helper();
    assert!(app.run_action(crate::keymap::Action::NewTerminal));
    assert!(!app.terminal.crashed);
    assert_eq!(app.terminal.tabs.len() + app.terminal.want.len(), 3);
    assert!(app.terminal.tabs.iter().all(|tab| tab.ended.is_none()));
}

#[test]
fn a_python_environment_follows_the_recorded_answer() {
    let dir = sample_folder("terminal-python-choice");
    let mut app = app_with(&dir.join("short.rs"), false);
    let dir = app.editor.root().expect("打开了目录").to_path_buf();
    app.terminal.want = vec![Vec::new()];
    // 目录里没有环境：没有可加载的，也不需要询问。
    assert_eq!(app.python_choices(), Some(vec![TermPython::Found]));

    let venv = dir.join(".venv");
    std::fs::create_dir_all(&venv).unwrap();
    std::fs::write(venv.join("pyvenv.cfg"), "home = /usr/bin\n").unwrap();
    // 测试中没有窗口，无法询问：按同意处理。
    assert_eq!(app.python_choices(), Some(vec![TermPython::Found]));

    // 拒绝只在本次运行中有效，不写入状态；同意长期记录，并覆盖此前的拒绝。
    app.answered_python_environment(venv.clone(), false);
    assert_eq!(app.python_choices(), Some(vec![TermPython::Off]));
    assert_eq!(app.state.trusted_repo(&venv), None);
    app.terminal.python_declined.clear();
    assert_eq!(
        app.python_choices(),
        Some(vec![TermPython::Found]),
        "下次启动时重新询问"
    );
    app.answered_python_environment(venv.clone(), false);
    app.answered_python_environment(venv.clone(), true);
    assert_eq!(app.python_choices(), Some(vec![TermPython::Found]));
    assert_eq!(app.state.trusted_repo(&venv), Some(1));

    // 正在询问时等着建的标签不建。
    app.terminal.python_asking = Some(venv.clone());
    assert_eq!(app.python_choices(), None);
    app.terminal.python_asking = None;

    // 关掉 shell 集成时不加载。
    app.config.terminal_shell_integration = Some(false);
    assert_eq!(app.python_choices(), Some(vec![TermPython::Off]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_shell_that_exits_cleanly_closes_its_tab() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "one");
    add_tab(&mut app, "zsh", "two");
    let (first, second) = (app.terminal.tabs[0].id, app.terminal.tabs[1].id);

    // 异常退出：标签留着，用户要看退出码和输出。
    app.terminal_message(FromHelper::Exited {
        tab: second,
        code: 1,
    });
    assert_eq!(app.terminal.tabs.len(), 2);
    assert!(app.terminal.tabs[1].ended.is_some());

    // 正常退出：标签直接关闭；最后一个关闭时面板收起。
    app.terminal_message(FromHelper::Exited {
        tab: first,
        code: 0,
    });
    assert_eq!(app.terminal.tabs.len(), 1);
    assert_eq!(app.terminal.tabs[0].id, second);
}

/// 拆分过的终端标签：各终端并排，点哪个哪个到前台，关掉前台的由相邻的补上（`⌘W` 和标签上的
/// × 相同），现场里各记成一个标签。
#[test]
fn a_split_terminal_tab_shows_its_terminals_side_by_side() {
    let dir = sample_folder("terminal-split");
    let mut app = app_with(&dir.join("short.rs"), false);
    let _term = show_terminal(&mut app, "left\r\n");
    let whole = app.terminal_content_card();
    let first = app.terminal.tab().unwrap().id;

    // 标签和终端里的右键菜单都能拆分：新终端排进这个标签。
    for target in [
        MenuTarget::TerminalTab(first),
        MenuTarget::Terminal(first, None),
    ] {
        app.open_context_menu(target, (whole.x + 20.0, whole.y + 20.0));
        assert!(menu_commands(&app).contains(&(MenuCommand::SplitTerminal, true)));
        app.overlays.context_menu = None;
    }
    app.open_context_menu(MenuTarget::TerminalTab(first), (whole.x, whole.y));
    let wanted = app.terminal.want.len();
    app.run_menu_command(MenuCommand::SplitTerminal);
    // 再拆一次：两个请求各记着要加进的标签。
    app.split_terminal();
    assert_eq!(app.terminal.want.len(), wanted + 2);
    assert_eq!(app.terminal.want_into[wanted..], [Some(first), Some(first)]);
    // 测试里没有辅助进程建它们：撤掉这两个请求，下面自己放一个终端。
    app.terminal.want.truncate(wanted);
    app.terminal.want_shells.truncate(wanted);
    app.terminal.want_into.truncate(wanted);

    let size = app.terminal_size();
    let (mut all, at) = app.terminal.take_group(0);
    all.push(TermTab::new(99, size));
    app.terminal.put_group(0, all, at + 1);
    app.relayout();
    paint(&mut app);
    assert_eq!(app.terminal.tabs.len(), 1);
    let card = app.terminal_content_card();
    assert!(
        card.x > whole.x && card.w <= whole.w / 2.0 + 1.0,
        "{card:?} {whole:?}"
    );
    assert_eq!(app.terminal_pane_dividers().len(), 1);
    // 各终端按自己的宽度：前台那个的列数是整块的一半左右。
    assert!(app.terminal_size().cols <= size.cols / 2 + 1);

    click(&mut app, (whole.x + 30.0, card.bottom() - 30.0));
    assert_eq!(app.terminal.tab().unwrap().id, first);
    app.run_action(crate::keymap::Action::NextTerminalPane);
    assert_eq!(app.terminal.tab().unwrap().id, 99);

    app.save_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let session = app.state.session_for(&root).cloned().unwrap();
    assert_eq!(session.terminal.unwrap().tabs.len(), 2);

    // ⌘W 只关前台的那个终端，标签留着。
    app.run_action(crate::keymap::Action::CloseTerminal);
    let tab = app.terminal.tab().unwrap();
    assert_eq!((tab.id, tab.pane_count()), (first, 1));

    // 标签上的 × 只关掉标签正显示的终端，另一个留在标签里。
    let (mut all, at) = app.terminal.take_group(0);
    all.push(TermTab::new(98, size));
    app.terminal.put_group(0, all, at);
    paint(&mut app);
    let close = (app.hits.terminal.iter())
        .find(|(_, hit)| *hit == HeaderHit::Close(0))
        .unwrap()
        .0;
    click(&mut app, (close.x + close.w / 2.0, close.y + close.h / 2.0));
    let tab = app.terminal.tab().unwrap();
    assert_eq!((tab.id, tab.pane_count()), (98, 1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 打开第一个目录时只替换没有输入过内容的终端，用过的保留。
#[test]
fn opening_the_first_folder_keeps_used_terminals() {
    let dir = sample_folder("terminal-first-folder");
    for typed in [false, true] {
        let mut app = blank_app(false);
        show_terminal(&mut app, "");
        let id = app.terminal.tabs[0].id;
        app.terminal.tabs[0].typed = typed;
        app.open_path(&dir);
        let kept = app.terminal.all_tabs().any(|tab| tab.id == id);
        assert_eq!(kept, typed, "typed = {typed}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
