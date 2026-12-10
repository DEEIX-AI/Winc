//! 绑定到快捷键的鼠标键：中键和两个侧键（见 `Stroke::from_mouse`），可以带修饰键。

use crate::keymap::{self, Context, Lookup, Stroke};

use super::*;

impl App {
    /// 在 (`x`, `y`) 处按下鼠标键 `button`：快捷键中绑定了它（连同按住的修饰键）时执行命令，
    /// 返回 `true`；没有绑定时返回 `false`，按下照常处理。修改快捷键时记作新键。
    ///
    /// 在编辑区的文字上按下时按编辑区的键位查找，先把光标放到按下处，命令作用于该处（如转到
    /// 定义）。在差异标签、「未提交的更改」的差异上同样按编辑区的键位查找，与焦点在其中时按键
    /// 相同（如上一处、下一处更改），「未提交的更改」中按下处的那一段成为当前段。在终端里按下
    /// 时按终端的键位查找，其余位置只有全局的绑定。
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
        if self.overlays.form_dialog.is_some() {
            return false;
        }
        let text = self.layout.text.contains(x, y) && self.active_shows_text();
        let diff = !text && self.over_diff_view(x, y);
        let context = if text || diff {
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
            self.set_focus(Focus::Editor);
            self.select(pos, pos);
        } else if diff {
            self.set_focus(Focus::Editor);
            self.select_combined_section_at(x, y);
        }
        actions
            .iter()
            .any(|&action| self.run_action(self.keyboard_action(action)))
    }

    /// 鼠标是否在差异标签或「未提交的更改」的差异上，上面没有面板、对话框、查找栏等。
    fn over_diff_view(&self, x: f32, y: f32) -> bool {
        (self.diff_active() || self.combined_active())
            && matches!(
                self.target_at(x, y),
                Target::Editor | Target::Diff(_) | Target::CombinedBody
            )
    }
}
