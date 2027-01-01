//! `Ctrl-A`、`Ctrl-X`：增减光标处或其后的数；可视模式下 `g Ctrl-A`、`g Ctrl-X` 依次增减
//! 选区中各行的一个数。
//!
//! 识别十进制（可带负号）、`0x` 开头的十六进制、`0b` 开头的二进制，以及以 `0` 开头、各位都
//! 小于 8 的八进制；结果保持原来的进制、位数与十六进制字母的大小写。

use winc_core::{Change, Lines};

use super::block;
use super::{Extent, Shared, Vim, VisualKind};
use crate::host::Host;
use crate::motion::Want;
use crate::parser::Command;
use crate::text;

/// 数的进制。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Radix {
    /// 十进制。
    Decimal,
    /// 八进制，以 `0` 开头。
    Octal,
    /// 十六进制，值为前缀中的字母。
    Hex(char),
    /// 二进制，值为前缀中的字母。
    Binary(char),
}

/// 一行中找到的数。
#[derive(Debug, Clone, Copy)]
struct Found {
    /// 起点在行内的字符偏移，含负号与前缀。
    start: usize,
    /// 终点（不含）在行内的字符偏移。
    end: usize,
    /// 进制。
    radix: Radix,
    /// 是否带负号。
    negative: bool,
    /// 绝对值；超出 64 位时取最大值。
    value: u64,
    /// 数值超出 64 位；此时不加减，直接写回最大值。
    overflow: bool,
}

/// 解析从 `first` 开始的数；`start` 是含负号（`negative` 为真时）的起点，`limit` 是范围的终点
/// （不含）。
fn parse(chars: &[char], start: usize, first: usize, negative: bool, limit: usize) -> Found {
    let get = |i: usize| (i < limit).then(|| chars.get(i)).flatten().copied();
    let digit = |i: usize, radix: u32| get(i).is_some_and(|c| c.is_digit(radix));

    // 读出前缀与各位。
    let (radix, digits) = match (get(first), get(first + 1)) {
        (Some('0'), Some(c @ ('x' | 'X'))) if digit(first + 2, 16) => (Radix::Hex(c), first + 2),
        (Some('0'), Some(c @ ('b' | 'B'))) if digit(first + 2, 2) => (Radix::Binary(c), first + 2),
        (Some('0'), Some('0'..='7')) => {
            // 之后的各位都小于 8 才是八进制。
            let mut at = first + 1;
            while digit(at, 8) {
                at += 1;
            }
            if digit(at, 10) {
                (Radix::Decimal, first)
            } else {
                (Radix::Octal, first)
            }
        }
        _ => (Radix::Decimal, first),
    };
    let base = match radix {
        Radix::Decimal => 10,
        Radix::Octal => 8,
        Radix::Hex(_) => 16,
        Radix::Binary(_) => 2,
    };
    let mut end = digits;
    let mut value = 0u64;
    let mut overflow = false;
    while let Some(digit) = get(end).and_then(|c| c.to_digit(base)) {
        match value
            .checked_mul(u64::from(base))
            .and_then(|value| value.checked_add(u64::from(digit)))
        {
            Some(next) => value = next,
            None => {
                // 继续读出终点，输出时取最大值且不加减。
                overflow = true;
                value = u64::MAX;
            }
        }
        end += 1;
    }
    // 负号只对十进制数有意义。
    let mut start = start;
    let mut negative = negative;
    if radix != Radix::Decimal && negative {
        start += 1;
        negative = false;
    }
    Found {
        start,
        end,
        radix,
        negative,
        value,
        overflow,
    }
}

/// 在 `chars`（一行的全部字符）中找到下标 `col` 处或其后的数。
fn find(chars: &[char], col: usize) -> Option<Found> {
    let get = |i: usize| chars.get(i).copied();
    let digit = |i: usize, radix: u32| get(i).is_some_and(|c| c.is_digit(radix));
    let prefixed = |i: usize, letters: [char; 2], radix: u32| {
        i > 0
            && get(i).is_some_and(|c| letters.contains(&c))
            && get(i - 1) == Some('0')
            && digit(i + 1, radix)
    };

    // 先判断光标是否在十六进制或二进制数的各位上。
    let mut at = col;
    while at > 0 && digit(at, 2) {
        at -= 1;
    }
    while at > 0 && digit(at, 16) {
        at -= 1;
    }
    if !prefixed(at, ['x', 'X'], 16) {
        at = col;
        while at > 0 && digit(at, 10) {
            at -= 1;
        }
    }
    let mut start = if prefixed(at, ['x', 'X'], 16) || prefixed(at, ['b', 'B'], 2) {
        at - 1
    } else {
        // 向后找到第一个数字，再退到这串数字的开头。
        let mut at = col;
        while get(at).is_some() && !digit(at, 10) {
            at += 1;
        }
        while at > 0 && digit(at - 1, 10) {
            at -= 1;
        }
        at
    };
    if !digit(start, 10) {
        return None;
    }
    let negative = start > 0 && get(start - 1) == Some('-');
    if negative {
        start -= 1;
    }

    let first = start + usize::from(negative);
    Some(parse(chars, start, first, negative, chars.len()))
}

/// 返回把 `found` 加上（`subtract` 为假）或减去 `by` 之后的写法；`old` 是原来的写法。
fn changed(found: Found, old: &[char], by: u64, subtract: bool) -> String {
    let mut negative = found.negative;
    let subtract = subtract != negative;
    let mut value = found.value;
    if !found.overflow {
        value = if subtract {
            found.value.wrapping_sub(by)
        } else {
            found.value.wrapping_add(by)
        };
        if found.radix == Radix::Decimal {
            // 越过零时变号。
            if subtract {
                if value > found.value {
                    value = (!value).wrapping_add(1);
                    negative = !negative;
                }
            } else if value < found.value {
                value = !value;
                negative = !negative;
            }
            if value == 0 {
                negative = false;
            }
        }
    }

    // 十六进制字母的大小写取原来最后一个字母的大小写。
    let upper = old
        .iter()
        .rev()
        .find(|c| c.is_ascii_alphabetic())
        .is_some_and(char::is_ascii_uppercase);
    let digits = match found.radix {
        Radix::Decimal => value.to_string(),
        Radix::Octal => format!("{value:o}"),
        Radix::Hex(_) if upper => format!("{value:X}"),
        Radix::Hex(_) => format!("{value:x}"),
        Radix::Binary(_) => format!("{value:b}"),
    };
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    // 原来的位数（不含负号与前缀）；以 0 开头的数保持位数不变。
    let mut width = old.len() - usize::from(found.negative);
    match found.radix {
        Radix::Hex(letter) | Radix::Binary(letter) => {
            out.push('0');
            out.push(letter);
            width -= 2;
        }
        Radix::Octal => {
            out.push('0');
            width -= 1;
        }
        Radix::Decimal => {}
    }
    let first = old.get(usize::from(found.negative)).copied();
    if first == Some('0') && found.radix != Radix::Decimal {
        for _ in digits.len()..width {
            out.push('0');
        }
    }
    out.push_str(&digits);
    out
}

/// 返回把位置 `pos` 处或同一行上其后的数加上（`subtract` 为假）或减去 `by` 的修改。没有数时
/// 返回 `None`。
pub(super) fn added(text: &impl Lines, pos: usize, by: u64, subtract: bool) -> Option<Change> {
    let line = text::line_of(text, pos);
    let start = text.line_start(line);
    let chars: Vec<char> = text.line_content(line).slice().chars().collect();
    let found = find(&chars, pos - start)?;
    let old = &chars[found.start..found.end];
    Some(Change {
        start: start + found.start,
        removed: old.iter().collect(),
        inserted: changed(found, old, by, subtract),
    })
}

/// 返回在 `line` 行从字符列 `from` 起、长度为 `len` 的选中范围内找到的第一个数加上（`subtract`
/// 为假）或减去 `by` 的修改。没有数时返回 `None`。
///
/// 范围之外的数字不属于选中的数：范围从数字中间开始时只解析其中的一部分，负号在范围内时才计入。
pub(super) fn added_in(
    text: &impl Lines,
    line: usize,
    from: usize,
    len: usize,
    by: u64,
    subtract: bool,
) -> Option<Change> {
    let start = text.line_start(line);
    let chars: Vec<char> = text.line_content(line).slice().chars().collect();
    let limit = from.saturating_add(len).min(chars.len());
    // 可视模式下从范围起点向后找到第一个数字，不回退到范围之前。
    let mut at = from.min(limit);
    while at < limit && !chars[at].is_ascii_digit() {
        at += 1;
    }
    if at >= limit {
        return None;
    }
    let negative = at > from && chars.get(at - 1) == Some(&'-');
    let number = if negative { at - 1 } else { at };
    let found = parse(&chars, number, at, negative, limit);
    let old = &chars[found.start..found.end];
    Some(Change {
        start: start + found.start,
        removed: old.iter().collect(),
        inserted: changed(found, old, by, subtract),
    })
}

impl Vim {
    /// `Ctrl-A`、`Ctrl-X`：把光标处或其后的数加上或减去次数，光标移到结果的最后一位。
    pub(super) fn add(
        &mut self,
        shared: &mut Shared,
        host: &mut impl Host,
        command: Command,
        subtract: bool,
    ) {
        if self.blocked(host) {
            return;
        }
        let text = host.text();
        let cursor = self.caret(host);
        let line = text::line_of(text, cursor);
        let by = command.count.map_or(1, u64::from);
        let Some(change) = added(text, cursor, by, subtract) else {
            // 空行上没有数不算失败，回放中的宏继续执行。
            self.failed |= text.line_len(line) > 0;
            return;
        };
        let last = change.start + change.inserted.chars().count().saturating_sub(1);
        if self.edit(host, vec![change], cursor, line) {
            self.remember(shared, command, None);
        }
        self.settle(host, last);
    }

    /// 可视模式的 `g Ctrl-A`、`g Ctrl-X`：依次增减选区内各行的一个数，只有确实修改的行才把下次
    /// 的增减量继续增加次数。操作之后离开可视模式，光标在选区的起点。
    pub(super) fn add_visual(
        &mut self,
        shared: &mut Shared,
        host: &mut impl Host,
        command: Command,
        subtract: bool,
    ) {
        if self.blocked(host) {
            return;
        }
        let Some(visual) = self.visual else {
            return;
        };
        let by = command.count.map_or(1, u64::from);
        let text = host.text();
        let to_end = self.want == Want::End;
        let mut segments: Vec<(usize, usize, usize)> = Vec::new();
        let start_pos;
        let extent;
        match visual.kind {
            VisualKind::Block => {
                let columns = self.columns.take();
                // 重复按块的修改时，列数为 `None` 才表示选区延伸到各行的行尾。
                let to_end = columns.is_none() && to_end;
                let block = block::block_of(host, visual, to_end, columns);
                let rows = block::rows_of(host, block);
                start_pos = rows.first().map_or(visual.cursor, |row| row.from);
                extent = Extent {
                    kind: VisualKind::Block,
                    lines: block.last - block.first + 1,
                    cells: if to_end {
                        usize::MAX
                    } else {
                        block.right - block.left + 1
                    },
                };
                for row in rows {
                    let line_start = text.line_start(row.line);
                    let from = row.from.saturating_sub(line_start);
                    let len = row.to.saturating_sub(row.from);
                    if len > 0 {
                        segments.push((row.line, from, len));
                    }
                }
            }
            VisualKind::Line => {
                let low = visual.anchor.min(visual.cursor);
                let high = visual.anchor.max(visual.cursor);
                let first = text::line_of(text, low);
                let last = text::line_of(text, high);
                let (first, last) = crate::operator::with_folds(host, first, last);
                start_pos = text.line_start(first);
                extent = super::operate::extent_of(host, visual, true, to_end);
                for line in first..=last {
                    let len = text.line_len(line);
                    if len > 0 {
                        segments.push((line, 0, len));
                    }
                }
            }
            VisualKind::Char => {
                let low = visual.anchor.min(visual.cursor);
                let high = visual.anchor.max(visual.cursor);
                let first = text::line_of(text, low);
                let last = text::line_of(text, high);
                start_pos = low;
                extent = super::operate::extent_of(host, visual, false, to_end);
                for line in first..=last {
                    let line_start = text.line_start(line);
                    let line_end = text.line_end(line);
                    let seg_from = if line == first { low } else { line_start };
                    // 终点是选中的字符；光标在行尾时选到行尾字符为止。
                    let seg_to = if line == last {
                        high.saturating_add(1).min(line_end)
                    } else {
                        line_end
                    };
                    let seg_to = seg_to.max(seg_from);
                    let from = seg_from.saturating_sub(line_start);
                    let len = seg_to.saturating_sub(seg_from);
                    if len > 0 {
                        segments.push((line, from, len));
                    }
                }
            }
        }

        let mut amount = by;
        let mut changes = Vec::new();
        for (line, from, len) in &segments {
            if let Some(change) = added_in(text, *line, *from, *len, amount, subtract) {
                changes.push(change);
                amount = amount.saturating_add(by);
            }
        }
        let changed = !changes.is_empty();
        let any = !segments.is_empty();
        let first_line = text::line_of(text, start_pos);
        self.end_visual(host);
        if changed {
            changes.reverse();
            if self.edit(host, changes, start_pos, first_line) {
                self.remember(shared, command, Some(extent));
            }
        } else {
            self.failed |= any;
        }
        self.settle(host, start_pos);
    }
}
