//! 竖向终端标签的布局、滚动与拖动，及终端内容区域的隔离。

use super::*;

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
