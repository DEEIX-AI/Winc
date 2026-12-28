//! `` ```ascii `` 代码块的解析：把 ASCII 图（方框、文字、横向和竖向的连线）转成结构，
//! 布局、绘制和导出 SVG 由 `winc-typeset` 的预览完成。
//!
//! 支持同一行里的方框节点 `[文字]`、普通文字节点和两者之间的横向连线（`-->`、`==>`、
//! `──▶` 等），以及单独成行、只由竖线和箭头组成的竖向连线（`|`、`▼`、`↑` 等）。竖向连线
//! 按源文本的列连到上一行和下一行中位于该列的节点。
//!
//! 不是图（没有连线，或出现不支持绘制的框线字符）时 [`parse`] 返回 `None`，代码块照常
//! 显示原文。

use std::ops::Range;

use unicode_width::UnicodeWidthChar;

/// 最多允许的行数、节点总数、每行节点数和连线数：超过时不当图处理，避免很长的代码块
/// 排版过慢或占用过多内存。
const MAX_ROWS: usize = 64;
const MAX_NODES: usize = 128;
const MAX_LINKS: usize = 128;
const MAX_COLUMNS: usize = 400;

/// 代码块的语言是否为 `ascii`（不区分大小写）：按 ASCII 图渲染，认不出图时仍按代码块显示。
pub fn is_ascii_lang(lang: &str) -> bool {
    lang.eq_ignore_ascii_case("ascii")
}

/// 代码块的语言是否为纯文本（没有写语言，或 `text`、`txt`、`plain`、`plaintext`）：
/// 内容能解析成 ASCII 图时按图渲染。
pub fn is_plain_lang(lang: &str) -> bool {
    matches!(
        lang.to_ascii_lowercase().as_str(),
        "" | "text" | "txt" | "plain" | "plaintext"
    )
}

/// 代码块的语言是否可能按 ASCII 图渲染（见 [`is_ascii_lang`]、[`is_plain_lang`]）。
pub fn is_diagram_lang(lang: &str) -> bool {
    is_ascii_lang(lang) || is_plain_lang(lang)
}

/// 一张 ASCII 图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagram {
    /// 各行的节点，按从上到下的顺序；每行至少有一个节点。
    pub rows: Vec<Row>,
    /// 行与行之间的竖向连线，按出现的先后排列。
    pub edges: Vec<Edge>,
}

/// 图的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// 这一行的节点，按从左到右的顺序。
    pub nodes: Vec<Node>,
    /// 相邻节点之间的横向连线：`links[i]` 位于 `nodes[i]` 和 `nodes[i + 1]` 之间，长度总为
    /// `nodes.len().saturating_sub(1)`，没有连线时为 `None`。
    pub links: Vec<Option<Link>>,
}

/// 一行里的一个节点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// 显示的文字：方框节点去掉方括号和两侧空白，普通文字去掉首尾空白、保留词间的空格。
    pub text: String,
    /// 是否画成方框（源码中写作 `[文字]`）。
    pub boxed: bool,
    /// 在源文本中的显示列范围（宽字符占两列，从 0 起，含两端）。
    pub cols: Range<usize>,
}

/// 横向连线的线型和两端的箭头。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    /// 是否画成双线（`==>`、`══▶`）。
    pub double: bool,
    /// 右端是否有箭头。
    pub right: bool,
    /// 左端是否有箭头（`<--`、`<==`）。
    pub left: bool,
}

/// 竖向连线末端的箭头。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// 没有箭头（只有竖线）。
    None,
    /// 朝下（`▼`、`↓`、`v`）。
    Down,
    /// 朝上（`▲`、`↑`、`^`）。
    Up,
}

/// 行与行之间的竖向连线。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    /// 连线上端的行号（[`Diagram::rows`] 的序号）。
    pub from: usize,
    /// 连线下端的行号，总为 `from + 1`。
    pub to: usize,
    /// 连线在源文本中的显示列（`|`、`▼` 所在列）。
    pub col: usize,
    /// 连线末端的箭头。
    pub end: End,
}

/// 解析一张 ASCII 图；不像一张图时返回 `None`。
pub fn parse(source: &str) -> Option<Diagram> {
    let mut rows: Vec<Row> = Vec::new();
    let mut edges: Vec<Edge> = Vec::new();
    // 自上一内容行以来累积的竖向连线的各列和箭头：列、箭头方向。
    let mut pending: Vec<(usize, End)> = Vec::new();
    let mut nodes = 0usize;
    let mut links = 0usize;
    let mut boxed = 0usize;
    let mut headed = 0usize;
    for raw in source.lines() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        if let Some(marks) = vertical_marks(line) {
            // 开头或末尾的竖向连线不属于任何两行之间：整块不当图处理。
            if rows.is_empty() {
                return None;
            }
            for (col, end) in marks {
                match pending.iter_mut().find(|(c, _)| *c == col) {
                    Some(entry) => {
                        if end != End::None {
                            entry.1 = end;
                        }
                    }
                    None => pending.push((col, end)),
                }
            }
            continue;
        }
        if let Some(prev) = rows.len().checked_sub(1) {
            for &(col, end) in &pending {
                headed += usize::from(end != End::None);
                edges.push(Edge {
                    from: prev,
                    to: rows.len(),
                    col,
                    end,
                });
            }
        }
        pending.clear();
        let row = parse_row(line)?;
        nodes += row.nodes.len();
        boxed += row.nodes.iter().filter(|n| n.boxed).count();
        for link in row.links.iter().flatten() {
            links += 1;
            headed += usize::from(link.left || link.right);
        }
        if rows.len() >= MAX_ROWS
            || nodes > MAX_NODES
            || links > MAX_LINKS
            || edges.len() > MAX_LINKS
        {
            return None;
        }
        rows.push(row);
    }
    // 末尾的竖向连线没有下端：不算图。
    if !pending.is_empty() {
        return None;
    }
    // 至少两个节点、至少一条连线，并且有方框或箭头，才当作图：只有横线和竖线的普通文字
    // （如 `a === b`）仍按代码块显示。
    (!rows.is_empty() && nodes >= 2 && links + edges.len() >= 1 && (boxed > 0 || headed > 0))
        .then_some(Diagram { rows, edges })
}

/// 一行是否只由竖向连线的字符组成：是时返回各连线的列和箭头。
fn vertical_marks(line: &str) -> Option<Vec<(usize, End)>> {
    let mut marks: Vec<(usize, End)> = Vec::new();
    let mut col = 0;
    let mut any = false;
    for c in line.chars() {
        let end = match c {
            ' ' | '\t' => None,
            '|' | '│' | '┃' => {
                any = true;
                Some(End::None)
            }
            '▼' | '↓' | 'v' | 'V' | '▾' | '▿' | '⬇' => {
                any = true;
                Some(End::Down)
            }
            '▲' | '↑' | '^' | '▴' | '▵' | '⬆' => {
                any = true;
                Some(End::Up)
            }
            _ => return None,
        };
        if let Some(end) = end {
            match marks.iter_mut().find(|(c, _)| *c == col) {
                Some(entry) => {
                    if end != End::None {
                        entry.1 = end;
                    }
                }
                None => marks.push((col, end)),
            }
        }
        col += width(c);
    }
    any.then_some(marks)
}

/// 一个字符占的显示列数。
fn width(c: char) -> usize {
    UnicodeWidthChar::width(c).unwrap_or(0)
}

/// 一行中的一项：节点或横向连线。
enum Token {
    Node(Node),
    Link(Link),
}

/// 解析一行：方框节点、普通文字节点和横向连线。
fn parse_row(line: &str) -> Option<Row> {
    let chars: Vec<char> = line.chars().collect();
    // 不支持绘制的框线字符：整块不当图处理，照常显示代码。
    if chars.iter().any(|c| {
        matches!(
            c,
            '┌' | '┐'
                | '└'
                | '┘'
                | '├'
                | '┤'
                | '┬'
                | '┴'
                | '┼'
                | '╭'
                | '╮'
                | '╰'
                | '╯'
                | '╱'
                | '╲'
                | '╳'
        )
    }) {
        return None;
    }
    // `+---+` 这类只用加号、横线和竖线画出的边框行：不支持。
    let trimmed = line.trim();
    if trimmed.contains('+') && trimmed.chars().all(|c| matches!(c, '+' | '-' | '=' | '|')) {
        return None;
    }
    // 每行不超过列数上限。
    let mut total = 0;
    for &c in &chars {
        total += width(c);
        if total > MAX_COLUMNS {
            return None;
        }
    }

    let mut tokens: Vec<Token> = Vec::new();
    // 还没有结束的普通文字及其首尾非空白字符的列。
    let mut text = String::new();
    let mut text_cols: Option<(usize, usize)> = None;
    let mut i = 0;
    let mut col = 0;
    // 上一个是横向连线（`[A]-->[B]` 中紧跟在箭头后的 `[` 也是方框）。
    let mut after_arrow = false;
    while i < chars.len() {
        let c = chars[i];
        let w = width(c);
        // 方框节点：位于行首、空白之后或箭头之后的 `[文字]`，文字非空且不含方括号。
        if c == '['
            && (i == 0 || chars[i - 1].is_whitespace() || after_arrow)
            && let Some(close) = find_close(&chars, i + 1)
        {
            let inner: String = chars[i + 1..close].iter().collect();
            if !inner.trim().is_empty() && !inner.contains(['[', ']']) {
                flush_text(&mut text, &mut text_cols, &mut tokens);
                let end_col = col + chars[i..=close].iter().map(|&c| width(c)).sum::<usize>() - 1;
                tokens.push(Token::Node(Node {
                    text: inner.trim().to_owned(),
                    boxed: true,
                    cols: col..end_col,
                }));
                i = close + 1;
                col = end_col + 1;
                after_arrow = false;
                continue;
            }
        }
        // 横向连线。
        if let Some((link, len, w)) = arrow_at(&chars, i) {
            flush_text(&mut text, &mut text_cols, &mut tokens);
            tokens.push(Token::Link(link));
            i += len;
            col += w;
            after_arrow = true;
            continue;
        }
        // 普通文字：记下首尾非空白字符的列。
        if !c.is_whitespace() {
            match &mut text_cols {
                Some((_, end)) => *end = col + w - 1,
                None => text_cols = Some((col, col + w - 1)),
            }
        }
        text.push(c);
        i += 1;
        col += w;
        after_arrow = false;
    }
    flush_text(&mut text, &mut text_cols, &mut tokens);

    // 按“节点—连线—节点”整理：开头、结尾没有节点的连线去掉，连续的两条连线合并。
    let mut nodes: Vec<Node> = Vec::new();
    let mut links: Vec<Option<Link>> = Vec::new();
    let mut pending: Option<Link> = None;
    for token in tokens {
        match token {
            Token::Node(node) => {
                if !nodes.is_empty() {
                    links.push(pending.take());
                }
                pending = None;
                nodes.push(node);
            }
            Token::Link(link) => {
                // 还没有节点时开头的连线没有起点，丢掉。
                if nodes.is_empty() {
                    continue;
                }
                match &mut pending {
                    Some(last) => {
                        last.double |= link.double;
                        last.left |= link.left;
                        last.right |= link.right;
                    }
                    None => pending = Some(link),
                }
            }
        }
    }
    if nodes.is_empty() {
        return None;
    }
    Some(Row { nodes, links })
}

/// 把还没有结束的普通文字加入 `tokens`。
fn flush_text(text: &mut String, cols: &mut Option<(usize, usize)>, tokens: &mut Vec<Token>) {
    if let Some((start, end)) = cols.take() {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            tokens.push(Token::Node(Node {
                text: trimmed.to_owned(),
                boxed: false,
                cols: start..end,
            }));
        }
    }
    text.clear();
}

/// 从 `start` 起找方框的右括号 `]`：同一行内、中间不含方括号。
fn find_close(chars: &[char], start: usize) -> Option<usize> {
    for (k, &c) in chars.iter().enumerate().skip(start) {
        match c {
            ']' => return Some(k),
            '[' => return None,
            _ => {}
        }
    }
    None
}

/// 返回从 `chars[i]` 起的横向连线：线型、占的字符数和显示列数。
fn arrow_at(chars: &[char], i: usize) -> Option<(Link, usize, usize)> {
    let first = chars[i];
    // 单字符箭头。
    if let Some(double) = single_arrow(first) {
        let link = Link {
            double,
            right: true,
            left: false,
        };
        return Some((link, 1, width(first)));
    }
    // 左箭头：`<--`、`◀──`。
    let (left, mut j) = if matches!(first, '<' | '◀' | '◄' | '◂') {
        (true, i + 1)
    } else {
        (false, i)
    };
    // 横线：`-`、`=`、`─`、`═`、`—`、`–`。
    let start = j;
    let mut double = false;
    while j < chars.len() && is_line_char(chars[j]) {
        double |= matches!(chars[j], '=' | '═');
        j += 1;
    }
    let run = j - start;
    // 右箭头：`>`、`▶` 等。
    let (right, end) = if j < chars.len()
        && matches!(
            chars[j],
            '>' | '▶' | '►' | '▸' | '→' | '⇒' | '⟶' | '⟹' | '➔' | '➜'
        ) {
        (true, j + 1)
    } else {
        (false, j)
    };
    let valid = match (left, right) {
        (_, true) => run >= 1,
        (true, false) => run >= 2,
        (false, false) => run >= 3,
    };
    if !valid {
        return None;
    }
    let width_sum: usize = chars[i..end].iter().map(|&c| width(c)).sum();
    Some((
        Link {
            double,
            left,
            right,
        },
        end - i,
        width_sum,
    ))
}

/// 单字符箭头：返回是否画成双线；单字符箭头都指向右。
fn single_arrow(c: char) -> Option<bool> {
    match c {
        '→' | '➔' | '➜' | '➝' | '➞' | '➡' | '⟶' | '▶' | '►' | '▸' => {
            Some(false)
        }
        '⇒' | '⟹' => Some(true),
        _ => None,
    }
}

/// 是否为横线的字符。
fn is_line_char(c: char) -> bool {
    matches!(c, '-' | '=' | '─' | '═' | '—' | '–')
}

#[cfg(test)]
mod tests;
