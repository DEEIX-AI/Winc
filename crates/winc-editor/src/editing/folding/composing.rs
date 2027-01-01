//! 输入法组字期间光标所在行的临时断行。文档内容和断行表不变，组字多占的显示行排在该行之后。

use winc_core::text::Gaps;

use super::*;

/// 组字文字与同行原文一起断开的结果。
#[derive(Debug, Clone)]
pub struct Composition {
    /// 光标所在的行。
    pub line: usize,
    /// 组字起点的字符偏移。
    pub pos: usize,
    /// 组字文字开始的段（该行内，从 0 起）。
    pub first: usize,
    /// 输入法光标所在的段。
    pub cursor: usize,
    /// 组字文字中第二段起各段开头的字符序号，最后一段之后接同行的原文。
    pub cuts: Vec<usize>,
    /// 该行比断行表多占的显示行数。
    pub extra: usize,
    /// 原断行中组字起点所在的段。
    part: usize,
    /// 取代其后断点的各段开头（行内的字符序号），只含组字文字的段记为组字起点。
    starts: Vec<usize>,
    /// 后续各段的缩进宽度（定点单位）。
    indent: usize,
    /// 是否一直断到行尾。有行内索引的长行只重排组字起点所在的段，其后各段不变。
    whole: bool,
    /// 对应的文档版本号。
    revision: u64,
}

impl Composition {
    /// 把从第 `first_col` 个字符、第 `first_part` 段起的断点 `breaks` 换成组字时的断点。整段文字
    /// 都在组字之后时只改变 `first_part`。
    pub fn apply(&self, breaks: &mut Breaks, first_part: &mut usize, first_col: usize) {
        let Some(at) = self.part.checked_sub(*first_part) else {
            *first_part += self.starts.len();
            return;
        };
        if at > breaks.starts.len() {
            return;
        }
        let rest = breaks.starts.split_off(at);
        (breaks.starts).extend(self.starts.iter().map(|start| start - first_col));
        if !self.whole {
            breaks.starts.extend(rest);
        }
        breaks.indent = self.indent;
    }
}

impl Document {
    /// 按输入法正在组的文字重新断开光标所在的行：`range` 是组字覆盖的字符范围，`cursor` 是输入法
    /// 光标之前的字符数。没有组字或不换行时清除上次的结果。
    pub fn compose(&mut self, composing: Option<(Range<usize>, &str, usize)>) {
        let shown = composing.and_then(|(range, text, cursor)| self.composed(range, text, cursor));
        self.folds.composed = shown.map(Box::new);
    }

    /// 返回与当前文字对应的组字断行。
    pub fn composition(&self) -> Option<&Composition> {
        let shown = self.folds.composed.as_deref()?;
        (shown.revision == self.revision && !self.folds.is_hidden(shown.line)).then_some(shown)
    }

    fn composed(&self, range: Range<usize>, text: &str, cursor: usize) -> Option<Composition> {
        let (width, rule) = self.folds.wrap().map(|wrap| (wrap.width, wrap.rule))?;
        let (line, col) = self.text.pos_to_line_col(range.start);
        let whole = !self.has_long_rows(line);
        let window = self.window_at(line, self.part_of(line, col));
        let len = window.chars.len();
        let at = (col.checked_sub(window.col)).filter(|&at| at <= len)?;
        let local = window.breaks.row_of(at);
        let (from, end) = match window.breaks.range(local, len) {
            part if whole => (part.start, len),
            part => (part.start, part.end),
        };
        let to = (at + range.len()).min(end);
        let mut chars = window.chars[from..at].to_vec();
        chars.extend(text.chars());
        let count = from + chars.len() - at;
        chars.extend_from_slice(&window.chars[to..end]);

        let (mut cells, mut spacing) = (Vec::new(), Vec::new());
        let gaps = match whole {
            true => {
                (self.inlay_gaps(line)).composed((from, at, to), count, &mut cells, &mut spacing)
            }
            false => Gaps::NONE,
        };
        let breaks = match window.part + local {
            0 => wrap::breaks_gapped(&chars, width, rule, gaps),
            _ => wrap::breaks_from(&chars, width, rule, window.breaks.indent, gaps),
        };
        let head = at - from;
        let mut cuts = Vec::new();
        let starts: Vec<usize> = (breaks.starts.iter())
            .map(|&start| {
                let col = if start <= head {
                    start + from
                } else if start <= head + count {
                    cuts.push(start - head);
                    at
                } else {
                    start - head - count + to
                };
                window.col + col
            })
            .collect();
        let part = window.part + local;
        let first = part + breaks.row_of(head);
        let extra = match whole {
            true => (part + breaks.rows()).saturating_sub(self.folds.base_rows_of(line)),
            false => starts.len(),
        };
        Some(Composition {
            line,
            pos: range.start,
            first,
            cursor: first + cuts.partition_point(|&cut| cut <= cursor),
            cuts,
            extra,
            part,
            starts,
            indent: breaks.indent,
            whole,
            revision: self.revision,
        })
    }
}
