//! 括号配对着色：按嵌套层级给 `(` `)`、`[` `]`、`{` `}` 上色。
//!
//! 深度以每行行首为准：一行结束时把净变化传给下一行，深度不会小于 0。字符串、注释和其中的转义
//! 序列里的括号不参与配对，判断依赖逐行的词法结果（[`Token`]），与语法高亮使用同一份分析。

use crate::{Token, TokenKind};

/// 括号配色循环使用的颜色数：第 `深度 % COLORS` 种颜色。
pub const COLORS: usize = 6;

/// [`classes`] 中不是参与配对的括号的字符。
pub const NONE: u8 = u8::MAX;

/// 返回字符 `c` 对应的括号是否为开括号；不是括号时返回 `None`。
fn bracket(c: char) -> Option<bool> {
    match c {
        '(' | '[' | '{' => Some(true),
        ')' | ']' | '}' => Some(false),
        _ => None,
    }
}

/// 判断一段文字中是否可能有参与配对的括号；没有时跳过括号分析。
pub(crate) fn has_bracket(line: &str) -> bool {
    let bytes = line.as_bytes();
    memchr::memchr3(b'(', b')', b'[', bytes).is_some()
        || memchr::memchr3(b']', b'{', b'}', bytes).is_some()
}

/// 类别为字符串、注释或转义序列的记号中的括号不参与配对。
fn ignored(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::String | TokenKind::Comment | TokenKind::Escape
    )
}

/// 依次处理 `chars` 中参与配对的括号，`f` 收到字符下标和它的颜色层级，返回行末深度。
///
/// `tokens` 是这一行的词法结果，用来跳过字符串与注释。按位置递增使用，只检查遇到的括号。
fn walk(
    chars: impl Iterator<Item = (usize, char)>,
    tokens: &[Token],
    mut depth: u16,
    mut f: impl FnMut(usize, u8),
) -> u16 {
    let mut token = 0;
    for (col, c) in chars {
        let Some(open) = bracket(c) else {
            continue;
        };
        while tokens.get(token).is_some_and(|t| t.end <= col) {
            token += 1;
        }
        if tokens
            .get(token)
            .is_some_and(|t| t.start <= col && ignored(t.kind))
        {
            continue;
        }
        if open {
            f(col, (depth % COLORS as u16) as u8);
            depth = depth.saturating_add(1);
        } else {
            // 多出来的右括号不把深度减到 0 以下，后面的层级因此不会被带偏。
            depth = depth.saturating_sub(1);
            f(col, (depth % COLORS as u16) as u8);
        }
    }
    depth
}

/// 返回行末的括号深度。
///
/// 输入是这一行的文字和词法结果；只关心深度时使用，不生成每个括号的层级。
pub(crate) fn advance(line: &str, tokens: &[Token], depth: u16) -> u16 {
    // ASCII 行的字符下标就是字节下标，省去 UTF-8 解码。
    if line.is_ascii() {
        let chars = line.bytes().enumerate().map(|(col, b)| (col, b as char));
        walk(chars, tokens, depth, |_, _| {})
    } else {
        walk(line.chars().enumerate(), tokens, depth, |_, _| {})
    }
}

/// 计算行内每个括号的颜色层级，写入 `classes`（长度与 `chars` 相同，非括号为 [`NONE`]），
/// 返回行末的括号深度。
///
/// 开括号使用进入前的层级，配对的右括号使用同一层级；多出来的右括号使用第 0 层。
pub fn classes(chars: &[char], tokens: &[Token], depth: u16, classes: &mut Vec<u8>) -> u16 {
    classes.clear();
    classes.resize(chars.len(), NONE);
    walk(
        chars.iter().copied().enumerate(),
        tokens,
        depth,
        |col, level| {
            classes[col] = level;
        },
    )
}

#[cfg(test)]
mod tests;
