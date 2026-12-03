use super::*;

const fn range(line: i64, col: Option<usize>, end: (usize, Option<usize>)) -> TargetPos {
    TargetPos {
        line,
        col,
        end: Some(end),
    }
}

#[test]
fn positions_typed_into_go_to_line_are_parsed() {
    let cases: &[(&str, Option<TargetPos>)] = &[
        ("42", Some(TargetPos::line(42))),
        (":42", Some(TargetPos::line(42))),
        ("42:7", Some(TargetPos::point(42, Some(7)))),
        ("42, 7", Some(TargetPos::point(42, Some(7)))),
        ("-1", Some(TargetPos::line(-1))),
        ("-10:3", Some(TargetPos::point(-10, Some(3)))),
        ("10-20", Some(range(10, None, (20, None)))),
        ("10:5-12", Some(range(10, Some(5), (10, Some(12))))),
        ("10:5-12:8", Some(range(10, Some(5), (12, Some(8))))),
        // 输入到一半的分隔符按已写完的部分解析。
        ("10:", Some(TargetPos::line(10))),
        ("10-", Some(TargetPos::line(10))),
        ("10:5-12:", Some(range(10, Some(5), (10, Some(12))))),
        ("", None),
        (":", None),
        ("-", None),
        ("0", None),
        ("abc", None),
        ("1234567890", None),
    ];
    for &(input, expected) in cases {
        assert_eq!(parse_position(input), expected, "{input:?}");
    }
}

#[test]
fn positions_after_a_path_are_split_off() {
    let cases: &[(&str, &str, Option<TargetPos>)] = &[
        ("src/a.rs:42", "src/a.rs", Some(TargetPos::line(42))),
        (
            "src/a.rs:42:7",
            "src/a.rs",
            Some(TargetPos::point(42, Some(7))),
        ),
        (
            "src/a.rs:10-20",
            "src/a.rs",
            Some(range(10, None, (20, None))),
        ),
        (
            "a.rs:10:5-12:8",
            "a.rs",
            Some(range(10, Some(5), (12, Some(8)))),
        ),
        ("a.rs#L10", "a.rs", Some(TargetPos::line(10))),
        ("a.rs#10", "a.rs", Some(TargetPos::line(10))),
        ("a.rs#L10-L20", "a.rs", Some(range(10, None, (20, None)))),
        (
            "a.rs#L10C5-L20C3",
            "a.rs",
            Some(range(10, Some(5), (20, Some(3)))),
        ),
        ("a.ts(3,15)", "a.ts", Some(TargetPos::point(3, Some(15)))),
        ("a.ts (3, 15)", "a.ts", Some(TargetPos::point(3, Some(15)))),
        ("A.cs:line 42", "A.cs", Some(TargetPos::line(42))),
        (
            r"C:\src\a.rs:10:5",
            r"C:\src\a.rs",
            Some(TargetPos::point(10, Some(5))),
        ),
        // 不是位置的写法保持原样。
        ("README.md#overview", "README.md", None),
        ("C:10", "C:10", None),
        (":10", ":10", None),
        ("a.rs:", "a.rs:", None),
        ("a.rs:x", "a.rs:x", None),
    ];
    for &(text, path, pos) in cases {
        let expected = (if pos.is_some() { path } else { text }, pos);
        assert_eq!(split_position(text), expected, "{text:?}");
    }
}

#[test]
fn queries_typed_into_quick_open_keep_the_path_while_the_position_is_unfinished() {
    let cases: &[(&str, &str, Option<TargetPos>)] = &[
        ("main.rs", "main.rs", None),
        ("main.rs:", "main.rs", None),
        ("main.rs:10-", "main.rs", Some(TargetPos::line(10))),
        (
            "main.rs:10:5-12:",
            "main.rs",
            Some(range(10, Some(5), (10, Some(12)))),
        ),
        ("main.rs#", "main.rs", None),
        ("main.rs#L", "main.rs", None),
        ("main.rs#L10-L", "main.rs", Some(TargetPos::line(10))),
        ("main.rs#L10C", "main.rs", Some(TargetPos::line(10))),
        // `#` 之后不是锚点的开头：`#` 属于名称，整段作为查询。
        ("C#", "C#", None),
        ("F#", "F#", None),
        ("notes#c", "notes#c", None),
        ("main.rs(10,", "main.rs", Some(TargetPos::line(10))),
        ("\"src/a b.rs\":3", "src/a b.rs", Some(TargetPos::line(3))),
        ("'main.rs'", "main.rs", None),
    ];
    for &(query, path, pos) in cases {
        assert_eq!(split_typed(query), (path, pos), "{query:?}");
    }
}

#[test]
fn targets_resolve_to_ranges_within_the_text() {
    let text = ropey::Rope::from_str("first\nsecond line\nthird\n");
    let cases: &[(TargetPos, (usize, usize))] = &[
        (TargetPos::line(2), (6, 6)),
        (TargetPos::point(2, Some(3)), (8, 8)),
        // 超出的行号、列号取到末尾，负数行号从末尾倒数（末尾的空行算一行）。
        (TargetPos::line(99), (24, 24)),
        (TargetPos::point(1, Some(99)), (5, 5)),
        (TargetPos::line(-2), (18, 18)),
        (range(1, None, (2, None)), (0, 17)),
        (range(2, Some(1), (2, Some(7))), (6, 12)),
        (range(3, None, (1, None)), (18, 18)),
    ];
    for &(target, expected) in cases {
        assert_eq!(target.resolve(&text), expected, "{target:?}");
    }
}

#[test]
fn suffixes_read_back_as_the_same_target() {
    let targets = [
        TargetPos::line(4),
        TargetPos::point(4, Some(2)),
        range(4, None, (9, None)),
        range(4, Some(2), (9, None)),
        range(4, Some(2), (4, Some(8))),
    ];
    for target in targets {
        let text = format!("a.rs{}", target.suffix());
        assert_eq!(split_position(&text), ("a.rs", Some(target)), "{text}");
    }
}

#[test]
fn diff_prefixes_are_stripped() {
    let cases = [
        ("a/src/x.rs", Some("src/x.rs")),
        (r"b\src\x.rs", Some(r"src\x.rs")),
        ("a/", None),
        ("src/x.rs", None),
    ];
    for (path, expected) in cases {
        assert_eq!(strip_diff_prefix(path), expected, "{path:?}");
    }
}
