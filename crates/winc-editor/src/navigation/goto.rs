//! 跳转位置解析：从快速打开查询、跳转条输入框、URL 片段和文本输出中解析「路径 + 行/列/范围/偏移」。
//!
//! 统一提供：
//! - [`TargetPos`]：目标位置（1 起行列/范围，或 0 起字符偏移）；
//! - [`parse_goto_input`]：跳转条（`⌃G`）和快速打开（`⌘P`）中的 `:行[:列]`、`::偏移`、负数倒数行与范围；
//! - [`parse_fragment_target`]：URL 片段 `#L10`、`#L10-L20`、`#L10C5` 等；
//! - [`split_filter_range`]：从 `文件:行:列`、`文件(行, 列)`、`文件#L10`、`文件:line 10` 等中拆出路径与位置；
//! - [`scan_locations`]：在终端输出或源代码单行文本中扫描文件路径和位置。

use std::ops::Range;
use std::path::Path;

/// `git diff` 输出的相对路径常带 `a/` 或 `b/` 前缀；剥离该前缀以便回退查找真实文件。
pub fn strip_diff_prefix(path: &Path) -> Option<&Path> {
    let text = path.to_str()?;
    let stripped = text
        .strip_prefix("a/")
        .or_else(|| text.strip_prefix("b/"))
        .or_else(|| text.strip_prefix("a\\"))
        .or_else(|| text.strip_prefix("b\\"))?;
    (!stripped.is_empty()).then(|| Path::new(stripped))
}

/// 跳转目标位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPos {
    /// 行号（从 1 起；正数从文件头起，负数从文件尾倒数，不会为 0）、可选列号（从 1 起）、
    /// 以及可选的选区结束行与结束列（均从 1 起）。
    LineCol {
        /// 行号（从 1 起；负数表示从文件末尾倒数）。
        line: i64,
        /// 列号（从 1 起）。
        col: Option<usize>,
        /// 选区结束行号（从 1 起）。
        end_line: Option<usize>,
        /// 选区结束列号（从 1 起）。
        end_col: Option<usize>,
    },
    /// 文档字符偏移（从 0 起；非负数从开头起，负数从末尾倒数）。
    Offset(isize),
}

impl TargetPos {
    /// 创建只指定行号（从 1 起）的 [`TargetPos::LineCol`]。
    pub const fn line(line: i64) -> Self {
        Self::LineCol {
            line,
            col: None,
            end_line: None,
            end_col: None,
        }
    }

    /// 创建指定行号和列号（均从 1 起）的 [`TargetPos::LineCol`]。
    pub const fn line_col(line: i64, col: usize) -> Self {
        Self::LineCol {
            line,
            col: Some(col),
            end_line: None,
            end_col: None,
        }
    }

    /// 返回用于 CLI 等传统接口的 0 起 `(行, 可选列)`；为负数行或字符偏移时返回 `None`。
    pub fn line_col_0(&self) -> Option<(usize, Option<usize>)> {
        match *self {
            Self::LineCol { line, col, .. } if line > 0 => {
                Some(((line - 1) as usize, col.map(|c| c.saturating_sub(1))))
            }
            _ => None,
        }
    }

    /// 返回适合状态显示或测试检查的起始 1 起行号与可选列号。
    pub fn start_line_col(&self) -> Option<(i64, Option<usize>)> {
        match *self {
            Self::LineCol { line, col, .. } => Some((line, col)),
            Self::Offset(_) => None,
        }
    }

    /// 把目标位置解析为文档内的 `(起始字符偏移, 结束字符偏移)`。
    pub fn resolve(
        &self,
        total_lines: usize,
        total_chars: usize,
        line_col_to_pos: impl Fn(usize, usize) -> usize,
        line_len: impl Fn(usize) -> usize,
    ) -> (usize, usize) {
        match *self {
            Self::Offset(off) => {
                let pos = if off >= 0 {
                    (off as usize).min(total_chars)
                } else {
                    total_chars.saturating_sub(off.unsigned_abs())
                };
                (pos, pos)
            }
            Self::LineCol {
                line,
                col,
                end_line,
                end_col,
            } => {
                if total_lines == 0 {
                    return (0, 0);
                }
                let line0 = if line > 0 {
                    (line as usize).saturating_sub(1).min(total_lines - 1)
                } else {
                    total_lines.saturating_sub(line.unsigned_abs() as usize)
                };
                let col0 = col.unwrap_or(1).saturating_sub(1);
                let start = line_col_to_pos(line0, col0);
                if end_line.is_none() && end_col.is_none() {
                    return (start, start);
                }
                let end_line0 = end_line
                    .unwrap_or(line0 + 1)
                    .saturating_sub(1)
                    .min(total_lines - 1);
                let end = match end_col {
                    Some(ec) => line_col_to_pos(end_line0, ec.saturating_sub(1)),
                    None => line_col_to_pos(end_line0, line_len(end_line0)),
                };
                (start, end.max(start))
            }
        }
    }
}

/// 在一行文本中扫描到的位置（字符下标，从 0 起）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedLocation {
    /// 识别范围的起始字符下标。
    pub start: usize,
    /// 识别范围的结束字符下标（不含）。
    pub end: usize,
    /// 路径原文（不含周围引号和行列后缀）。
    pub path: String,
    /// 附带的行/列/范围；裸路径为 `None`。
    pub pos: Option<TargetPos>,
}

/// 解析正整数（1..=9 位数字，值 > 0）。
fn parse_pos_usize(s: &str) -> Option<usize> {
    (!s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse::<usize>().ok())
        .flatten()
        .filter(|&n| n > 0)
}

/// 解析非零有符号整数（`-10` 或 `42`，1..=9 位数字）。
fn parse_nonzero_i64(s: &str) -> Option<i64> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    (!digits.is_empty() && digits.len() <= 9 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse::<i64>().ok())
        .flatten()
        .filter(|&n| n != 0)
}

/// 解析有符号偏移量（允许 `0`，如 `::0`、`::500`、`::-100`）。
fn parse_signed_isize(s: &str) -> Option<isize> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    (!digits.is_empty() && digits.len() <= 12 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse::<isize>().ok())
        .flatten()
}

/// 解析形如 `L10`、`L10-L20`、`L10C5`、`L10C5-L20C10`、`L10:5` 的 GitHub/L-style 标记（不区分大小写）。
fn parse_lc_spec_mode(s: &str, lenient: bool) -> Option<TargetPos> {
    let rest = s.strip_prefix(['L', 'l'])?;
    let (start_part, end_part) = match rest.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    let (line, col) = parse_lc_point_mode(start_part, lenient)?;
    let Some(end_raw) = end_part else {
        return Some(TargetPos::LineCol {
            line: line as i64,
            col,
            end_line: None,
            end_col: None,
        });
    };
    let end_trimmed = end_raw.strip_prefix(['L', 'l']).unwrap_or(end_raw);
    if end_trimmed.is_empty() && lenient {
        return Some(TargetPos::LineCol {
            line: line as i64,
            col,
            end_line: None,
            end_col: None,
        });
    }
    if let Some((el, ec)) = parse_lc_point_mode(end_trimmed, lenient) {
        // `L10C5-20`：没有 `L` 且没有 `C`/`:` 时按结束列处理；带 `L` 或 `C`/`:` 时按结束行/列处理。
        if !end_raw.starts_with(['L', 'l'])
            && col.is_some()
            && ec.is_none()
            && !end_trimmed.contains(['C', 'c', ':'])
        {
            return Some(TargetPos::LineCol {
                line: line as i64,
                col,
                end_line: Some(line),
                end_col: Some(el),
            });
        }
        return Some(TargetPos::LineCol {
            line: line as i64,
            col,
            end_line: Some(el),
            end_col: ec,
        });
    }
    None
}

fn parse_lc_point_mode(s: &str, lenient: bool) -> Option<(usize, Option<usize>)> {
    if let Some((l, c)) = s.split_once(['C', 'c', ':']) {
        let line = parse_pos_usize(l)?;
        if c.is_empty() && lenient {
            return Some((line, None));
        }
        Some((line, Some(parse_pos_usize(c)?)))
    } else {
        Some((parse_pos_usize(s)?, None))
    }
}

/// 解析正数行列与范围：`10`、`10:5`、`10,5`、`10.5`、`10-20`、`10:5-20`、`10:5-12:8`。
///
/// `allow_dot` 控制是否把 `.` 视作行列分隔符；`lenient` 为真时允许输入到一半的不完整结尾
/// （如 `10-`、`10:5-`、`10:`、`10, `、`10:5-12:`）。
fn parse_positive_range_mode(
    s: &str,
    allow_dot: bool,
    allow_space_after_comma: bool,
    lenient: bool,
) -> Option<TargetPos> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let parse_point = |part: &str| -> Option<(usize, Option<usize>)> {
        let part = part.trim();
        let split = part
            .split_once(':')
            .or_else(|| part.split_once(','))
            .or_else(|| allow_dot.then(|| part.split_once('.')).flatten());
        if let Some((a, b)) = split {
            let line = parse_pos_usize(a.trim())?;
            let b = if allow_space_after_comma { b.trim() } else { b };
            if b.is_empty() && lenient {
                return Some((line, None));
            }
            return Some((line, Some(parse_pos_usize(b)?)));
        }
        Some((parse_pos_usize(part)?, None))
    };

    if let Some((left, right)) = s.split_once('-') {
        let left = left.trim();
        let right = right.trim();
        let (line, col) = parse_point(left)?;
        if right.is_empty() {
            return lenient.then_some(TargetPos::LineCol {
                line: line as i64,
                col,
                end_line: None,
                end_col: None,
            });
        }
        let has_sep = right.contains([':', ',']) || (allow_dot && right.contains('.'));
        if has_sep {
            let (end_line, end_col) = parse_point(right)?;
            return Some(TargetPos::LineCol {
                line: line as i64,
                col,
                end_line: Some(end_line),
                end_col,
            });
        }
        let n = parse_pos_usize(right)?;
        return Some(if col.is_some() {
            TargetPos::LineCol {
                line: line as i64,
                col,
                end_line: Some(line),
                end_col: Some(n),
            }
        } else {
            TargetPos::LineCol {
                line: line as i64,
                col: None,
                end_line: Some(n),
                end_col: None,
            }
        });
    }

    let (line, col) = parse_point(s)?;
    Some(TargetPos::LineCol {
        line: line as i64,
        col,
        end_line: None,
        end_col: None,
    })
}

fn parse_positive_range(
    s: &str,
    allow_dot: bool,
    allow_space_after_comma: bool,
) -> Option<TargetPos> {
    parse_positive_range_mode(s, allow_dot, allow_space_after_comma, false)
}

/// 解析跳转条（`⌃G`）或快速打开 `:行[:列]` / `::偏移` 的输入。
///
/// 对未输入完的后缀保持宽容（如 `:10-`、`:10:5-`、`:10:`、`:L10-L`），支持：
/// - `42`、`:42`、`42:5`、`42,5`、`42, 5`
/// - 负数倒数行：`:-10`、`-10`、`-10:5`
/// - 字符偏移：`::500`、`::-100`、`::0`
/// - 行/列范围：`10-20`、`10:5-20`、`10:5-12:8`、`L10-L20`
pub fn parse_goto_input(input: &str) -> Option<TargetPos> {
    let trimmed = input.trim();
    if let Some(rest) = trimmed.strip_prefix("::") {
        let off = parse_signed_isize(rest.trim())?;
        return Some(TargetPos::Offset(off));
    }
    let s = trimmed.strip_prefix(':').unwrap_or(trimmed).trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with(['L', 'l'])
        && let Some(pos) = parse_lc_spec_mode(s, true)
    {
        return Some(pos);
    }
    // 负数行号（`-10`、`-10:`、`-10:5`、`-10,5`）。
    if s.starts_with('-') {
        if let Some((l, c)) = s.split_once([':', ',']) {
            let line = parse_nonzero_i64(l.trim())?;
            let c = c.trim();
            if c.is_empty() {
                return Some(TargetPos::line(line));
            }
            let col = parse_pos_usize(c)?;
            return Some(TargetPos::line_col(line, col));
        }
        let line = parse_nonzero_i64(s)?;
        return Some(TargetPos::line(line));
    }
    parse_positive_range_mode(s, false, true, true)
}

/// 解析 URL 片段中的行/列位置：`#L10`、`#L10-L20`、`#L10C5`、`#L10C5-L20C10`、`#10`、`#10:5`、`#10,5`。
///
/// 普通的 Markdown 标题锚点（如 `#overview`、`#section-1`）返回 `None`。
pub fn parse_fragment_target(fragment: &str) -> Option<TargetPos> {
    let s = fragment.strip_prefix('#').unwrap_or(fragment).trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with(['L', 'l'])
        && let Some(pos) = parse_lc_spec_mode(s, false)
    {
        return Some(pos);
    }
    parse_positive_range(s, false, false)
}

/// 判断前缀是否可以作为非空文件路径（排除空串、纯分隔符结尾和单独的 Windows 盘符 `C:`）。
fn valid_file_prefix(prefix: &str) -> bool {
    if prefix.is_empty() {
        return false;
    }
    let bytes = prefix.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    !prefix.ends_with(['/', '\\', ':'])
}

/// 从快速打开或 CLI 参数 `query` 中拆出文件路径前缀与末尾的位置后缀。
///
/// 支持：
/// - 纯跳转：`":42"`、`":42:5"`、`"::500"`、`":-10"` -> `("", Some(...))`
/// - 冒号/井号/逗号/括号/方括号：`file:42`、`file:42:7`、`file:42:`（grep/rustc 尾冒号）、`file:42,7`、
///   `file:42.7`、`file:10-20`、`file:10:5-12:8`、`file#10`、`file#L10`、`file#L10-L20`、`file,10`、`file,10,5`、
///   `file(10)`、`file(10,5)`、`file(10, 5)`、`file[10]`、`file[10, 5]`、`file[10:5]`
/// - 自然语言后缀：`file:line 10`、`file:line 10, col 5`、`file, line 10, column 5`
/// - 正确保留 Windows 盘符（`C:\a\b.rs:10:5` -> `("C:\\a\\b.rs", Some(...))`）。
pub fn split_filter_range(query: &str) -> (&str, Option<TargetPos>) {
    let trimmed_start = query.trim_start();
    if trimmed_start.starts_with(':') {
        if let Some(pos) = parse_goto_input(trimmed_start) {
            return ("", Some(pos));
        }
        return (query, None);
    }

    let trimmed = query.trim_end();
    if let Some(found) = try_split_suffix(trimmed) {
        return (found.0, Some(found.1));
    }
    // 兼容 `grep` / `rustc` 复制时末尾多带一个冒号：`src/main.rs:42:`、`src/main.rs:42:5:`。
    if let Some(no_trailing) = trimmed.strip_suffix(':')
        && let Some(found) = try_split_suffix(no_trailing)
    {
        return (found.0, Some(found.1));
    }
    (query, None)
}

fn try_split_suffix(s: &str) -> Option<(&str, TargetPos)> {
    // 1. 圆括号 / 方括号后缀：`file(3, 15)`、`file[3:15]`。
    if let Some(inner_start) = s.rfind('(')
        && s.ends_with(')')
    {
        let prefix = s[..inner_start].trim_end();
        let inner = &s[inner_start + 1..s.len() - 1];
        if valid_file_prefix(prefix)
            && let Some(pos) = parse_bracket_inner(inner)
        {
            return Some((prefix, pos));
        }
    }
    if let Some(inner_start) = s.rfind('[')
        && s.ends_with(']')
    {
        let prefix = s[..inner_start].trim_end();
        let inner = &s[inner_start + 1..s.len() - 1];
        if valid_file_prefix(prefix)
            && let Some(pos) = parse_bracket_inner(inner)
        {
            return Some((prefix, pos));
        }
    }

    // 2. 自然语言后缀：`file:line 10` / `file, line 10, col 5`。
    if let Some((prefix, pos)) = split_prose_suffix(s)
        && valid_file_prefix(prefix)
    {
        return Some((prefix, pos));
    }

    // 3. `#` 片段：`file#L10`、`file#10:5`、`file#L10-L20`。
    if let Some(hash) = s.rfind('#') {
        let prefix = &s[..hash];
        let frag = &s[hash + 1..];
        if valid_file_prefix(prefix)
            && let Some(pos) = parse_fragment_target(frag)
        {
            return Some((prefix, pos));
        }
    }

    // 4. `:` 或 `,` 结尾的行列：`file:10`、`file:10:5`、`file:10:5-20`、`file,10`、`file,10,5`。
    split_delimited_suffix(s)
}

fn parse_bracket_inner(inner: &str) -> Option<TargetPos> {
    parse_bracket_inner_mode(inner, false)
}

fn parse_bracket_inner_mode(inner: &str, lenient: bool) -> Option<TargetPos> {
    let trimmed = inner.trim();
    // 支持 `(10)`、`(10, 5)`、`(10,5-20)`、`(10:5)` 以及 MSVC/MSBuild 四元组 `(10, 5, 12, 8)`。
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
    if parts.len() == 4 {
        if let (Some(l), Some(c), Some(el)) = (
            parse_pos_usize(parts[0]),
            parse_pos_usize(parts[1]),
            parse_pos_usize(parts[2]),
        ) {
            if let Some(ec) = parse_pos_usize(parts[3]) {
                return Some(TargetPos::LineCol {
                    line: l as i64,
                    col: Some(c),
                    end_line: Some(el),
                    end_col: Some(ec),
                });
            }
            if lenient && parts[3].is_empty() {
                return Some(TargetPos::LineCol {
                    line: l as i64,
                    col: Some(c),
                    end_line: Some(el),
                    end_col: None,
                });
            }
        }
        return None;
    }
    if lenient
        && parts.len() == 3
        && let (Some(l), Some(c)) = (parse_pos_usize(parts[0]), parse_pos_usize(parts[1]))
    {
        if parts[2].is_empty() {
            return Some(TargetPos::line_col(l as i64, c));
        }
        if let Some(el) = parse_pos_usize(parts[2]) {
            return Some(TargetPos::LineCol {
                line: l as i64,
                col: Some(c),
                end_line: Some(el),
                end_col: None,
            });
        }
    }
    parse_positive_range_mode(trimmed, false, true, lenient)
}

/// 拆分 `file:line 10`、`file:line 10, col 5`、`file, line 10, column 5`。
fn split_prose_suffix(s: &str) -> Option<(&str, TargetPos)> {
    let lower = s.to_ascii_lowercase();
    for marker in [":line ", ": line ", ", line ", ", lines "] {
        if let Some(idx) = lower.rfind(marker) {
            let prefix = s[..idx].trim_end();
            let rest = s[idx + marker.len()..].trim();
            if let Some(pos) = parse_prose_tail_mode(rest, false) {
                return Some((prefix, pos));
            }
        }
    }
    None
}

/// 解析 `10`、`10-20`、`10, col 5`、`10, column 5`、`10, character 5`、`10, characters 5-12`。
fn parse_prose_tail_mode(rest: &str, lenient: bool) -> Option<TargetPos> {
    let rest = rest.trim();
    let (line_part, col_part) = match rest.split_once(',') {
        Some((l, c)) => (l.trim(), Some(c.trim())),
        None => (rest, None),
    };
    let (line, end_line) = if let Some((a, b)) = line_part.split_once('-') {
        let l = parse_pos_usize(a.trim())?;
        let b = b.trim();
        if b.is_empty() && lenient {
            (l, None)
        } else {
            (l, Some(parse_pos_usize(b)?))
        }
    } else {
        (parse_pos_usize(line_part)?, None)
    };
    let Some(col_raw) = col_part else {
        return Some(TargetPos::LineCol {
            line: line as i64,
            col: None,
            end_line,
            end_col: None,
        });
    };
    let lower = col_raw.to_ascii_lowercase();
    let keywords = [
        "column ",
        "columns ",
        "col ",
        "character ",
        "characters ",
        "char ",
    ];
    let matched_kw = keywords
        .iter()
        .find_map(|kw| lower.strip_prefix(kw).map(|_| col_raw[kw.len()..].trim()));
    let Some(num_str) = matched_kw else {
        if lenient
            && (lower.is_empty()
                || keywords
                    .iter()
                    .any(|kw| kw.trim_end().starts_with(lower.as_str())))
        {
            return Some(TargetPos::LineCol {
                line: line as i64,
                col: None,
                end_line,
                end_col: None,
            });
        }
        return None;
    };
    if num_str.is_empty() && lenient {
        return Some(TargetPos::LineCol {
            line: line as i64,
            col: None,
            end_line,
            end_col: None,
        });
    }
    if let Some((a, b)) = num_str.split_once('-') {
        let c = parse_pos_usize(a.trim())?;
        let b = b.trim();
        if b.is_empty() && lenient {
            return Some(TargetPos::LineCol {
                line: line as i64,
                col: Some(c),
                end_line,
                end_col: None,
            });
        }
        let ec = parse_pos_usize(b)?;
        return Some(TargetPos::LineCol {
            line: line as i64,
            col: Some(c),
            end_line: end_line.or(Some(line)),
            end_col: Some(ec),
        });
    }
    let col = parse_pos_usize(num_str)?;
    Some(TargetPos::LineCol {
        line: line as i64,
        col: Some(col),
        end_line,
        end_col: None,
    })
}

/// 从末尾拆分 `file:line[:col[-...]]`、`file,line[,col]`。
fn split_delimited_suffix(s: &str) -> Option<(&str, TargetPos)> {
    split_delimited_mode(s, false)
}

fn split_delimited_mode(s: &str, lenient: bool) -> Option<(&str, TargetPos)> {
    // 尝试找倒数第一或第二个 `:` 或 `,`，优先匹配尽可能完整的位置后缀（如 `file:10:5` 而不是把 `file:10` 当路径）。
    let mut positions: Vec<usize> = s
        .char_indices()
        .filter_map(|(idx, ch)| matches!(ch, ':' | ',').then_some(idx))
        .collect();
    positions.reverse();
    // 先试最靠左的合法分割点（最多回退 3 个分隔符，覆盖 `:10:5-12:8`）。
    let limit = positions.len().min(3);
    let mut best: Option<(&str, TargetPos)> = None;
    for &idx in &positions[..limit] {
        let raw_prefix = &s[..idx];
        let prefix = if lenient {
            unquote_prefix(raw_prefix)
        } else {
            raw_prefix
        };
        let tail = &s[idx + 1..];
        if !valid_file_prefix(prefix) {
            continue;
        }
        // `,` 分隔仅限紧接非空白的路径字符（避免 `"a", 10` 被误当普通 `,10`）。
        if s.as_bytes()[idx] == b',' && raw_prefix.ends_with(char::is_whitespace) {
            continue;
        }
        if let Some(pos) = parse_positive_range_mode(tail, true, s.as_bytes()[idx] == b':', lenient)
        {
            best = Some((prefix, pos));
        }
    }
    best
}

fn unquote_prefix(prefix: &str) -> &str {
    let p = prefix.trim();
    if p.len() >= 2
        && ((p.starts_with('"') && p.ends_with('"')) || (p.starts_with('\'') && p.ends_with('\'')))
    {
        return &p[1..p.len() - 1];
    }
    p
}

/// 面向快速打开（`⌘P`）的渐进式拆分：在完整格式之外，宽容对待正在键入中的未完成后缀
/// （如 `main.rs:10-`、`main.rs:10:5-`、`main.rs:`、`main.rs#L10-L`、`main.rs(10,`、`"main.rs":10-`），
/// 使列表筛选和已输入的前段行号持续保持可用。
pub fn split_quick_open(query: &str) -> (&str, Option<TargetPos>) {
    let trimmed_start = query.trim_start();
    if trimmed_start.starts_with(':') {
        return ("", parse_goto_input(query.trim()));
    }

    let s = query.trim_end();
    if let Some((prefix, pos)) = try_split_quick_open(s) {
        return (prefix, pos);
    }
    (unquote_prefix(s), None)
}

fn try_split_quick_open(s: &str) -> Option<(&str, Option<TargetPos>)> {
    // 1. 圆括号 / 方括号后缀（已闭合，或正在输入数字参数时的未闭合状态）。
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some(inner_start) = s.rfind(open) {
            let prefix = unquote_prefix(&s[..inner_start]);
            if valid_file_prefix(prefix) {
                if s.ends_with(close) {
                    let inner = &s[inner_start + 1..s.len() - 1];
                    if inner.trim().is_empty() {
                        return Some((prefix, None));
                    }
                    if let Some(pos) = parse_bracket_inner_mode(inner, true) {
                        return Some((prefix, Some(pos)));
                    }
                } else if !s[inner_start + 1..].contains(close) {
                    let inner = &s[inner_start + 1..];
                    let trimmed = inner.trim_start();
                    if trimmed.is_empty() {
                        return Some((prefix, None));
                    }
                    if trimmed.as_bytes()[0].is_ascii_digit()
                        && let Some(pos) = parse_bracket_inner_mode(inner, true)
                    {
                        return Some((prefix, Some(pos)));
                    }
                }
            }
        }
    }

    // 2. 自然语言后缀（完整或正在键入 `line` / `col`）。
    let lower = s.to_ascii_lowercase();
    for marker in [":line ", ": line ", ", line ", ", lines "] {
        if let Some(idx) = lower.rfind(marker) {
            let prefix = unquote_prefix(&s[..idx]);
            if valid_file_prefix(prefix) {
                let rest = s[idx + marker.len()..].trim();
                if rest.is_empty() {
                    return Some((prefix, None));
                }
                if let Some(pos) = parse_prose_tail_mode(rest, true) {
                    return Some((prefix, Some(pos)));
                }
            }
        }
    }
    if let Some(idx) = lower.rfind(':') {
        let prefix = unquote_prefix(&s[..idx]);
        let tail = lower[idx + 1..].trim();
        if valid_file_prefix(prefix) && matches!(tail, "li" | "lin" | "line" | "lines") {
            return Some((prefix, None));
        }
    }
    if let Some(idx) = lower.rfind(", ") {
        let prefix = unquote_prefix(&s[..idx]);
        let tail = lower[idx + 2..].trim();
        if valid_file_prefix(prefix) && matches!(tail, "l" | "li" | "lin" | "line" | "lines") {
            return Some((prefix, None));
        }
    }

    // 3. `#` 片段（包括 `file#`、`file#L`、`file#L10-`、`file#L10-L`）。
    if let Some(hash) = s.rfind('#') {
        let prefix = unquote_prefix(&s[..hash]);
        let frag = s[hash + 1..].trim();
        if valid_file_prefix(prefix) {
            if frag.is_empty() || matches!(frag, "L" | "l" | "L-" | "l-") {
                return Some((prefix, None));
            }
            if frag.starts_with(['L', 'l'])
                && let Some(pos) = parse_lc_spec_mode(frag, true)
            {
                return Some((prefix, Some(pos)));
            }
            if let Some(pos) = parse_positive_range_mode(frag, false, false, true) {
                return Some((prefix, Some(pos)));
            }
        }
    }

    // 4. `::` 偏移（`file::500`、`file::-10`、`file::`、`file::-`）。
    if let Some((raw_prefix, rest)) = s.rsplit_once("::") {
        let prefix = unquote_prefix(raw_prefix);
        if valid_file_prefix(prefix) {
            let rest = rest.trim();
            if rest.is_empty() || rest == "-" {
                return Some((prefix, None));
            }
            if let Some(off) = parse_signed_isize(rest) {
                return Some((prefix, Some(TargetPos::Offset(off))));
            }
        }
    }

    // 5. `:` / `,` 结尾（包括 `main.rs:`、`main.rs:-`、`main.rs:-10`、`main.rs:10-`、`main.rs:10:5:`、`main.rs:10:5-12:`）。
    if let Some(no_colon) = s.strip_suffix(':') {
        let no_colon = no_colon.trim_end();
        // 若末尾冒号紧跟在 `-行号` 之后（如 `10:5-12:`），它是正在输入的 `结束行:结束列`，先直接解析 `s`。
        let end_line_col_pending = no_colon
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .ends_with('-');
        if end_line_col_pending && let Some(found) = try_split_colon_or_comma(s) {
            return Some(found);
        }
        if let Some(found) = try_split_colon_or_comma(no_colon) {
            return Some(found);
        }
        let prefix = unquote_prefix(no_colon);
        if valid_file_prefix(prefix) {
            return Some((prefix, None));
        }
    }
    try_split_colon_or_comma(s)
}

fn try_split_negative_line(s: &str) -> Option<(&str, Option<TargetPos>)> {
    let mut colons: Vec<usize> = s.match_indices(':').map(|(idx, _)| idx).collect();
    colons.reverse();
    let limit = colons.len().min(2);
    for &idx in colons[..limit].iter().rev() {
        let prefix = unquote_prefix(&s[..idx]);
        let tail = s[idx + 1..].trim();
        if !valid_file_prefix(prefix) || !tail.starts_with('-') {
            continue;
        }
        if tail == "-" {
            return Some((prefix, None));
        }
        if let Some((l, c)) = tail.split_once([',', ':']) {
            if let Some(line) = parse_nonzero_i64(l.trim()) {
                let c = c.trim();
                if c.is_empty() {
                    return Some((prefix, Some(TargetPos::line(line))));
                }
                if let Some(col) = parse_pos_usize(c) {
                    return Some((prefix, Some(TargetPos::line_col(line, col))));
                }
            }
        } else if let Some(line) = parse_nonzero_i64(tail) {
            return Some((prefix, Some(TargetPos::line(line))));
        }
    }
    None
}

fn try_split_colon_or_comma(s: &str) -> Option<(&str, Option<TargetPos>)> {
    if let Some(found) = try_split_negative_line(s) {
        return Some(found);
    }
    if let Some((prefix, pos)) = split_delimited_mode(s, true) {
        return Some((prefix, Some(pos)));
    }
    if let Some(idx) = s.rfind(':') {
        let prefix = unquote_prefix(&s[..idx]);
        let tail = s[idx + 1..].trim();
        if valid_file_prefix(prefix) && tail.is_empty() {
            return Some((prefix, None));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// 单行文本扫描（终端链接、F8 报错跳转、编辑器源文件链接共用）
// ---------------------------------------------------------------------------

/// 路径中可出现的无引号字符（不含空格与引号、括号等）。
fn is_path_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '~' | '+' | '@' | '\\')
}

fn looks_like_path(path: &str) -> bool {
    (path.contains('/') || path.contains('\\') || path.contains('.'))
        && path != "."
        && path != ".."
        && !path.ends_with(['/', '\\'])
        && !path.starts_with('<')
}

fn looks_like_bare_path(path: &str) -> bool {
    let trimmed = path.trim_end_matches(['/', '\\']);
    !trimmed.is_empty()
        && (path.contains('/') || path.contains('\\') || path.contains('.'))
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.starts_with('<')
}

fn looks_like_quoted_prose_path(path: &str) -> bool {
    !path.is_empty()
        && !path.trim().is_empty()
        && path != "."
        && path != ".."
        && !path.ends_with(['/', '\\'])
        && !path.starts_with('<')
        && !path.ends_with('>')
}

fn trim_trailing_dots(chars: &[char], start: usize, mut end: usize) -> usize {
    while end > start + 1 && chars[end - 1] == '.' {
        end -= 1;
    }
    end
}

/// 扫描行内所有 `协议://...` 形式的 URL 字符区间（如 `https://`、`file://`、`ssh://`、`winc://`），
/// 避免把 URL 内部当成文件路径或 `//主机/...` 网络路径识别。
fn url_spans(chars: &[char]) -> Vec<Range<usize>> {
    let is_scheme_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.');
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 < chars.len() {
        if chars[i] != ':' || chars[i + 1] != '/' || chars[i + 2] != '/' {
            i += 1;
            continue;
        }
        let mut start = i;
        while start > 0 && is_scheme_char(chars[start - 1]) {
            start -= 1;
        }
        // 协议名至少 2 个字符且以字母开头（避免误吞 Windows 盘符如 `C://a/b.rs`）。
        let valid_scheme = i - start >= 2
            && chars[start].is_ascii_alphabetic()
            && (start == 0
                || (!chars[start - 1].is_alphanumeric()
                    && !matches!(chars[start - 1], '/' | '\\' | ':')));
        if !valid_scheme {
            i += 1;
            continue;
        }
        let mut end = i + 3;
        while end < chars.len()
            && !chars[end].is_whitespace()
            && !matches!(chars[end], '"' | '\'' | '<' | '>' | '`')
        {
            end += 1;
        }
        out.push(start..end);
        i = end.max(i + 1);
    }
    out
}

/// 扫描一行字符中的文件路径与行/列位置。
///
/// `bare` 为 `true` 时同时返回不带行号的文件路径；`false` 时只返回带行/列信息的报错/链接位置。
pub fn scan_locations(chars: &[char], bare: bool) -> Vec<ScannedLocation> {
    let urls = url_spans(chars);
    let in_url = |idx: usize| urls.iter().any(|r| r.contains(&idx));

    let mut out: Vec<ScannedLocation> = Vec::new();

    // 1. 先扫描带引号的路径（可含空格），紧跟着各种行/列/自然语言后缀：
    //    `File "/usr/lib/x.py", line 42`、`"my dir/a.rs":10:5`、`"foo.ts"(3, 15)`、`"foo",339:12` 等。
    let mut i = 0;
    while i < chars.len() {
        if in_url(i) {
            i += 1;
            continue;
        }
        let quote = chars[i];
        if !matches!(quote, '"' | '\'') {
            i += 1;
            continue;
        }
        // 寻找同行配对引号（跳过转义引号）。
        let mut j = i + 1;
        let mut closed = None;
        while j < chars.len() {
            if chars[j] == '\\' && j + 1 < chars.len() && chars[j + 1] == quote {
                j += 2;
                continue;
            }
            if chars[j] == quote {
                closed = Some(j);
                break;
            }
            if matches!(chars[j], '\n' | '\r') {
                break;
            }
            j += 1;
        }
        let Some(close_idx) = closed else {
            i += 1;
            continue;
        };
        let path: String = chars[i + 1..close_idx].iter().collect();
        if let Some((pos, stop, is_prose)) = parse_suffix(chars, close_idx + 1, true)
            && (looks_like_path(&path) || (is_prose && looks_like_quoted_prose_path(&path)))
        {
            out.push(ScannedLocation {
                start: i,
                end: stop,
                path,
                pos: Some(pos),
            });
            i = stop;
            continue;
        }
        i = close_idx + 1;
    }

    // 2. 扫描无引号路径（支持 Windows 盘符 `C:\...` 与 `C:/...`）。
    let covered =
        |idx: usize, list: &[ScannedLocation]| list.iter().any(|l| (l.start..l.end).contains(&idx));
    let mut i = 0;
    while i < chars.len() {
        if in_url(i) || covered(i, &out) {
            i += 1;
            continue;
        }
        let drive = chars[i].is_ascii_alphabetic()
            && chars.get(i + 1) == Some(&':')
            && matches!(chars.get(i + 2), Some('/' | '\\'))
            && (i == 0 || !is_path_char(chars[i - 1]));

        if !drive && (!is_path_char(chars[i]) || (i > 0 && is_path_char(chars[i - 1]))) {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = if drive { i + 3 } else { i };
        while end < chars.len() && is_path_char(chars[end]) {
            end += 1;
        }
        let path_end = trim_trailing_dots(chars, start, end);
        let path: String = chars[start..path_end].iter().collect();
        if path_end == end
            && looks_like_path(&path)
            && let Some((pos, stop, _)) = parse_suffix(chars, end, false)
        {
            out.push(ScannedLocation {
                start,
                end: stop,
                path,
                pos: Some(pos),
            });
            i = stop;
            continue;
        }
        if bare && looks_like_bare_path(&path) {
            out.push(ScannedLocation {
                start,
                end: path_end,
                path,
                pos: None,
            });
        }
        i = end.max(i + 1);
    }

    out.sort_by_key(|l| (l.start, std::cmp::Reverse(l.end)));
    out
}

/// 从 `chars[at..]` 解析附在路径后的位置后缀，返回 `(TargetPos, 结束字符下标, 是否为自然语言行号后缀)`。
fn parse_suffix(chars: &[char], at: usize, after_quote: bool) -> Option<(TargetPos, usize, bool)> {
    let ch = *chars.get(at)?;
    match ch {
        ':' => {
            // `Foo.cs:line 1260` / `"foo": line 10, col 5`
            if let Some((pos, stop)) = parse_prose_after(chars, at + 1, true) {
                return Some((pos, stop, true));
            }
            // `:line[:col[-...]]` / `:line-end_line` / `:line.col`
            let (end, pos) = scan_numeric_range_suffix(chars, at + 1, true, false)?;
            Some((pos, end, false))
        }
        '#' => {
            // `#L10` / `#L10-L20` / `#L10C5` / `#10` / `#10:5`
            let end = scan_fragment_token_end(chars, at + 1);
            let s: String = chars[at + 1..end].iter().collect();
            let pos = parse_fragment_target(&s)?;
            Some((pos, end, false))
        }
        '(' | '[' => {
            let close = if ch == '(' { ')' } else { ']' };
            let rel_close = chars[at + 1..].iter().position(|&c| c == close)?;
            let close_idx = at + 1 + rel_close;
            let inner: String = chars[at + 1..close_idx].iter().collect();
            let pos = parse_bracket_inner(&inner)?;
            Some((pos, close_idx + 1, false))
        }
        ',' => {
            // `, line 42` / `, line 42, col 5` / `, lines 10-20`
            if let Some((pos, stop)) = parse_prose_after(chars, at + 1, false) {
                return Some((pos, stop, true));
            }
            // 引号后允许 `"foo",339` 或 `"foo",339:12` 或 `"foo",339.12-789`
            if after_quote {
                let (end, pos) = scan_numeric_range_suffix(chars, at + 1, true, false)?;
                return Some((pos, end, false));
            }
            None
        }
        ' ' => {
            // ` on line 42...` / ` line 42...`
            if let Some((pos, stop)) = parse_on_line(chars, at) {
                return Some((pos, stop, true));
            }
            // `foo.rs 339:12`（空格分隔要求必须带 `:列`，避免把 `see a.rs 2 times` 当作行号）
            if chars.get(at + 1).is_some_and(char::is_ascii_digit) {
                let (end, pos) = scan_numeric_range_suffix(chars, at + 1, false, false)?;
                if let TargetPos::LineCol { col: Some(_), .. } = pos {
                    return Some((pos, end, false));
                }
            }
            None
        }
        _ => None,
    }
}

/// 扫描紧接分隔符后的数字范围 token，如 `10`、`10:5`、`10:5-20`、`10:5-12:8`、`10.5`、`10-20`。
///
/// 当后段数字无效（例如 `foo.log:12:0 error` 中的 `:0` 或 `foo.log:12:10:20:30` 中的多段数字）时，
/// 回退保留最长的有效位置前缀。
fn scan_numeric_range_suffix(
    chars: &[char],
    start: usize,
    allow_dot: bool,
    allow_space_after_comma: bool,
) -> Option<(usize, TargetPos)> {
    if !chars.get(start).is_some_and(char::is_ascii_digit) {
        return None;
    }
    let mut end = start;
    let mut candidates = Vec::new();
    while end < chars.len() {
        let c = chars[end];
        if c.is_ascii_digit() {
            end += 1;
            continue;
        }
        if matches!(c, ':' | '-' | ',') || (allow_dot && c == '.') {
            // 分隔符后面紧跟数字才继续纳入（排除 `a.rs:10:` 结尾多余冒号）。
            if chars.get(end + 1).is_some_and(char::is_ascii_digit) {
                candidates.push(end);
                end += 1;
                continue;
            }
            if allow_space_after_comma
                && c == ','
                && chars.get(end + 1) == Some(&' ')
                && chars.get(end + 2).is_some_and(char::is_ascii_digit)
            {
                candidates.push(end);
                end += 2;
                continue;
            }
        }
        break;
    }
    candidates.push(end);
    for stop in candidates.into_iter().rev() {
        if stop == start {
            continue;
        }
        let token: String = chars[start..stop].iter().collect();
        if let Some(pos) = parse_positive_range(&token, allow_dot, allow_space_after_comma) {
            return Some((stop, pos));
        }
    }
    None
}

fn scan_fragment_token_end(chars: &[char], start: usize) -> usize {
    let mut end = start;
    while end < chars.len() {
        let c = chars[end];
        if c.is_ascii_alphanumeric() {
            end += 1;
            continue;
        }
        if matches!(c, '-' | ':' | ',')
            && chars
                .get(end + 1)
                .is_some_and(|n| n.is_ascii_digit() || matches!(n, 'L' | 'l'))
        {
            end += 1;
            continue;
        }
        break;
    }
    end
}

fn match_ascii_ci(chars: &[char], at: usize, word: &str) -> Option<usize> {
    let mut i = at;
    for expected in word.chars() {
        let &actual = chars.get(i)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            return None;
        }
        i += 1;
    }
    Some(i)
}

fn skip_spaces(chars: &[char], mut at: usize) -> usize {
    while chars.get(at) == Some(&' ') {
        at += 1;
    }
    at
}

/// 解析 `, line 42[, col 5]` 或 `:line 42[, col 5]`。
fn parse_prose_after(
    chars: &[char],
    at: usize,
    allow_no_space: bool,
) -> Option<(TargetPos, usize)> {
    if !allow_no_space && chars.get(at) != Some(&' ') {
        return None;
    }
    let p = skip_spaces(chars, at);
    let after_kw =
        match_ascii_ci(chars, p, "lines ").or_else(|| match_ascii_ci(chars, p, "line "))?;
    parse_prose_numbers(chars, skip_spaces(chars, after_kw))
}

/// 解析 `"foo" on line 42[, character 5]`。
fn parse_on_line(chars: &[char], at: usize) -> Option<(TargetPos, usize)> {
    let p = match_ascii_ci(chars, at, " on line ")
        .or_else(|| match_ascii_ci(chars, at, " on lines "))?;
    parse_prose_numbers(chars, skip_spaces(chars, p))
}

fn parse_prose_numbers(chars: &[char], at: usize) -> Option<(TargetPos, usize)> {
    let (end_line_tok, line_range_end) = scan_line_num_or_range(chars, at)?;
    let (line, end_line) = end_line_tok;
    // 检查是否紧跟 `, col N` / `, column N` / `, character(s) N[-M]`
    let mut stop = line_range_end;
    if chars.get(stop) == Some(&',') {
        let p = skip_spaces(chars, stop + 1);
        let col_kw = [
            "columns ",
            "column ",
            "col ",
            "characters ",
            "character ",
            "char ",
        ]
        .iter()
        .find_map(|kw| match_ascii_ci(chars, p, kw));
        if let Some(after_col_kw) = col_kw
            && let Some(((c, ec), col_stop)) =
                scan_line_num_or_range(chars, skip_spaces(chars, after_col_kw))
        {
            stop = col_stop;
            return Some((
                TargetPos::LineCol {
                    line: line as i64,
                    col: Some(c),
                    end_line: end_line.or(ec.map(|_| line)),
                    end_col: ec,
                },
                stop,
            ));
        }
    }
    Some((
        TargetPos::LineCol {
            line: line as i64,
            col: None,
            end_line,
            end_col: None,
        },
        stop,
    ))
}

fn scan_line_num_or_range(chars: &[char], at: usize) -> Option<((usize, Option<usize>), usize)> {
    let mut end = at;
    while chars.get(end).is_some_and(char::is_ascii_digit) {
        end += 1;
    }
    let first: String = chars[at..end].iter().collect();
    let n1 = parse_pos_usize(&first)?;
    if chars.get(end) == Some(&'-') && chars.get(end + 1).is_some_and(char::is_ascii_digit) {
        let mut end2 = end + 1;
        while chars.get(end2).is_some_and(char::is_ascii_digit) {
            end2 += 1;
        }
        let second: String = chars[end + 1..end2].iter().collect();
        if let Some(n2) = parse_pos_usize(&second) {
            return Some(((n1, Some(n2)), end2));
        }
    }
    Some(((n1, None), end))
}

#[cfg(test)]
mod tests;
