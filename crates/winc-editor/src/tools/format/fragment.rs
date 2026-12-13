//! 只把所选内容交给命令：截出所选的文本并去掉公共的缩进，命令的输出补回缩进后放回原处。

use winc_preview::markdown::{self, Block};

use super::FormatRange;

/// 从文本里截出来、交给命令的所选内容。
pub(super) struct Fragment {
    /// 交给命令的文本：所选内容去掉公共的缩进，以一个换行结尾。
    pub sent: String,
    /// 所选内容在原文里的起止位置（字节）。
    span: (usize, usize),
    /// 所选各行公共的缩进，命令的输出逐行补回。
    indent: String,
    /// 第一行的缩进是否也在所选内容里：选区从行首或缩进里开始。
    whole_first: bool,
    /// 所选内容末尾换行的个数，原样留在原文里。
    tail: usize,
}

impl Fragment {
    /// `Prettier` 带区段参数时会原样返回 Markdown 表格。选区去掉两端空白后须正好是全文中的
    /// 一张顶层表格，以免截断其他块或丢掉引用、列表的标记。表头须含 `|`，排除 YAML 元数据。
    pub(super) fn cut_markdown_table(text: &str, range: &FormatRange) -> Option<Fragment> {
        let whitespace = [' ', '\t', '\n'];
        let (start, end) = byte_span(text, range);
        let selected = text[start..end].trim_start_matches(whitespace);
        let start = end - selected.len();
        let selected = selected.trim_end_matches(whitespace);
        let (header, _) = selected.split_once('\n')?;
        if !header.contains('|') {
            return None;
        }
        let parsed = markdown::parse(text);
        let table = parsed
            .blocks
            .iter()
            .zip(&parsed.ranges)
            .any(|(block, span)| {
                span.start == start
                    && matches!(block, Block::Table(..))
                    && text[span.clone()].trim_end_matches(whitespace).len() == selected.len()
            });
        if !table || prettier_ignored(text, &parsed, start) {
            return None;
        }
        Some(Self::cut_bytes(text, start, start + selected.len(), false))
    }

    /// 从换行已统一为 LF 的 `text` 里截出 `range` 这一区段。
    pub fn cut(text: &str, range: &FormatRange) -> Fragment {
        let (start, end) = byte_span(text, range);
        Self::cut_bytes(text, start, end, true)
    }

    /// 表格的首行缩进留在选区外，只有后续各行参与公共缩进的计算。
    fn cut_bytes(text: &str, mut start: usize, end: usize, include_first_indent: bool) -> Fragment {
        let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let whole_first = include_first_indent && lead(&text[line..start]).len() == start - line;
        if whole_first {
            start = line;
        }
        let selected = &text[start..end];
        let body = selected.trim_end_matches('\n');
        let later = body.split('\n').skip(1).filter(|l| lead(l) != *l);
        let indent = include_first_indent
            .then(|| lead(&text[line..]))
            .into_iter()
            .chain(later.map(lead))
            .reduce(common)
            .unwrap_or_default();
        let lines = body.split('\n').enumerate().map(|(at, l)| {
            let indented = at > 0 || whole_first;
            indented
                .then(|| l.strip_prefix(indent))
                .flatten()
                .unwrap_or(l)
        });
        Fragment {
            sent: lines.flat_map(|l| [l, "\n"]).collect(),
            span: (start, end),
            indent: indent.to_owned(),
            whole_first,
            tail: selected.len() - body.len(),
        }
    }

    /// 返回把命令的输出 `output` 放回所选内容的位置之后的全文；`text` 同 [`Fragment::cut`]。
    pub fn join(&self, text: &str, output: &str) -> String {
        let (start, end) = self.span;
        let output = output.trim_end_matches(['\n', '\r']);
        let mut joined = String::with_capacity(text.len() + output.len());
        joined.push_str(&text[..start]);
        for (at, line) in output.split('\n').enumerate() {
            if at > 0 {
                joined.push('\n');
            }
            if (at > 0 || self.whole_first) && !line.trim_end_matches('\r').is_empty() {
                joined.push_str(&self.indent);
            }
            joined.push_str(line);
        }
        joined.push_str(&text[end - self.tail..]);
        joined
    }
}

/// 单独交出表格会丢掉前面的忽略指令。顶层 HTML 注释只留下叶子范围，不生成可显示的块。
/// 落在顶层块内的注释属于代码、引用、列表等，不能改变外面的忽略状态。
fn prettier_ignored(text: &str, parsed: &markdown::Markdown, start: usize) -> bool {
    let mut depth = 0usize;
    for leaf in parsed
        .leaves
        .iter()
        .take_while(|leaf| leaf.range.end <= start)
    {
        if leaf.range.start > 0 && !text[..leaf.range.start].ends_with('\n') {
            continue;
        }
        let comment = text[leaf.range.clone()].trim_end_matches('\n');
        let Some(body) = comment
            .strip_prefix("<!--")
            .and_then(|body| body.strip_suffix("-->"))
        else {
            continue;
        };
        let directive = body.trim();
        if !directive.starts_with("prettier-ignore")
            || parsed
                .ranges
                .iter()
                .any(|span| span.contains(&leaf.range.start))
        {
            continue;
        }
        match directive {
            "prettier-ignore" if text[leaf.range.end..start].trim().is_empty() => return true,
            "prettier-ignore-start" => depth += 1,
            "prettier-ignore-end" => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth > 0
}

fn byte_span(text: &str, range: &FormatRange) -> (usize, usize) {
    let start = byte_at(text, range.start_offset);
    (start, byte_at(text, range.end_offset).max(start))
}

/// 返回 `line` 开头的空格和制表符。
fn lead(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// 返回两段缩进公共的开头。
fn common<'a>(a: &'a str, b: &str) -> &'a str {
    let same = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y);
    &a[..same.count()]
}

/// 返回 `text` 中第 `units` 个 UTF-16 码元所在的字节位置，超出时返回文本的长度。
fn byte_at(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (at, c) in text.char_indices() {
        if seen >= units {
            return at;
        }
        seen += c.len_utf16();
    }
    text.len()
}
