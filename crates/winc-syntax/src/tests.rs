//! 文档高亮的失效、回看范围与嵌入区域。

use ropey::Rope;
use winc_core::text::MAX_LINE_BYTES;

use super::*;

mod repairs;
pub(crate) mod snapshots;

#[test]
fn limn_cache_matches_fresh_scan_after_edits() {
    let language = detect("a.rs");
    let mut source = Rope::from_str("fn main() {\r\n\tlet 名字 = 1;\r\n\tlet y = 2;\r\n}\r\n");
    let mut highlighter = Highlighter::new(language);
    let check = |source: &Rope, highlighter: &mut Highlighter| {
        let fresh = highlight_block(highlighter.language(), &source.to_string());
        highlighter.prepare(source, source.len_lines() - 1);
        let mut tokens = Vec::new();
        for (line, expected) in fresh.iter().enumerate() {
            assert!(highlighter.known_tokens(line, &mut tokens));
            assert_eq!(&tokens, expected, "第 {line} 行");
        }
    };
    check(&source, &mut highlighter);
    let open = source.line_to_char(1) + 1;
    source.insert(open, "/* ");
    highlighter.invalidate_from(1);
    check(&source, &mut highlighter);
    assert_eq!(highlighter.known_quoted(2), Some(true));
    let close = source.line_to_char(2) + 1;
    source.insert(close, "*/ ");
    highlighter.invalidate_from(2);
    check(&source, &mut highlighter);
    assert_eq!(highlighter.known_quoted(2), Some(true));
    assert_eq!(highlighter.known_quoted(3), Some(false));
    assert!(
        highlight_block(language, &source.to_string())[2].contains(&Token {
            start: 4,
            end: 7,
            kind: TokenKind::Keyword,
        })
    );

    for (path, prefix, closing) in [
        ("a.rb", "%w#first\nsecond\nthird\n", "#\n"),
        ("a.ex", "~s|first\\\nsecond\\\nthird\\\n", "|\nvalue = 1\n"),
        (
            "a.rs",
            "let value = build::</*\nfirst\nsecond\n",
            "*/Type>();\n",
        ),
        (
            "a.js",
            "const func = (\n  first,\n  second\n",
            ") => first;\n",
        ),
    ] {
        let language = detect(path);
        let prefix = match path {
            "a.rb" => format!("{prefix}{}", "more\n".repeat(300)),
            "a.ex" => format!("{prefix}{}", "more\\\n".repeat(300)),
            _ => prefix.to_owned(),
        };
        let mut source = Rope::from_str(&prefix);
        let mut highlighter = Highlighter::new(language);
        let mut before = Vec::new();
        highlighter.tokens(&source, 0, &mut before);
        let line = source.len_lines() - 1;
        source.insert(source.len_chars(), closing);
        highlighter.invalidate_from(line);
        let expected = highlight_block(language, &source.to_string());
        if path == "a.ex" {
            assert_eq!(before, expected[0]);
            assert!(
                expected[line + 1]
                    .iter()
                    .any(|token| token.kind == TokenKind::Number)
            );
        } else {
            assert_ne!(before, expected[0], "{path}");
        }
        check(&source, &mut highlighter);
    }
}

#[test]
fn resumed_scan_reuses_shifted_rows_after_a_multiline_edit() {
    let language = detect("a.rs");
    let mut source = Rope::from_str(&"let value = compute(1);\n".repeat(700));
    let mut highlighter = Highlighter::new(language);
    highlighter.prepare(&source, 700);
    let first = 350;
    let start = source.line_to_char(first);
    let original = source
        .slice(start..source.line_to_char(first + 2))
        .to_string();
    for (old, new, replacement) in [
        (
            first + 2,
            first + 3,
            "/* 注释\nlet hidden = 2;\n*/ let visible = 3;\n",
        ),
        (first + 3, first + 2, original.as_str()),
    ] {
        source.remove(start..source.line_to_char(old));
        source.insert(start, replacement);
        highlighter.invalidate_edit(&source, first, old, new);
        highlighter.prepare(&source, new);
        let Some(cache) = &highlighter.cache else {
            unreachable!();
        };
        let repaired = cache.repaired_range().unwrap();
        assert_eq!(repaired.end, new);
        let expected = highlight_block(language, &source.to_string());
        let mut tokens = Vec::new();
        for (line, row) in expected.iter().enumerate() {
            assert!(highlighter.known_tokens(line, &mut tokens));
            assert_eq!(&tokens, row, "第 {line} 行");
        }
    }
}

#[test]
fn a_long_comment_line_does_not_color_following_code() {
    for size in [
        MAX_LINE_CHARS + 1,
        MAX_LINE_BYTES + 1,
        limn_cache::EXACT_LIMIT + 1,
    ] {
        let input = format!("/* comment\n{}*/\nconst x = 1;\n", "x".repeat(size));
        let source = Rope::from_str(&input);
        let mut highlighter = Highlighter::new(detect("a.js"));
        let mut tokens = Vec::new();
        highlighter.tokens(&source, 2, &mut tokens);
        assert_eq!(highlighter.known_quoted(2), Some(false), "{size}");
        assert!(
            tokens.iter().any(|t| t.kind == TokenKind::Keyword),
            "{size}"
        );
    }
}

#[test]
fn embedded_limn_region_carries_comments_across_lines() {
    let text = Rope::from_str("<style>.a { /* 注\r\n\t释 */ color: red; }</style><p>\n");
    let mut highlighter = Highlighter::new(detect("a.html"));
    assert!(highlighter.prepare(&text, 1));
    let mut tokens = Vec::new();
    assert!(highlighter.known_tokens(1, &mut tokens));
    assert!(
        tokens.contains(&Token {
            start: 0,
            end: 5,
            kind: TokenKind::Comment,
        }),
        "{tokens:?}"
    );
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Property));
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Tag));
    assert_eq!(highlighter.known_quoted(1), Some(true));
}

#[test]
fn unterminated_structures_carry_to_the_next_line() {
    let rust = crate::lang::by_id("rust").unwrap();
    let text = ropey::Rope::from_str("let s = r##\"a\nb\"# still\"## + 1\nx");
    let mut highlighter = crate::Highlighter::new(rust);
    let mut tokens = Vec::new();
    highlighter.tokens(&text, 1, &mut tokens);
    assert_eq!(highlighter.known_quoted(1), Some(true));
    assert_eq!(tokens[0].end, 12, "{tokens:?}");
    highlighter.tokens(&text, 2, &mut tokens);
    assert_eq!(highlighter.known_quoted(2), Some(false));
}
