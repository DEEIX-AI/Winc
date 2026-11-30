//! [`classes`] 与 [`advance`] 的测试：层级、配对、字符串与注释中的括号。

use super::*;
use crate::{LineState, detect, highlight_text};

/// 返回一行的字符、词法结果、每个括号的颜色层级和行末深度。
fn analyze(line: &str, depth: u16) -> (Vec<char>, Vec<u8>, u16) {
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    highlight_text(detect("a.rs"), line, LineState::Normal, &mut tokens);
    let mut classes = Vec::new();
    let end = super::classes(&chars, &tokens, depth, &mut classes);
    (chars, classes, end)
}

/// 收集 `(括号, 层级)`，按出现顺序。
fn colored(chars: &[char], classes: &[u8]) -> Vec<(char, u8)> {
    (chars.iter().zip(classes))
        .filter(|&(_, &level)| level != NONE)
        .map(|(&c, &level)| (c, level))
        .collect()
}

#[test]
fn nesting_levels_and_matching_pairs() {
    let (chars, classes, end) = analyze("fn f() { let x = (a[b]); }", 0);

    assert_eq!(
        colored(&chars, &classes),
        [
            ('(', 0),
            (')', 0),
            ('{', 0),
            ('(', 1),
            ('[', 2),
            (']', 2),
            (')', 1),
            ('}', 0),
        ]
    );
    assert_eq!(end, 0);
}

#[test]
fn strings_and_comments_are_skipped() {
    let (chars, classes, end) = analyze("let s = \"({[\"; // } ] )", 3);

    assert!(colored(&chars, &classes).is_empty());
    assert_eq!(end, 3);
}

#[test]
fn unmatched_closing_brackets_stay_at_zero() {
    let (chars, classes, end) = analyze(") } {", 0);

    assert_eq!(colored(&chars, &classes), [(')', 0), ('}', 0), ('{', 0)]);
    assert_eq!(end, 1);
}

#[test]
fn depth_continues_from_the_previous_line() {
    let (chars, classes, end) = analyze("    x);", 2);

    assert_eq!(colored(&chars, &classes), [(')', 1)]);
    assert_eq!(end, 1);
}

#[test]
fn advance_matches_the_last_class() {
    let line = "{ a } (b)";
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    highlight_text(detect("a.rs"), line, LineState::Normal, &mut tokens);
    let mut classes = Vec::new();
    let end = super::classes(&chars, &tokens, 5, &mut classes);

    assert_eq!(advance(line, &tokens, 5), end);
    assert_eq!(end, 5);
}

#[test]
fn colors_cycle_every_six_levels() {
    let (chars, classes, end) = analyze("(((((((", 0);

    assert_eq!(
        colored(&chars, &classes),
        [
            ('(', 0),
            ('(', 1),
            ('(', 2),
            ('(', 3),
            ('(', 4),
            ('(', 5),
            ('(', 0)
        ]
    );
    assert_eq!(end, 7);
}
