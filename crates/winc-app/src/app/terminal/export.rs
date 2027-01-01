//! 右键打开一个命令块的纯文本。逐批向辅助进程取行，不借用选区、剪贴板或视口缓存。

use winc_i18n::t;
use winc_pty::protocol::{Block, Line, Marks, Modes};

use super::{App, Focus, Request, TermTab, TerminalPanel, tab::logical_text};

const BATCH: u64 = 2048;
const MAX_BYTES: usize = 16 << 20;

/// 固定点击时的行范围。终端重启后编号可复用，实例号和块编号也必须吻合。
pub(super) struct OutputRead {
    tab: u16,
    instance: u64,
    block: u32,
    start: u64,
    next: u64,
    end: u64,
    text: String,
}

impl OutputRead {
    fn new(tab: &TermTab, block: &Block) -> Option<Self> {
        let start = block.output?;
        let end = block.end.unwrap_or_else(|| tab.content_end());
        if start >= end || !available(tab, start) {
            return None;
        }
        Some(Self {
            tab: tab.id,
            instance: tab.instance,
            block: block.id,
            start,
            next: start,
            end,
            text: String::new(),
        })
    }

    fn matches(&self, tab: &TermTab) -> bool {
        if tab.id != self.tab || tab.instance != self.instance || !available(tab, self.start) {
            return false;
        }
        // 与 block_at 一样按提示符行号定位，但块可能先于屏幕帧到达，不能按屏幕裁剪。
        let end = tab.blocks.partition_point(|b| b.prompt <= self.start);
        tab.blocks[..end].last().is_some_and(|b| {
            b.id == self.block
                && b.output == Some(self.start)
                && b.end.is_none_or(|end| end >= self.end)
        })
    }

    fn batch_end(&self) -> u64 {
        let left = BATCH - (self.next - self.start) % BATCH;
        self.end.min(self.next.saturating_add(left))
    }

    /// 同一批可能分多条消息送达。软换行跨消息时也不额外插入换行符。
    fn append(&mut self, lines: &[Line]) -> bool {
        for line in lines {
            self.next += 1;
            let wrapped = line.wrapped && self.next < self.end;
            let mut text = logical_text(line);
            if !wrapped {
                text = text.trim_end_matches(' ');
            }
            let newline = !wrapped && self.next < self.end;
            if self.text.len() + text.len() + usize::from(newline) > MAX_BYTES {
                return false;
            }
            self.text.push_str(text);
            if newline {
                self.text.push('\n');
            }
        }
        true
    }
}

fn available(tab: &TermTab, start: u64) -> bool {
    start >= tab.history.0
        && tab.early_blocks.is_none()
        && tab.resizing.is_none()
        && !tab.modes.has(Modes::ALT_SCREEN)
}

impl TerminalPanel {
    pub(in crate::app) fn can_open_output(&self, tab: &TermTab, block: &Block) -> bool {
        self.client.is_some()
            && self.opening_output.is_none()
            && OutputRead::new(tab, block).is_some()
    }

    pub(super) fn cancel_output_read(&mut self, id: u16) {
        if self
            .opening_output
            .as_ref()
            .is_some_and(|read| read.tab == id)
        {
            self.clear_output_read();
        }
    }

    fn clear_output_read(&mut self) {
        self.opening_output = None;
        self.requests.retain(|r| r.2 != Request::OpenOutput);
    }

    fn request_output_batch(&mut self, read: Box<OutputRead>) {
        let end = read.batch_end();
        self.request(read.tab, (read.next, end), Request::OpenOutput);
        self.opening_output = Some(read);
    }
}

impl App {
    pub(in crate::app) fn open_terminal_output(&mut self, block: u32) {
        let t = &mut self.terminal;
        if t.opening_output.is_some() {
            return;
        }
        if let Some(tab) = t.tab()
            && let Some(block) = tab.blocks.iter().find(|b| b.id == block)
            && let Some(read) = OutputRead::new(tab, block)
            && t.client.is_some()
        {
            t.request_output_batch(Box::new(read));
        } else {
            self.flash(t!("terminal-output-unavailable"));
        }
    }

    pub(super) fn terminal_output_lines(
        &mut self,
        id: u16,
        start: u64,
        lines: Vec<Line>,
        more: bool,
    ) {
        let t = &mut self.terminal;
        let Some(mut read) = t.opening_output.take() else {
            return;
        };
        let remaining = read.batch_end() - read.next;
        let count = lines.len() as u64;
        if start != read.next
            || count == 0
            || count > remaining
            || more != (count < remaining)
            || !t.by_id(id).is_some_and(|tab| read.matches(tab))
            // 块信息可能晚于行内容到达，不能把下一条命令的提示符带进文档。
            || lines.iter().any(|l| l.marks.flags & (Marks::PROMPT | Marks::DONE) != 0)
        {
            t.clear_output_read();
            self.flash(t!("terminal-output-unavailable"));
            return;
        }
        if !read.append(&lines) {
            t.clear_output_read();
            self.flash(t!("terminal-output-too-large"));
            return;
        }
        if more {
            t.opening_output = Some(read);
        } else if read.next < read.end {
            t.request_output_batch(read);
        } else if read.text.is_empty() {
            self.flash(t!("terminal-output-unavailable"));
        } else {
            t.output_number = t.output_number.wrapping_add(1);
            let title = t!("terminal-output-title", number = t.output_number);
            // 等待期间用户可能已切换窗格或开始改名，只在原终端仍有焦点时切到正文。
            let foreground = self.focus == Focus::Terminal
                && !t.borrowed()
                && t.tab().is_some_and(|tab| tab.id == id)
                && !self.modal_open();
            let active = self.editor.active;
            self.editor.open_untitled_with(&title, &read.text);
            if foreground {
                self.make_room_for_editor();
                self.set_focus(Focus::Editor);
            } else if active.is_some() {
                // 新标签插在活动标签右边，原下标不变。
                self.editor.active = active;
            }
            self.relayout();
            if foreground {
                self.ensure_caret_visible();
            }
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::terminal::FromHelper;

    fn pending() -> App {
        let mut app = App::for_test(Default::default(), Default::default());
        let mut tab = TermTab::new(1, Default::default());
        tab.instance = 7;
        tab.history = (0, 10);
        tab.blocks.push(Block {
            id: 3,
            output: Some(5),
            end: Some(9),
            ..Default::default()
        });
        tab.folded.push(3);
        tab.select_all();
        let read = OutputRead::new(&tab, &tab.blocks[0]).unwrap();
        app.terminal.tabs.push(tab);
        app.terminal.opening_output = Some(Box::new(read));
        app.terminal.requests.push((42, 1, Request::OpenOutput));
        app
    }

    fn reply(start: u64, rows: &[(&str, bool)], more: bool) -> FromHelper {
        FromHelper::History {
            tab: 1,
            id: 42,
            start,
            lines: rows
                .iter()
                .map(|&(text, wrapped)| Line {
                    text: text.into(),
                    wrapped,
                    ..Default::default()
                })
                .collect(),
            more,
        }
    }

    #[test]
    fn open_output_preserves_soft_wraps_and_terminal_state_across_replies() {
        let mut app = pending();
        app.terminal.primary.open = true;
        app.terminal.primary.maximized = true;
        app.focus = Focus::Terminal;
        let selection = app.terminal.tabs[0].selection;
        let before = app.editor.tab_count();
        app.terminal_message(reply(5, &[("中文 ", true)], true));
        assert_eq!(app.editor.tab_count(), before);
        app.terminal_message(reply(
            6,
            &[("🙂  ", false), ("", false), ("end", false)],
            false,
        ));

        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().rope().unwrap().to_string(), "中文 🙂\n\nend");
        assert!(doc.text_editable() && !doc.is_dirty() && doc.path.is_none());
        assert_eq!(app.focus, Focus::Editor);
        assert!(!app.terminal.primary.maximized);
        assert_eq!(app.terminal.tabs[0].selection, selection);
        assert_eq!(app.terminal.tabs[0].folded, [3]);
    }

    #[test]
    fn stale_output_cannot_open_after_terminal_reuse_or_a_new_prompt() {
        for reused in [true, false] {
            let mut app = pending();
            let before = app.editor.tab_count();
            app.terminal_message(reply(5, &[("old", false)], true));
            let mut rest = reply(6, &[("new", false), ("", false), ("end", false)], false);
            if reused {
                app.terminal.tabs[0].instance += 1;
            } else if let FromHelper::History { lines, .. } = &mut rest {
                lines[1].marks.flags = Marks::PROMPT;
            }
            app.terminal_message(rest);
            assert_eq!(app.editor.tab_count(), before);
            assert!(app.terminal.opening_output.is_none());
            assert!(!app.terminal.waiting(1, Request::OpenOutput));
        }
    }
}
