//! 绑定到快捷键的鼠标键：中键和两个侧键（见 `Stroke::from_mouse`），可以带修饰键。

use crate::keymap::{self, Context, Lookup, Stroke};

use super::*;

impl App {
    /// 在 (`x`, `y`) 处按下鼠标键 `button`：快捷键中绑定了它（连同按住的修饰键）时执行命令，
    /// 返回 `true`；没有绑定时返回 `false`，按下照常处理。修改快捷键时记作新键。
    ///
    /// 在编辑区的文字上按下时按编辑区的键位查找，先把光标放到按下处，命令作用于该处（如转到
    /// 定义）；在终端里按下时按终端的键位查找；其余位置只有全局的绑定。
    pub(super) fn mouse_shortcut(&mut self, button: MouseButton, x: f32, y: f32) -> bool {
        let Some(stroke) = Stroke::from_mouse(button, self.pointer.modifiers) else {
            return false;
        };
        if self.settings.open {
            if self.settings.key_edit.is_some() {
                self.key_edit_stroke(stroke);
                return true;
            }
            return false;
        }
        if self.overlays.has_dialog() {
            return false;
        }
        let text = self.layout.text.contains(x, y) && self.active_shows_text();
        let context = if text {
            Context::Editor
        } else if self.terminal_view().contains(x, y) {
            Context::Terminal
        } else {
            Context::Other
        };
        let Lookup::Run(actions) = keymap::lookup(&keymap::current(), stroke, None, context) else {
            return false;
        };
        if text && let Some(pos) = self.pos_at(x, y) {
            self.focus = Focus::Editor;
            self.select(pos, pos);
        }
        actions
            .iter()
            .any(|&action| self.run_action(self.keyboard_action(action)))
    }
}
