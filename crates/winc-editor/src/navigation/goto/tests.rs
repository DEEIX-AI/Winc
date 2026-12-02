use super::*;

#[test]
fn parses_goto_inputs_for_lines_columns_ranges_negative_and_offsets() {
    assert_eq!(parse_goto_input("42"), Some(TargetPos::line(42)));
    assert_eq!(parse_goto_input(":42"), Some(TargetPos::line(42)));
    assert_eq!(parse_goto_input(":42:7"), Some(TargetPos::line_col(42, 7)));
    assert_eq!(parse_goto_input("42, 7"), Some(TargetPos::line_col(42, 7)));
    assert_eq!(parse_goto_input(":-10"), Some(TargetPos::line(-10)));
    assert_eq!(parse_goto_input("-10:3"), Some(TargetPos::line_col(-10, 3)));
    assert_eq!(parse_goto_input("::0"), Some(TargetPos::Offset(0)));
    assert_eq!(parse_goto_input("::500"), Some(TargetPos::Offset(500)));
    assert_eq!(parse_goto_input("::-100"), Some(TargetPos::Offset(-100)));
    assert_eq!(
        parse_goto_input(":10-20"),
        Some(TargetPos::LineCol {
            line: 10,
            col: None,
            end_line: Some(20),
            end_col: None,
        })
    );
    assert_eq!(
        parse_goto_input("10:5-12:8"),
        Some(TargetPos::LineCol {
            line: 10,
            col: Some(5),
            end_line: Some(12),
            end_col: Some(8),
        })
    );
    assert_eq!(parse_goto_input(""), None);
    assert_eq!(parse_goto_input(":"), None);
    assert_eq!(parse_goto_input("::"), None);
    assert_eq!(parse_goto_input(":0"), None);
    assert_eq!(parse_goto_input(":abc"), None);

    // 正在输入中的未完成范围/列后缀依然可以解析出前段位置。
    assert_eq!(parse_goto_input(":10-"), Some(TargetPos::line(10)));
    assert_eq!(parse_goto_input(":10:5-"), Some(TargetPos::line_col(10, 5)));
    assert_eq!(
        parse_goto_input(":10:5-12:"),
        Some(TargetPos::LineCol {
            line: 10,
            col: Some(5),
            end_line: Some(12),
            end_col: None,
        })
    );
    assert_eq!(parse_goto_input(":10:"), Some(TargetPos::line(10)));
    assert_eq!(parse_goto_input(":10,"), Some(TargetPos::line(10)));
    assert_eq!(parse_goto_input(":-10:"), Some(TargetPos::line(-10)));
    assert_eq!(parse_goto_input(":L10-"), Some(TargetPos::line(10)));
    assert_eq!(parse_goto_input(":L10-L"), Some(TargetPos::line(10)));
}

#[test]
fn split_quick_open_handles_incomplete_typing_and_quotes() {
    assert_eq!(split_quick_open("main.rs:"), ("main.rs", None));
    assert_eq!(split_quick_open("main.rs:-"), ("main.rs", None));
    assert_eq!(
        split_quick_open("main.rs:10-"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(
        split_quick_open("main.rs:10:5-"),
        ("main.rs", Some(TargetPos::line_col(10, 5)))
    );
    assert_eq!(
        split_quick_open("main.rs:10:5-12:"),
        (
            "main.rs",
            Some(TargetPos::LineCol {
                line: 10,
                col: Some(5),
                end_line: Some(12),
                end_col: None,
            })
        )
    );
    assert_eq!(
        split_quick_open("main.rs:10,"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(split_quick_open("main.rs#"), ("main.rs", None));
    assert_eq!(split_quick_open("main.rs#L"), ("main.rs", None));
    assert_eq!(
        split_quick_open("main.rs#L10-"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(
        split_quick_open("main.rs#L10-L"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(
        split_quick_open("main.rs(10"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(
        split_quick_open("main.rs(10,"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(
        split_quick_open("main.rs[10:"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(split_quick_open("main.rs:line "), ("main.rs", None));
    assert_eq!(
        split_quick_open("main.rs:line 10, col "),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(
        split_quick_open("main.rs:-10"),
        ("main.rs", Some(TargetPos::line(-10)))
    );
    assert_eq!(
        split_quick_open("main.rs:-10:3"),
        ("main.rs", Some(TargetPos::line_col(-10, 3)))
    );
    assert_eq!(
        split_quick_open("main.rs:-10,3"),
        ("main.rs", Some(TargetPos::line_col(-10, 3)))
    );
    assert_eq!(
        split_quick_open("main.rs:-10:"),
        ("main.rs", Some(TargetPos::line(-10)))
    );
    assert_eq!(
        split_quick_open("main.rs:-10,"),
        ("main.rs", Some(TargetPos::line(-10)))
    );
    assert_eq!(
        split_quick_open("main.rs:-10:3:"),
        ("main.rs", Some(TargetPos::line_col(-10, 3)))
    );
    assert_eq!(
        split_quick_open(r"C:\proj\main.rs:-10:3"),
        (r"C:\proj\main.rs", Some(TargetPos::line_col(-10, 3)))
    );
    assert_eq!(
        split_quick_open("main.rs::500"),
        ("main.rs", Some(TargetPos::Offset(500)))
    );
    assert_eq!(
        split_quick_open("\"src/main.rs\":10-"),
        ("src/main.rs", Some(TargetPos::line(10)))
    );
    // 常规文件名或非跳转符号不被破坏。
    assert_eq!(split_quick_open("a:b"), ("a:b", None));
    assert_eq!(split_quick_open("foo(bar"), ("foo(bar", None));
    assert_eq!(split_quick_open("[id].tsx"), ("[id].tsx", None));
    assert_eq!(
        split_quick_open(r"C:\proj\main.rs"),
        (r"C:\proj\main.rs", None)
    );
}

#[test]
fn resolves_positions_ranges_negative_lines_and_offsets() {
    // 4 行，每行 4 个字符 + 换行（简化为固定每行 5 个字符：0, 5, 10, 15）。
    let line_col_to_pos = |l: usize, c: usize| l * 5 + c.min(4);
    let line_len = |_: usize| 4;
    assert_eq!(
        TargetPos::line(-1).resolve(4, 20, line_col_to_pos, line_len),
        (15, 15)
    );
    assert_eq!(
        TargetPos::line(-2).resolve(4, 20, line_col_to_pos, line_len),
        (10, 10)
    );
    assert_eq!(
        TargetPos::LineCol {
            line: 2,
            col: None,
            end_line: Some(3),
            end_col: None,
        }
        .resolve(4, 20, line_col_to_pos, line_len),
        (5, 14)
    );
    assert_eq!(
        TargetPos::Offset(7).resolve(4, 20, line_col_to_pos, line_len),
        (7, 7)
    );
    assert_eq!(
        TargetPos::Offset(-3).resolve(4, 20, line_col_to_pos, line_len),
        (17, 17)
    );
}

#[test]
fn parses_fragment_targets_without_confusing_markdown_headings() {
    assert_eq!(parse_fragment_target("#L10"), Some(TargetPos::line(10)));
    assert_eq!(
        parse_fragment_target("#L10-L20"),
        Some(TargetPos::LineCol {
            line: 10,
            col: None,
            end_line: Some(20),
            end_col: None,
        })
    );
    assert_eq!(
        parse_fragment_target("#L10C5"),
        Some(TargetPos::line_col(10, 5))
    );
    assert_eq!(
        parse_fragment_target("#L10C5-L20C10"),
        Some(TargetPos::LineCol {
            line: 10,
            col: Some(5),
            end_line: Some(20),
            end_col: Some(10),
        })
    );
    assert_eq!(
        parse_fragment_target("#10:5"),
        Some(TargetPos::line_col(10, 5))
    );
    assert_eq!(parse_fragment_target("#overview"), None);
    assert_eq!(parse_fragment_target("#section-1"), None);
    assert_eq!(parse_fragment_target("#line-numbers"), None);
}

#[test]
fn splits_filter_ranges_across_common_formats() {
    assert_eq!(split_filter_range("main.rs"), ("main.rs", None));
    assert_eq!(
        split_filter_range("main.rs:42"),
        ("main.rs", Some(TargetPos::line(42)))
    );
    assert_eq!(
        split_filter_range("main.rs:42:"),
        ("main.rs", Some(TargetPos::line(42)))
    );
    assert_eq!(
        split_filter_range("main.rs:42:7:"),
        ("main.rs", Some(TargetPos::line_col(42, 7)))
    );
    assert_eq!(
        split_filter_range("main.rs:42,7"),
        ("main.rs", Some(TargetPos::line_col(42, 7)))
    );
    assert_eq!(
        split_filter_range("main.rs#L10-L20"),
        (
            "main.rs",
            Some(TargetPos::LineCol {
                line: 10,
                col: None,
                end_line: Some(20),
                end_col: None,
            })
        )
    );
    assert_eq!(
        split_filter_range("src/a.ts(3, 15)"),
        ("src/a.ts", Some(TargetPos::line_col(3, 15)))
    );
    assert_eq!(
        split_filter_range("src/a.ts[3:15]"),
        ("src/a.ts", Some(TargetPos::line_col(3, 15)))
    );
    assert_eq!(split_filter_range("[id].tsx"), ("[id].tsx", None));
    assert_eq!(
        split_filter_range("Foo.cs:line 1260, col 4"),
        ("Foo.cs", Some(TargetPos::line_col(1260, 4)))
    );
    assert_eq!(
        split_filter_range(r"C:\proj\main.rs:10:5"),
        (r"C:\proj\main.rs", Some(TargetPos::line_col(10, 5)))
    );
    assert_eq!(
        split_filter_range(r"C:\proj\main.rs"),
        (r"C:\proj\main.rs", None)
    );
    assert_eq!(split_filter_range(":42"), ("", Some(TargetPos::line(42))));
    assert_eq!(
        split_filter_range("::128"),
        ("", Some(TargetPos::Offset(128)))
    );
    assert_eq!(split_filter_range("main.rs:"), ("main.rs:", None));
    assert_eq!(split_filter_range("a:0"), ("a:0", None));
    assert_eq!(split_filter_range("a:b"), ("a:b", None));
}

#[test]
fn scans_terminal_and_editor_locations() {
    let scan = |s: &str, bare: bool| {
        let chars: Vec<char> = s.chars().collect();
        scan_locations(&chars, bare)
            .into_iter()
            .map(|l| {
                let span: String = chars[l.start..l.end].iter().collect();
                (l.path, l.pos, span)
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(
        scan(r"C:\proj\src\main.rs:10:5: error", false),
        [(
            r"C:\proj\src\main.rs".into(),
            Some(TargetPos::line_col(10, 5)),
            r"C:\proj\src\main.rs:10:5".into(),
        )]
    );
    assert_eq!(
        scan(r"src\Makefile:3: missing", false),
        [(
            r"src\Makefile".into(),
            Some(TargetPos::line(3)),
            r"src\Makefile:3".into(),
        )]
    );
    assert_eq!(
        scan("src/a.ts(3, 15): error TS2322", false),
        [(
            "src/a.ts".into(),
            Some(TargetPos::line_col(3, 15)),
            "src/a.ts(3, 15)".into(),
        )]
    );
    assert_eq!(
        scan("src/a.rs:10:5-20", false),
        [(
            "src/a.rs".into(),
            Some(TargetPos::LineCol {
                line: 10,
                col: Some(5),
                end_line: Some(10),
                end_col: Some(20),
            }),
            "src/a.rs:10:5-20".into(),
        )]
    );
    assert_eq!(
        scan(r#""my dir/foo.py", line 42, col 7"#, false),
        [(
            "my dir/foo.py".into(),
            Some(TargetPos::line_col(42, 7)),
            r#""my dir/foo.py", line 42, col 7"#.into(),
        )]
    );
    assert_eq!(
        scan("Foo.cs:line 1260", false),
        [(
            "Foo.cs".into(),
            Some(TargetPos::line(1260)),
            "Foo.cs:line 1260".into(),
        )]
    );
    assert_eq!(
        scan("foo.rs[12, 4]", false),
        [(
            "foo.rs".into(),
            Some(TargetPos::line_col(12, 4)),
            "foo.rs[12, 4]".into(),
        )]
    );
    assert!(scan("https://example.com/a:80", true).is_empty());
    assert!(scan("ssh://me@devbox:2222/srv/app/a.rs:10", true).is_empty());
    assert!(scan("winc://file/C:/proj/a.rs:10", true).is_empty());
    assert!(scan("git://github.com/org/repo.git", true).is_empty());
    assert!(scan("finished at 12:30:45", false).is_empty());
    assert!(scan("localhost:8080", false).is_empty());

    // `bare` 模式保留目录末尾的路径分隔符（如 `ls -F` 的 `src/`），带行号位置不接受目录结尾。
    assert_eq!(
        scan("src/ crates\\winc-app\\ ./ ../ /", true),
        [
            ("src/".into(), None, "src/".into()),
            (
                "crates\\winc-app\\".into(),
                None,
                "crates\\winc-app\\".into()
            ),
        ]
    );
    assert!(scan("src/:10", false).is_empty());

    // 后段数字无效时回退保留最长有效前缀。
    assert_eq!(
        scan("foo.log:12:0 error", false),
        [(
            "foo.log".into(),
            Some(TargetPos::line(12)),
            "foo.log:12".into(),
        )]
    );
    assert_eq!(
        scan("foo.log:12:10:20:30 ERROR", false),
        [(
            "foo.log".into(),
            Some(TargetPos::line_col(12, 10)),
            "foo.log:12:10".into(),
        )]
    );
    assert_eq!(
        scan("foo.log:12:5-0", false),
        [(
            "foo.log".into(),
            Some(TargetPos::line_col(12, 5)),
            "foo.log:12:5".into(),
        )]
    );
    assert!(scan("foo.log:0:5", false).is_empty());
    assert!(scan("foo.rs 339:0", false).is_empty());

    // Python traceback 中带引号的无扩展名文件名仍可识别，同时过滤伪文件名与 JSON 键值。
    assert_eq!(
        scan(r#"File "script", line 3, in <module>"#, false),
        [(
            "script".into(),
            Some(TargetPos::line(3)),
            r#""script", line 3"#.into(),
        )]
    );
    assert!(scan(r#"File "<stdin>", line 1"#, false).is_empty());
    assert!(scan(r#"{"count":10, "port":8080}"#, false).is_empty());
}
