//! 浮层（⌘P、⇧⌘P、符号、⌃G 跳转条）的测试：快捷键取走焦点时关闭。

use super::*;
use crate::keymap::Action;

fn opened(app: &App, which: Action) -> bool {
    match which {
        Action::GoToLine => app.bars.goto_input.is_some(),
        _ => app.overlays.picker.open,
    }
}

fn owns_focus(app: &App, which: Action) -> bool {
    match which {
        Action::GoToLine => app.focus == Focus::Prompt,
        _ => app.focus == Focus::Picker,
    }
}

/// 浮层开着时依次按下键位表中的每个快捷键：快捷键把焦点移到其他位置（⌘F、⇧⌘F、⌃G、⌃Tab、
/// ⌘B 等）时，浮层随之关闭，不留下 Esc 无法关闭、回车也无法回到的浮层。
#[test]
fn a_dialog_closes_when_a_shortcut_takes_its_focus() {
    let dir = sample_folder("dialog-focus");
    let mut bad = Vec::new();
    for which in [
        Action::QuickOpen,
        Action::ShowCommands,
        Action::GoToSymbol,
        Action::GoToLine,
    ] {
        for b in crate::keymap::current().iter() {
            if b.second.is_some() || matches!(b.action, Action::Quit | Action::CloseWindow) {
                continue;
            }
            let mut app = app_with(&dir.join("short.rs"), false);
            app.run_action(which);
            assert!(opened(&app, which), "{which:?}");
            app.on_shortcut(b.first);
            // 按键之后的下一帧。
            app.relayout();
            if opened(&app, which) && !owns_focus(&app, which) {
                bad.push(format!(
                    "{which:?} + {:?}: 焦点在 {:?}",
                    b.action, app.focus
                ));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
