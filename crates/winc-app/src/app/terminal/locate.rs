//! 认出输出里的「文件:行」和网址：F8 在失败命令的报错之间跳、按住 ⌘ 时的链接都用它。
//!
//! 解析逻辑由 [`winc_editor::goto`] 统一提供，覆盖 `路径:行:列`、`路径(行, 列)`、`路径[行, 列]`、
//! `路径#L10-L20`、`路径:line N`、带空格的引号路径、Windows 盘符路径以及折行跨行的路径和网址。
//! 文件是否存在由调用方按命令运行时的目录查，链接还认不带行号的路径。

pub(crate) use winc_editor::goto::strip_diff_prefix;
use winc_editor::goto::{TargetPos, scan_locations};
use winc_pty::protocol::Line;
use winc_pty::width::cells as char_cells;

/// 一行里认出来的一处位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Location {
    /// 在这一行里从第几格开始。
    pub start: usize,
    /// 结束格（不含）。
    pub end: usize,
    /// 路径，原样（相对路径按命令运行时的目录解析）。
    pub path: String,
    /// 行/列/范围；不带行号的路径为 `None`。
    pub pos: Option<TargetPos>,
}

impl Location {
    /// 起始行号（从 1 起）。
    #[cfg(test)]
    pub(crate) fn line(&self) -> Option<usize> {
        self.pos
            .and_then(|p| p.start_line_col())
            .and_then(|(l, _)| usize::try_from(l).ok())
    }

    /// 起始列号（从 1 起）。
    #[cfg(test)]
    pub(crate) fn col(&self) -> Option<usize> {
        self.pos
            .and_then(|p| p.start_line_col())
            .and_then(|(_, c)| c)
    }
}

/// 折行连在一起的一组显示行里认出来的位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogicalLocation {
    /// 起始所在显示行（相对于传入切片的下标）。
    pub start_row: usize,
    /// 起始格（在 `start_row` 中）。
    pub start_col: usize,
    /// 结束所在显示行（相对于传入切片的下标）。
    pub end_row: usize,
    /// 结束格（在 `end_row` 中，不含）。
    pub end_col: usize,
    /// 路径原文。
    pub path: String,
    /// 附带的位置。
    pub pos: TargetPos,
}

/// 一行里的字和各自的起始格。
fn cells(line: &Line) -> (Vec<char>, Vec<usize>, usize) {
    let mut text = Vec::with_capacity(line.text.len());
    let mut cols = Vec::with_capacity(line.text.len());
    let mut col = 0;
    for (c, w) in char_cells(&line.text) {
        if w == 0 {
            continue;
        }
        text.push(c);
        cols.push(col);
        col += w;
    }
    (text, cols, col)
}

/// 把若干折行连在一起的显示行拼成连续字符和每字在显示行中的 `(行下标, 起始格, 结束格)`。
fn logical_chars(rows: &[&Line]) -> (Vec<char>, Vec<(usize, usize, usize)>) {
    let mut text = Vec::new();
    let mut places = Vec::new();
    for (index, line) in rows.iter().enumerate() {
        let (chars, cols, cell_end) = cells(line);
        for (i, c) in chars.into_iter().enumerate() {
            text.push(c);
            places.push((index, cols[i], cols.get(i + 1).copied().unwrap_or(cell_end)));
        }
    }
    (text, places)
}

/// 一行里所有的位置，按出现的顺序。
///
/// `bare` 为真时也认不带行号的路径。
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn locations(line: &Line, bare: bool) -> Vec<Location> {
    let (text, cols, cell_end) = cells(line);
    let col_of = |i: usize| cols.get(i).copied().unwrap_or(cell_end);
    scan_locations(&text, bare)
        .into_iter()
        .map(|loc| Location {
            start: col_of(loc.start),
            end: col_of(loc.end),
            path: loc.path,
            pos: loc.pos,
        })
        .collect()
}

/// 折行连在一起的几个显示行中，第 `row` 行第 `col` 格上的文件位置（或裸路径）。
///
/// 返回的 `start`、`end` 为该位置在第 `row` 行中占用的格子范围。
pub(crate) fn location_across(
    rows: &[&Line],
    row: usize,
    col: usize,
    bare: bool,
) -> Option<Location> {
    let (text, places) = logical_chars(rows);
    let inside =
        |&(at, start, end): &(usize, usize, usize)| at == row && (start..end).contains(&col);
    scan_locations(&text, bare).into_iter().find_map(|loc| {
        places[loc.start..loc.end].iter().any(inside).then(|| {
            let mut row_cells = places[loc.start..loc.end].iter().filter(|p| p.0 == row);
            let first = row_cells.next().expect("位置覆盖这一行");
            let last = row_cells.next_back().unwrap_or(first);
            Location {
                start: first.1,
                end: last.2,
                path: loc.path,
                pos: loc.pos,
            }
        })
    })
}

/// 折行连在一起的一组显示行中所有带行号的位置（用于 F8 报错跳转）。
pub(crate) fn locations_in_logical(rows: &[&Line]) -> Vec<LogicalLocation> {
    let (text, places) = logical_chars(rows);
    scan_locations(&text, false)
        .into_iter()
        .filter_map(|loc| {
            let pos = loc.pos?;
            let first = *places.get(loc.start)?;
            let last = *places.get(loc.end.saturating_sub(1))?;
            Some(LogicalLocation {
                start_row: first.0,
                start_col: first.1,
                end_row: last.0,
                end_col: last.2,
                path: loc.path,
                pos,
            })
        })
        .collect()
}

/// 一行里的网址：（起始格，结束格，网址）。
#[cfg(test)]
pub(crate) fn urls(line: &Line) -> Vec<(usize, usize, String)> {
    let (text, cols, cell_end) = cells(line);
    let col_of = |i: usize| cols.get(i).copied().unwrap_or(cell_end);
    scan_urls(&text)
        .into_iter()
        .map(|(start, end, url)| (col_of(start), col_of(end), url))
        .collect()
}

/// 折行连在一起的几个显示行中，第 `row` 行第 `col` 格上的网址。
///
/// 返回网址在第 `row` 行里占的格子范围和完整的网址。
pub(crate) fn url_across(rows: &[&Line], row: usize, col: usize) -> Option<(usize, usize, String)> {
    let (text, places) = logical_chars(rows);
    let inside =
        |&(at, start, end): &(usize, usize, usize)| at == row && (start..end).contains(&col);
    scan_urls(&text).into_iter().find_map(|(start, end, url)| {
        places[start..end].iter().any(inside).then(|| {
            let mut cells = places[start..end].iter().filter(|place| place.0 == row);
            let first = cells.next().expect("网址覆盖这一行");
            let last = cells.next_back().unwrap_or(first);
            (first.1, last.2, url)
        })
    })
}

/// 一串字里的网址：（起始下标，结束下标，网址）。
///
/// 认 `http://`、`https://`、`file://` 开头的，到空白、
/// 引号、尖括号为止；末尾的标点和没配对的右括号不算。
fn scan_urls(text: &[char]) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let starts = ["https://", "http://", "file://"]
            .iter()
            .any(|p| rest.iter().take(p.len()).copied().eq(p.chars()));
        if !starts || (i > 0 && text[i - 1].is_alphanumeric()) {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < text.len()
            && !text[end].is_whitespace()
            && !matches!(text[end], '"' | '\'' | '<' | '>' | '`')
        {
            end += 1;
        }
        while let Some(&last) = text[i..end].last() {
            let unmatched = |open: char, close: char| {
                last == close
                    && text[i..end].iter().filter(|&&c| c == close).count()
                        > text[i..end].iter().filter(|&&c| c == open).count()
            };
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?')
                || unmatched('(', ')')
                || unmatched('[', ']')
            {
                end -= 1;
            } else {
                break;
            }
        }
        let url: String = text[i..end].iter().collect();
        if url.len() > 8 {
            out.push((i, end, url));
        }
        i = end.max(i + 1);
    }
    out
}

#[cfg(test)]
mod tests;
