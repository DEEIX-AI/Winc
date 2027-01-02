//! 文档的括号对解析缓存：按当前内容、语言和 Tab 宽度更新，编辑时复用未改动的后缀。
//!
//! 在开启彩虹括号（括号对着色）或括号对引导线时构建（[`Document::update_brackets`]）；
//! 两者均关闭后丢弃（[`Document::clear_brackets`]），不占用内存。更新提示来自改动日志：
//! 第一处可能改动的行由 [`Document::unchanged_lines_since`] 给出，合并后的字节改动由
//! [`Document::byte_span_since`] 给出。

use super::*;

impl Document {
    /// 按当前内容更新括号对解析结果，最多分析 `budget` 行；返回是否还有未分析的行。
    ///
    /// 只在需要绘制括号对引导线时调用：没有调用过时文档不保存解析结果。语言或 Tab 宽度变化时
    /// 重新分析整个文档；否则只重新分析上次更新以来改动的部分，其余行沿用缓存。还有未分析的
    /// 行时，调用方在下一帧再次调用。
    pub fn update_brackets(&mut self, tab_width: usize, budget: usize) -> bool {
        let language = self.highlighter.language();
        let (first_changed_line, reuse) = self.brackets.as_ref().map_or((0, None), |cached| {
            self.bracket_change_hint(cached.revision())
        });
        let context = winc_syntax::ParseContext {
            language,
            tab_width,
            revision: self.revision,
            first_changed_line,
            reuse,
            budget,
        };
        let brackets = self
            .brackets
            .get_or_insert_with(|| Box::new(winc_syntax::Brackets::new(language, tab_width)));
        brackets.update(&self.text, &context, &mut self.highlighter)
    }

    /// 丢弃括号对解析结果。关闭引导线后调用，使查看文档时不保留额外的数据。
    pub fn clear_brackets(&mut self) {
        self.brackets = None;
    }

    /// 返回括号对解析结果；没有构建过时为 `None`。
    pub fn brackets(&self) -> Option<&winc_syntax::Brackets> {
        self.brackets.as_deref()
    }

    /// 返回主光标紧邻的括号及其配对括号的位置（较小者在前），最多扫描 `limit` 个字符。
    pub fn matching_bracket(&mut self, limit: usize) -> Option<(usize, usize)> {
        let quoted = self.highlighter.quoted_brackets(&self.text);
        winc_core::movement::matching_code_bracket(&self.text, self.selection.head, limit, quoted)
    }

    /// Returns the contents range of the opening bracket at `open`.
    ///
    /// Returns `None` when `open` is not an opening bracket or has no matching closing bracket.
    pub fn matching_bracket_contents(&mut self, open: usize) -> Option<(usize, usize)> {
        let (open_line, open_col) = self.text.pos_to_line_col(open);
        let is_open = {
            let content = self.text.line_content(open_line);
            let slice = content.slice();
            open_col < slice.len_chars() && matches!(slice.char(open_col), '(' | '[' | '{')
        };
        if !is_open {
            return None;
        }
        let mut spans = self.highlighter.quoted_bracket_spans(&self.text);
        let open_span = spans(open_line, open_col);
        let (paired_open, close) = winc_core::movement::matching_code_bracket(
            &self.text,
            open + 1,
            winc_core::transform::BRACKET_SCAN_LIMIT,
            |line, col| match open_span {
                Some(span) => line == open_line && spans(line, col) == Some(span),
                None => spans(line, col).is_none(),
            },
        )?;
        (paired_open == open).then_some((open + 1, close))
    }

    /// 返回括号对缓存的更新提示：第一处可能改动的行，以及未改动后缀在新文档中的起始行。
    ///
    /// 无法确定改动范围时，后缀为 `None`，从第一处可能改动的行起重新分析。
    fn bracket_change_hint(&self, revision: u64) -> (usize, Option<usize>) {
        let first = self.unchanged_lines_since(revision);
        if first == usize::MAX {
            return (0, None);
        }
        // 一处连续改动之后的内容在前后两个版本中相同：把改动结束处的字节位置换算成行号，
        // 两端行号之差就是插入或删除的行数。改动结束所在的行可能前半段来自旧内容（例如在行中
        // 插入换行时，换行之后的部分原本属于同一行），因此从它的下一行起才可复用。
        let Some(edit) = self.byte_span_since(revision) else {
            return (first, None);
        };
        let Some(rope) = self.text.rope() else {
            return (first, None);
        };
        let end = edit.new.end.min(rope.len_bytes());
        let end_char = rope.byte_to_char(end);
        (first, Some(rope.char_to_line(end_char) + 1))
    }
}
