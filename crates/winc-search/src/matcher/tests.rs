//! 匹配器的测试：哪些正则跨行查找、放宽后的正则、整块查找候选位置。

use super::*;

#[test]
fn replacement_expands_backslash_and_dollar_groups() {
    for pattern in [r"(?<word>Test)\s(\d)", r"(?=Test)(?<word>Test)\s(\d)"] {
        let regex = Pattern::new(pattern, false, false).unwrap();
        for (template, expected) in [
            (r"\1 5", "Test 5"),
            (r"\2 \1", "2 Test"),
            (r"\0 \10 \1x", "Test 2 Test0 Testx"),
            (r"\\1 \\\1 \9 \90", r"\1 \Test \9 \90"),
            (r"$2 ${word} <$9> $$\1 $\1", "2 Test <> $Test $Test"),
            (r"甲\n\1\t\q\", "甲\r\nTest\t\\q\\"),
        ] {
            let template = Replacement::new(template, "\r\n");
            assert_eq!(
                regex.expand_first("Test 2", &template).as_deref(),
                Some(expected)
            );
        }
    }

    let regex = Pattern::new("(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", false, false).unwrap();
    let template = Replacement::new(r"\10 \9 $10", "\n");
    assert_eq!(
        regex.expand_first("abcdefghij", &template).as_deref(),
        Some("a0 i j")
    );
}

#[test]
fn replacement_distinguishes_missing_and_unmatched_groups() {
    for pattern in [r"(a)?b", r"(?=b)(a)?b"] {
        let regex = Pattern::new(pattern, false, false).unwrap();
        let template = Replacement::new(r"<\1><\2><$2>", "\n");
        assert_eq!(
            regex.expand_first("b", &template).as_deref(),
            Some(r"<><\2><>")
        );
    }
}

/// 给出必含的文字时，整块查找只找这段文字，不运行查询本身的正则；不区分大小写时同样如此。
#[test]
fn block_search_looks_for_the_required_text() {
    let options = Options {
        case_sensitive: true,
        whole_word: false,
        regex: true,
    };
    let text = "fn other\nlet name\nfn name\n";
    let query = r"fn\s+name\b";

    let full = Matcher::new(query, options).unwrap();
    assert_eq!(full.block_find(text, 0), text.find("fn name"));

    let literal = Matcher::requiring(query, options, "name").unwrap();
    assert_eq!(literal.block_find(text, 0), text.find("name"));
    assert_eq!(literal.block_find("fn other\n", 0), None);

    let options = Options {
        case_sensitive: false,
        ..options
    };
    let literal = Matcher::requiring(query, options, "name").unwrap();
    assert_eq!(literal.block_find("let NAME\n", 0), Some(4));
}

#[test]
fn empty_matches_follow_regex_iteration() {
    let options = Options {
        case_sensitive: true,
        whole_word: false,
        regex: true,
    };
    let find = |pattern, text| {
        let matcher = Matcher::new(pattern, options).unwrap().with_empty_matches();
        let mut actual = Vec::new();
        let _ = matcher.find_all(text, |start, end| {
            actual.push((start, end));
            ControlFlow::Continue(())
        });
        actual
    };
    for (pattern, text) in [
        ("a*", "aa中a🙂b"),
        ("a*?", "🙂aa中"),
        (r"\b", "éx 中"),
        ("^$", ""),
    ] {
        let regex = Regex::new(pattern).unwrap();
        let expected: Vec<_> = regex
            .find_iter(text)
            .map(|m| (m.start(), m.end()))
            .collect();
        assert_eq!(find(pattern, text), expected, "{pattern}");
    }
    assert_eq!(find("a|(?=x)", "ax中x"), [(0, 1), (5, 5)]);
}

#[test]
fn joined_empty_matches_use_document_offsets_without_duplicates() {
    let options = Options {
        case_sensitive: true,
        whole_word: false,
        regex: true,
    };
    let (text, starts) = crate::lines::joined_text("中a\r\n\r\nx\n");
    let matcher = Matcher::new(r"a\n|^|$", options)
        .unwrap()
        .with_empty_matches();
    let mut actual = Vec::new();
    matcher.scan_joined(&text, &starts, |m| {
        actual.push((m.line, m.last, m.range));
        ControlFlow::Continue(())
    });
    assert_eq!(
        actual,
        [
            (0, 0, (0, 0)),
            (0, 0, (1, 4)),
            (2, 2, (6, 6)),
            (2, 2, (7, 7)),
            (3, 3, (8, 8))
        ]
    );
}

/// 含换行符的纯文本查询按行拆成几段：首段延伸到行尾，中间各段与整行相同，末段从行首开始；
/// 查询中的 `\r\n` 与 `\n` 一样，不区分大小写时逐段折叠，全字匹配只看匹配的两端。
#[test]
fn multiline_plain_queries_are_compared_piece_by_piece() {
    let pieces = Pieces::new("Foo\r\nBar\nbaz", false, false).unwrap();
    assert_eq!(pieces.span(), 2);
    assert_eq!(pieces.first("xx FOO", 0), Some(3));
    assert_eq!(pieces.first("FOO x", 0), None);
    assert!(pieces.middle(1, "BAR") && !pieces.middle(1, "BARS"));
    assert_eq!(pieces.last("BAZ!"), Some(3));
    assert_eq!(pieces.last("!baz"), None);

    assert_eq!(
        Pieces::new("a\nb", true, false).unwrap().first("xA", 0),
        None
    );
    let word = Pieces::new("foo\nbar", false, true).unwrap();
    assert_eq!(word.first("afoo", 0), None);
    assert_eq!(word.first("a foo", 0), Some(2));
    assert_eq!(word.last("barn"), None);
    assert!(Pieces::new("one line", false, false).is_none());
}
