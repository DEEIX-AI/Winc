//! 终端输入策略的回归测试：主屏程序、备用屏、未知状态、组合键和数字直达。

use super::*;
use crate::keymap::{Action, KeyCode, Lookup, Mods, Os, Stroke};
use winc_pty::protocol::Block;

fn key(mods: Mods, key: KeyCode) -> Stroke {
    Stroke { mods, key }
}

fn cmd() -> Mods {
    if Os::CURRENT == Os::Mac {
        Mods::META
    } else {
        Mods::CTRL
    }
}

/// 已完成一条命令，并明确回到 shell 提示符的快照。
fn at_prompt(app: &mut App) {
    app.terminal.tab_mut().unwrap().blocks = vec![
        Block {
            id: 1,
            prompt: 0,
            output: Some(1),
            end: Some(2),
            exit: Some(0),
            ..Block::default()
        },
        Block {
            id: 2,
            prompt: 2,
            ..Block::default()
        },
    ];
}

#[test]
fn command_navigation_requires_a_prompt_and_available_history() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "output");
    let previous = key(cmd(), KeyCode::Up);
    assert!(!app.on_shortcut(previous), "没有 shell 集成标记时不能吞键");
    at_prompt(&mut app);
    assert!(app.terminal_at_prompt());
    assert!(app.on_shortcut(previous));
    assert_eq!(app.terminal.tab().unwrap().jump, Some(1));

    app.terminal.tab_mut().unwrap().blocks.remove(0);
    assert!(!app.on_shortcut(previous), "没有可跳转命令时交还按键");
    assert!(!app.binds(previous));
}

/// 单按 Ctrl 的复制键（Windows 上的 `Ctrl+C`）只在有选区时复制，复制后清除选区，再按一次即
/// 发给程序。
#[test]
fn plain_ctrl_c_copies_only_with_a_selection() {
    use crate::keymap::{Custom, Preset};
    let shortcuts = [("terminalCopy".to_owned(), vec!["ctrl+c".to_owned()])].into();
    crate::keymap::install(Preset::VsCode, &Custom::from_config(&shortcuts).0);
    let mut app = blank_app(false);
    show_terminal(&mut app, "output");
    app.focus = Focus::Terminal;
    let ctrl_c = key(Mods::CTRL, KeyCode::Char('c'));
    assert_eq!(app.lookup_shortcut(ctrl_c, None), Lookup::None);

    app.terminal_select_all();
    assert!(matches!(
        app.lookup_shortcut(ctrl_c, None),
        Lookup::Run(actions) if actions == [Action::TerminalCopy]
    ));
    assert!(app.on_shortcut(ctrl_c));
    assert_eq!(app.clipboard.copied.as_deref(), Some("output"));
    assert!(app.terminal.tab().unwrap().selection.is_none());
    assert!(!app.on_shortcut(ctrl_c));
    crate::keymap::install(Preset::VsCode, &Custom::default());
}
