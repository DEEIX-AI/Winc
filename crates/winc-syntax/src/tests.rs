//! 文档高亮的失效、回看范围与嵌入区域。

use ropey::Rope;
use winc_core::text::MAX_LINE_BYTES;

use super::*;

mod repairs;
pub(crate) mod snapshots;

#[test]
fn capitalized_plain_identifiers_keep_their_type_color() {
    for (path, source, expected) in [
        (
            "a.rs",
            "let value: HashMap<Shape> = Build();",
            &[
                ("HashMap", Some(TokenKind::Type)),
                ("Shape", Some(TokenKind::Type)),
                ("Build", Some(TokenKind::Function)),
            ][..],
        ),
        (
            "a.html",
            "<script>const x = /Error/; const result = Promise;</script>",
            &[
                ("Error", Some(TokenKind::String)),
                ("Promise", Some(TokenKind::Type)),
            ][..],
        ),
        ("a.go", "var x Shape", &[("Shape", None)][..]),
    ] {
        let row = &highlight_block(detect(path), source)[0];
        for (name, kind) in expected {
            let start = source.find(name).expect("词存在");
            let token = row
                .iter()
                .find(|token| (token.start..token.end).contains(&start));
            assert_eq!(token.map(|token| token.kind), *kind, "{path}: {name}");
        }
    }
}

#[test]
fn limn_cache_matches_fresh_scan_after_edits() {
    let language = detect("a.rs");
    let mut source = Rope::from_str("fn main() {\r\n\tlet 名字 = 1;\r\n\tlet y = 2;\r\n}\r\n");
    let mut highlighter = Highlighter::new(language);
    let check = |source: &Rope, highlighter: &mut Highlighter| {
        let fresh = highlight_block(highlighter.language(), &source.to_string());
        highlighter.prepare(source, source.len_lines() - 1, 0);
        let mut tokens = Vec::new();
        for (line, expected) in fresh.iter().enumerate() {
            assert!(highlighter.known_tokens(source, line, &mut tokens));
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
        highlighter.tokens(&source, 0, 0, &mut before);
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
    highlighter.prepare(&source, 700, 0);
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
        highlighter.prepare(&source, new, 0);
        let Some(cache) = &highlighter.cache else {
            unreachable!();
        };
        let repaired = cache.repaired_range().unwrap();
        assert_eq!(repaired.end, new);
        let expected = highlight_block(language, &source.to_string());
        let mut tokens = Vec::new();
        for (line, row) in expected.iter().enumerate() {
            assert!(highlighter.known_tokens(&source, line, &mut tokens));
            assert_eq!(&tokens, row, "第 {line} 行");
        }
    }
}

#[test]
fn first_block_literal_payload_starts_quoted() {
    for (path, source, payload, next) in [
        (
            "a.rb",
            "sql = <<~SQL.strip\n    SELECT 1\n  SQL\nx = 1\n",
            1,
            3,
        ),
        ("a.rb", "text = <<EOF\n#{value}\nEOF\nx = 1\n", 1, 3),
        ("a.yaml", "run: |  # 脚本\n\n  echo one\nnext: 1\n", 2, 3),
        ("a.yaml", "- >-\n  command\n- 1\n", 1, 2),
        ("a.yaml", "- |2\n    command\n- 1\n", 1, 2),
    ] {
        let text = Rope::from_str(source);
        let mut highlighter = Highlighter::new(detect(path));
        assert!(highlighter.prepare(&text, next, 0));
        assert_eq!(highlighter.known_quoted(0), Some(false), "{source}");
        assert_eq!(highlighter.known_quoted(payload), Some(true), "{source}");
        assert_eq!(highlighter.known_quoted(next), Some(false), "{source}");
    }
}

#[test]
fn limn_large_window_reuses_nearby_lines() {
    let mut input = "let value = 123;\n".repeat(40_000);
    input.push_str("/* 注释\r\n\t第二行\r\n*/\nlet number = 4;\n");
    let source = Rope::from_str(&input);
    let mut highlighter = Highlighter::new(detect("a.rs"));
    highlighter.prepare(&source, 40_001, 0);
    assert_eq!(highlighter.known_quoted(40_001), Some(true));
    assert_eq!(highlighter.known_quoted(40_003), Some(false));
    assert_eq!(highlighter.known_quoted(0), None);
    let mut tokens = Vec::new();
    assert!(highlighter.known_tokens(&source, 40_003, &mut tokens));
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Number));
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
        highlighter.tokens(&source, 2, 0, &mut tokens);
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
    assert!(highlighter.prepare(&text, 1, 10));
    let mut tokens = Vec::new();
    assert!(highlighter.known_tokens(&text, 1, &mut tokens));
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

/// 注释操作保留文件首行分隔符，并在模板中使用标记语言的注释。
#[test]
fn astro_frontmatter_comment_scope() {
    let text = Rope::from_str("---\nconst a = 1;\n---\n<p>{a}</p>\n");
    let highlighter = Highlighter::new(detect("a.astro"));
    let whole = Selection::new(0, text.len_chars());
    let (target, language) = highlighter.comment_scope(&text, whole, 10);
    assert_eq!(language.id, "typescript");
    assert_eq!(
        target,
        Some(Selection::new(text.line_start(1), text.line_end(1)))
    );
    let sel = Selection::point(text.line_start(3));
    let (target, language) = highlighter.comment_scope(&text, sel, 10);
    assert_eq!(target, Some(sel));
    assert_eq!(language.id, "astro");
}

#[test]
fn scan_sees_only_line_prefix() {
    // 文档字符串开头恰好落在分析范围之内与之外。
    let inside = format!("{}\"\"\"", "a".repeat(MAX_LINE_CHARS - 3));
    let outside = format!("{}\"\"\"", "a".repeat(MAX_LINE_CHARS));
    let cut = format!("\"\"\"{}\"\"\"", "a".repeat(MAX_LINE_CHARS));
    for (line, quoted) in [(inside, true), (outside, false), (cut, false)] {
        let text = Rope::from_str(&format!("{line}\nx\n"));
        let mut highlighter = Highlighter::new(detect("a.py"));
        assert!(highlighter.prepare(&text, 1, 10));
        assert_eq!(highlighter.known_quoted(1), Some(quoted));
    }
}

#[test]
fn unterminated_structures_carry_to_the_next_line() {
    let rust = crate::lang::by_id("rust").unwrap();
    let text = ropey::Rope::from_str("let s = r##\"a\nb\"# still\"## + 1\nx");
    let mut highlighter = crate::Highlighter::new(rust);
    let mut tokens = Vec::new();
    highlighter.tokens(&text, 1, usize::MAX, &mut tokens);
    assert_eq!(highlighter.known_quoted(1), Some(true));
    assert_eq!(tokens[0].end, 12, "{tokens:?}");
    highlighter.tokens(&text, 2, usize::MAX, &mut tokens);
    assert_eq!(highlighter.known_quoted(2), Some(false));
}

mod measure {
    use ropey::Rope;

    use super::*;

    /// 测量依次读取 5 万行文件的高亮所需的时间。
    ///
    /// 运行方式为 `cargo test --release -p winc-syntax measure_cold_scan -- --ignored`。
    #[test]
    #[ignore]
    fn measure_cold_scan() {
        let text: String = (0..50_000)
            .map(|i| format!("    let value_{i} = compute(value_{i}, \"text {i}\"); // note {i}\n"))
            .collect();
        let rope = Rope::from_str(&text);
        let language = detect("a.rs");

        for _ in 0..5 {
            let mut highlighter = Highlighter::new(language);
            let start = std::time::Instant::now();
            let mut tokens = Vec::new();
            for line in 0..50_000 {
                highlighter.tokens(&rope, line, usize::MAX, &mut tokens);
                std::hint::black_box(&tokens);
            }
            eprintln!("5 万行：{:?}", start.elapsed());
        }
    }
}
