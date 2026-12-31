//! 编辑建议：由插件给出的一处待接受的修改，以差异的形式显示在原文处，接受后作为普通编辑写入
//! 文档。预览在设置时一次算出，新增的行借用幽灵文本的虚拟行显示。文本变化后建议失效。

use std::ops::Range;

use winc_core::text::wrap::{Breaks, breaks};
use winc_core::text::{CellRule, MAX_LINE_CHARS};
use winc_syntax::Token;

use super::*;

/// 编辑建议中新增的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestedLine {
    /// 该行的字符，不含换行符。
    pub chars: Vec<char>,
    /// 与原有内容不同的部分（列范围）。整行新增时为空。
    pub added: Vec<Range<usize>>,
    /// 语法着色。
    pub tokens: Vec<Token>,
    /// 自动换行时各段的起止。
    pub breaks: Breaks,
}

/// 一处待接受的修改及其预览。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditSuggestion {
    /// 被替换的范围（文档字符偏移）。
    pub range: Range<usize>,
    /// 替换后的文字，换行统一为 `\n`。
    pub text: String,
    /// 提供建议的插件标识。
    pub plugin: String,
    /// 被修改或删除的行，只新增行时为空。
    pub old: Range<usize>,
    /// 上述各行中将被去掉的部分（文档字符偏移）。整行删除时为空。
    pub removed: Vec<Range<usize>>,
    /// 新内容的各行，显示在 [`EditSuggestion::anchor`] 之后。只删除内容时为空。
    pub lines: Vec<SuggestedLine>,
    /// 新内容显示在其后的行。
    pub anchor: usize,
    /// 建议对应的文档版本号。
    revision: u64,
    /// 各行断行所依据的宽度与列宽规则，没有自动换行时为 `None`。
    wrap: Option<(usize, CellRule)>,
    /// 不换行时按当前列宽规则测得的最长预览行宽度。
    width: Option<(CellRule, usize)>,
}

impl EditSuggestion {
    /// 新内容占据的显示行数。
    pub fn rows(&self) -> usize {
        self.lines.iter().map(|line| line.breaks.rows()).sum()
    }

    /// 预览依附的正文行，纯插入时只包含新增行的锚点。
    pub fn source_lines(&self) -> Range<usize> {
        self.old.start.min(self.anchor)..self.anchor + 1
    }

    /// 新增内容的起始显示行。纯删除或锚点折叠时定位到原文。
    pub fn preview_row(&self, doc: &Document) -> usize {
        doc.folds()
            .ghost_rows()
            .map_or_else(|| doc.row_of(self.source_lines().start), |rows| rows.start)
    }

    fn fit(&mut self, wrap: Option<(usize, CellRule)>) {
        self.wrap = wrap;
        for line in &mut self.lines {
            line.breaks = wrap.map_or_else(Breaks::default, |(width, rule)| {
                breaks(&line.chars, width, rule)
            });
        }
    }
}

/// 把各行以换行符相连后的字符范围 `ranges` 分到长度为 `lens` 的各行中。
fn split_lines(
    ranges: &[Range<usize>],
    lens: impl Iterator<Item = usize>,
) -> Vec<Vec<Range<usize>>> {
    let mut start = 0;
    lens.map(|len| {
        let line = start..start + len;
        start = line.end + 1;
        (ranges.iter())
            .map(|range| range.start.max(line.start)..range.end.min(line.end))
            .filter(|range| range.start < range.end)
            .map(|range| range.start - line.start..range.end - line.start)
            .collect()
    })
    .collect()
}

impl Document {
    /// 设置把 `range` 替换为 `text` 的编辑建议，`text` 的换行应统一为 LF。返回是否设置
    /// 成功：文档版本不是 `revision`、范围无效、文字没有变化、有超长行、文档按列对齐显示或属于
    /// 大文件时不设置。
    pub fn set_edit_suggestion(
        &mut self,
        plugin: &str,
        revision: u64,
        range: Range<usize>,
        text: String,
    ) -> bool {
        let source = &self.text;
        if revision != self.revision
            || range.start > range.end
            || range.end > source.end_pos()
            || self.is_large()
            || self.is_aligned()
        {
            return false;
        }
        let (first, last) = (source.line_of(range.start), source.line_of(range.end));
        if (first..=last).any(|line| source.line_len(line) > MAX_LINE_CHARS) {
            return false;
        }
        let line_text = |line: usize| {
            let start = source.line_start(line);
            source.substring(start, start + source.line_len(line))
        };
        let old: Vec<String> = (first..=last).map(line_text).collect();
        let end = source.line_start(last) + source.line_len(last);
        let joined = source.substring(source.line_start(first), range.start)
            + &text
            + &source.substring(range.end, end);
        let new: Vec<&str> = joined.split('\n').collect();
        let head = old.iter().zip(&new).take_while(|(a, b)| a == *b).count();
        let room = old.len().min(new.len()) - head;
        let tails = old.iter().rev().zip(new.iter().rev()).take(room);
        let mut tail = tails.take_while(|(a, b)| a == *b).count();
        if head + tail == old.len() && old.len() == new.len() {
            return false;
        }
        // 第一行之前没有可以附着的行，此时把第一行一并显示为修改。
        if first + head == 0 && tail == old.len() {
            tail -= 1;
        }
        let lines = first + head..first + old.len() - tail;
        let old = &old[head..old.len() - tail];
        let new = &new[head..new.len() - tail];
        let source_text = new.join("\n");
        let (removed, added) = match old.is_empty() || new.is_empty() {
            true => (Vec::new(), Vec::new()),
            false => winc_core::diff::inline_changes(&old.join("\n"), &source_text),
        };
        let removed = split_lines(&removed, old.iter().map(|line| line.chars().count()));
        let removed = (lines.clone().zip(removed))
            .flat_map(|(line, ranges)| {
                let start = source.line_start(line);
                (ranges.into_iter()).map(move |range| start + range.start..start + range.end)
            })
            .collect();
        let new: Vec<Vec<char>> = new.iter().map(|line| line.chars().collect()).collect();
        if new.iter().any(|line| line.len() > MAX_LINE_CHARS) {
            return false;
        }
        let mut tokens = match new.is_empty() {
            true => Vec::new(),
            false => winc_syntax::highlight_block(self.highlighter.language(), &source_text),
        };
        tokens.resize_with(new.len(), Vec::new);
        let added = split_lines(&added, new.iter().map(Vec::len));
        let new = new.into_iter().zip(added).zip(tokens);
        let suggestion = EditSuggestion {
            range,
            text,
            plugin: plugin.to_owned(),
            anchor: lines.end.saturating_sub(1),
            old: lines,
            removed,
            lines: new
                .map(|((chars, added), tokens)| SuggestedLine {
                    chars,
                    added,
                    tokens,
                    breaks: Breaks::default(),
                })
                .collect(),
            revision,
            wrap: None,
            width: None,
        };
        self.clear_ghost_text(None);
        self.suggestion = Some(Box::new(suggestion));
        self.fit_edit_suggestion(true);
        true
    }

    /// 自动换行的宽度或规则变化后重新断开编辑建议中的行，`force` 为真时总是重新断开。
    fn fit_edit_suggestion(&mut self, force: bool) {
        let wrap = self.folds.wrap().map(|wrap| (wrap.width, wrap.rule));
        if let Some(suggestion) = &mut self.suggestion
            && (force || suggestion.wrap != wrap)
        {
            suggestion.fit(wrap);
            let rows = (suggestion.anchor, suggestion.rows());
            self.set_suggested_rows(Some(rows));
        }
    }

    /// 更新预览所占的虚拟行。变化在视口上方时，保持屏幕顶部的正文不动。
    fn set_suggested_rows(&mut self, rows: Option<(usize, usize)>) {
        let top = self.top();
        self.folds.set_ghost(rows);
        self.restore_top(top);
    }

    /// 未折叠的编辑建议在不换行时占用的最大宽度，按定点单位计。
    pub fn edit_suggestion_width(&mut self, rule: CellRule) -> usize {
        let Some(shown) = self.suggestion.as_mut() else {
            return 0;
        };
        if self.folds.ghost_rows().is_none() {
            return 0;
        }
        if let Some((last, width)) = shown.width
            && last == rule
        {
            return width;
        }
        let width = shown
            .lines
            .iter()
            .map(|line| winc_core::text::text_units(line.chars.iter().copied(), 0, rule))
            .max()
            .unwrap_or(0);
        shown.width = Some((rule, width));
        width
    }

    /// 使编辑建议占据的显示行与当前的自动换行设置一致。
    pub fn refresh_edit_suggestion(&mut self) {
        self.fit_edit_suggestion(false);
    }

    /// 清除编辑建议并返回它。`plugin` 不为 `None` 时只清除该插件给出的建议。
    pub fn clear_edit_suggestion(&mut self, plugin: Option<&str>) -> Option<EditSuggestion> {
        let suggestion =
            (self.suggestion).take_if(|each| plugin.is_none_or(|name| each.plugin == name))?;
        self.set_suggested_rows(None);
        Some(*suggestion)
    }

    /// 返回已保存的编辑建议，不论是否已失效。
    pub fn stored_edit_suggestion(&self) -> Option<&EditSuggestion> {
        self.suggestion.as_deref()
    }

    /// 返回当前有效的编辑建议：文本没有变化，文档可以编辑，且没有按列对齐显示。
    pub fn edit_suggestion(&self) -> Option<&EditSuggestion> {
        (self.suggestion.as_deref()).filter(|suggestion| {
            suggestion.revision == self.revision
                && !self.is_aligned()
                && self.readonly_reason().is_none()
                && !self.in_provisional()
        })
    }

    /// 文本变化后收回编辑建议占据的显示行。
    pub(crate) fn drop_suggested_rows(&mut self) {
        if self.suggestion.is_some() {
            self.set_suggested_rows(None);
        }
    }

    /// 文档是否正按列对齐显示。
    pub(super) fn is_aligned(&self) -> bool {
        matches!(self.columns, Some((_, Some(_))))
    }
}
