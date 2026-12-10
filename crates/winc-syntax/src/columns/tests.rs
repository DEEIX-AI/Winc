//! 表格着色的测试。

use super::*;

fn kinds(line: &str, separator: char) -> Vec<(usize, usize, TokenKind)> {
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    column_tokens(&chars, separator, &mut tokens);
    tokens.iter().map(|t| (t.start, t.end, t.kind)).collect()
}

/// 引号内的分隔符不分列。
#[test]
fn separators_inside_quotes_stay_in_the_field() {
    assert_eq!(
        kinds("\"a, b\",c", ','),
        [
            (0, 6, COLUMN_KINDS[0]),
            (6, 7, TokenKind::Separator),
            (7, 8, COLUMN_KINDS[1]),
        ]
    );
}
