//! 差异中只读一侧的光标：没有光标时的放置、窗口顶部的行，以及滚动到光标处。

use std::ops::RangeInclusive;

use super::*;

use crate::app::scroll::set_scroll_line;

impl App {
    /// 只读差异光标跳到配对括号；返回是否处理了命令。
    pub(in crate::app) fn jump_diff_read_bracket(&mut self) -> bool {
        let Some(index) = self.editor.active else {
            return false;
        };
        let Some(view) = self.editor.documents[index].diff.as_deref() else {
            return false;
        };
        if view.editing {
            return false;
        }
        let Some((side, pos)) = view.read_caret() else {
            return false;
        };
        let text = &view.side(side).text;
        let Some(target) = winc_core::transform::jump_to_bracket(text, pos) else {
            return true;
        };
        let (line, col) = text.pos_to_line_col(target);
        let cell =
            winc_core::text::col_to_cell(text.line(line), col, self.editor.active_tab_width());
        let Some(view) = self.editor.documents[index].diff.as_deref_mut() else {
            return true;
        };
        view.read_selection = Some(ReadSelection {
            side,
            range: (target, target),
        });
        self.diff_scroll_to(index, side, (line, col), cell);
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 当前标签是差异且两侧都没有光标时，把只读光标放在窗口顶部一行的行首，返回是否已放置。
    ///
    /// 右侧有内容时放在右侧，否则放在左侧。
    pub(in crate::app) fn place_read_caret(&mut self) -> bool {
        let Some(index) = self.editor.active else {
            return false;
        };
        let Some(view) = self.editor.documents[index].diff.as_deref() else {
            return false;
        };
        let side = if view.new.text.len_chars() > 0 {
            RIGHT
        } else {
            LEFT
        };
        if view.editing || view.read_selection.is_some() || view.side(side).text.len_chars() == 0 {
            return false;
        }
        let line = self.diff_top_line(index, side);
        let Some(view) = self.editor.documents[index].diff.as_deref_mut() else {
            return false;
        };
        let pos = view.side(side).text.line_to_char(line);
        view.read_selection = Some(ReadSelection {
            side,
            range: (pos, pos),
        });
        self.request_redraw();
        true
    }

    /// 返回标签 `index` 的差异中第 `side` 侧窗口顶部的文本行；顶部是折叠行时取之后的第一行。
    pub(in crate::app) fn diff_top_line(&self, index: usize, side: usize) -> usize {
        let Some(doc) = self.editor.documents.get(index) else {
            return 0;
        };
        let Some(view) = doc.diff.as_deref() else {
            return 0;
        };
        let parts = self.diff_parts(view);
        let visible = f64::from(parts.body.h / self.fonts.line_height);
        let rows = view.rows[side].len();
        let top = view.row_under(side, doc.scroll_line.max(0.0), visible, 0.0);
        (top..rows)
            .find_map(|row| view.line_at(side, row))
            .or_else(|| {
                (0..top.min(rows))
                    .rev()
                    .find_map(|row| view.line_at(side, row))
            })
            .unwrap_or(0)
    }

    /// 把当前差异滚动 `lines` 行，再使只读一侧的光标可见：所在行被折叠时先展开。
    pub(in crate::app) fn diff_read_caret_visible(&mut self, lines: f64) {
        let Some(index) = self.editor.active else {
            return;
        };
        let tab_width = self.editor.active_tab_width();
        let doc = &mut self.editor.documents[index];
        let Some(view) = doc.diff.as_deref() else {
            return;
        };
        let Some((side, pos)) = view.read_caret() else {
            return;
        };
        let text = &view.side(side).text;
        let (line, col) = text.pos_to_line_col(pos);
        let cell = winc_core::text::col_to_cell(text.line(line), col, tab_width);
        set_scroll_line(doc, (doc.scroll_line + lines).max(0.0));
        self.diff_scroll_to(index, side, (line, col), cell);
        self.request_redraw();
    }

    /// 回滚「未提交的更改」当前段中选区覆盖的改动，返回是否找到。不像
    /// [`Self::revert_diff_hunk_here`] 那样按视口位置回退：段往往只露出一部分。
    pub(in crate::app) fn revert_caret_hunk(&mut self) -> bool {
        let Some(index) = self.editor.active else {
            return false;
        };
        self.sync_diff_source(index);
        let hunk = self.diff_selected_lines(index).and_then(|(side, lines)| {
            let view = self.editor.documents[index].diff.as_deref()?;
            view.hunks.iter().position(|h| {
                let changed = if side == LEFT { &h.old } else { &h.new };
                if changed.is_empty() {
                    lines.contains(&changed.start)
                } else {
                    changed.start <= *lines.end() && *lines.start() < changed.end
                }
            })
        });
        if let Some(hunk) = hunk {
            self.revert_diff_hunk(hunk);
        }
        hunk.is_some()
    }

    /// 差异中选区所在的一侧和覆盖的行：可编辑时取右侧文档的选区，否则取只读选区；空的一侧上的
    /// 只读选区不算。
    fn diff_selected_lines(&self, index: usize) -> Option<(usize, RangeInclusive<usize>)> {
        let view = self.editor.documents[index].diff.as_deref()?;
        if view.editing {
            let path = view.new.path.as_deref()?;
            let mut documents = self.editor.documents.iter();
            let source = documents.find(|d| d.diff.is_none() && d.path.as_deref() == Some(path))?;
            let range = (source.selection.anchor, source.selection.head);
            return Some((RIGHT, covered_lines(source.text(), range)));
        }
        let selection = view.read_selection?;
        let text = &view.side(selection.side).text;
        (text.len_chars() > 0).then(|| (selection.side, covered_lines(text, selection.range)))
    }
}

/// `range`（两端不分先后）覆盖的行；终点在行首时不算那一行。
fn covered_lines(text: &impl Lines, (a, b): (usize, usize)) -> RangeInclusive<usize> {
    let end = text.end_pos();
    let (a, b) = (a.min(b).min(end), a.max(b).min(end));
    text.line_of(a)..=text.line_of(b.saturating_sub(1).max(a))
}
