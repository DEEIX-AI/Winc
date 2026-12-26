//! 行内补全建议（幽灵文本）：由插件在光标位置给出、显示为淡色的建议文字，接受后作为普通编辑
//! 插入文档。建议不进入文档文本和索引，文本变化或光标离开锚点时失效。

use super::*;

/// 一条幽灵文本建议。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhostText {
    /// 建议插入的位置（文档字符偏移）。
    pub at: usize,
    /// 建议文字，换行统一为 `\n`，至少有一个字符。
    pub text: String,
    /// 设置建议时的文档版本号。
    pub revision: u64,
    /// 提供建议的插件标识。
    pub plugin: String,
}

impl GhostText {
    /// 按行遍历建议文字。
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.split('\n')
    }

    /// 建议在锚点行之后额外占据的显示行数（多行建议的续行数，不含首行）。
    pub fn extra_rows(&self) -> usize {
        self.lines().count().saturating_sub(1)
    }

    /// 建议的首行文字。
    pub fn first_line(&self) -> &str {
        self.text.split('\n').next().unwrap_or("")
    }
}

impl Document {
    /// 在光标位置设置幽灵文本建议。文档版本必须是 `revision`，位置 `at` 必须在文本范围内，
    /// 文字不能为空；换行统一为 `\n`。返回是否设置成功。
    ///
    /// 已有的建议被替换。建议是否显示还取决于光标是否位于 `at`（见 [`Document::ghost`]）。
    pub fn set_ghost_text(&mut self, plugin: &str, revision: u64, at: usize, text: &str) -> bool {
        if revision != self.revision || at > self.text.end_pos() || text.is_empty() {
            return false;
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if text.is_empty() {
            return false;
        }
        let line = self.text.line_of(at);
        if self.folds.is_hidden(line) {
            return false;
        }
        let ghost = GhostText {
            at,
            text,
            revision,
            plugin: plugin.to_owned(),
        };
        let extra = ghost.extra_rows();
        self.ghost = Some(ghost);
        self.folds.set_ghost((extra > 0).then_some((line, extra)));
        self.inlay_epoch += 1;
        true
    }

    /// 清除幽灵文本建议。`plugin` 不为 `None` 时只清除该插件给出的建议。返回被清除的建议。
    pub fn clear_ghost_text(&mut self, plugin: Option<&str>) -> Option<GhostText> {
        let matches = self
            .ghost
            .as_ref()
            .is_some_and(|ghost| plugin.is_none_or(|name| ghost.plugin == name));
        if !matches {
            return None;
        }
        let ghost = self.ghost.take()?;
        self.folds.set_ghost(None);
        self.inlay_epoch += 1;
        Some(ghost)
    }

    /// 返回已保存的幽灵文本建议，不论当前是否可见。
    pub fn stored_ghost(&self) -> Option<&GhostText> {
        self.ghost.as_ref()
    }

    /// 光标离开锚点或文档不可编辑后丢弃已失效的建议。
    pub(crate) fn discard_stale_ghost(&mut self) -> Option<GhostText> {
        if self.ghost.is_some() && self.ghost().is_none() {
            return self.clear_ghost_text(None);
        }
        None
    }

    /// 返回当前可见的幽灵文本建议：锚点仍在当前光标处、没有选区或其他光标、文档可编辑，
    /// 且锚点行未折叠。
    pub fn ghost(&self) -> Option<&GhostText> {
        let ghost = self.ghost.as_ref()?;
        (ghost.revision == self.revision
            && self.selection.is_empty()
            && self.selection.head == ghost.at
            && self.extra_selections().is_empty()
            && self.readonly_reason().is_none()
            && !self.in_provisional()
            && !self.folds.is_hidden(self.text.line_of(ghost.at)))
        .then_some(ghost)
    }

    /// 文本被修改时丢弃幽灵文本建议。
    pub(crate) fn edit_discarded_ghost(&mut self) {
        if self.ghost.is_some() {
            self.ghost = None;
            self.folds.set_ghost(None);
            self.inlay_epoch += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghost_text_occupies_rows_and_follows_caret() {
        let mut doc = Document::from_text(DocumentId(1), "one\ntwo\nthree\n");
        doc.selection = Selection::point(3);
        let revision = doc.revision;
        assert!(!doc.set_ghost_text("p", revision + 1, 3, "x"));
        assert!(!doc.set_ghost_text("p", revision, 99, "x"));
        assert!(doc.set_ghost_text("p", revision, 3, "a\r\nb\nc"));
        let ghost = doc.ghost().unwrap();
        assert_eq!(ghost.text, "a\nb\nc");
        assert_eq!(ghost.extra_rows(), 2);
        assert_eq!(doc.rows_of(0), 3);
        assert_eq!(doc.row_of(1), 3);
        assert_eq!(doc.line_and_part(1), (0, 1));
        assert_eq!(doc.line_and_part(2), (0, 2));
        assert_eq!(doc.line_and_part(3), (1, 0));
        // 点击幽灵文本的续行仍落在锚点。
        assert_eq!(doc.pos_in_row(1, 0, 4), 3);
        // 光标离开锚点后不可见，但仍保存到清除或文本修改。
        doc.selection = Selection::point(4);
        assert!(doc.ghost().is_none());
        assert!(doc.discard_stale_ghost().is_some());
        assert_eq!(doc.rows_of(0), 1);
        assert_eq!(doc.row_of(1), 1);
        assert_eq!(doc.line_and_part(1), (1, 0));
    }

    #[test]
    fn ghost_text_clears_on_edit_and_by_plugin() {
        let mut doc = Document::from_text(DocumentId(1), "let x = 1;\n");
        doc.selection = Selection::point(9);
        assert!(doc.set_ghost_text("a", doc.revision, 9, ".0"));
        assert!(doc.clear_ghost_text(Some("b")).is_none());
        assert!(doc.stored_ghost().is_some());
        assert!(doc.clear_ghost_text(Some("a")).is_some());
        assert!(doc.set_ghost_text("a", doc.revision, 9, ".0"));
        assert!(doc.replace_text_range(9..9, "5".into(), Selection::point(10)));
        assert!(doc.stored_ghost().is_none());
        assert_eq!(doc.rows_of(0), 1);
    }
}
