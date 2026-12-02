//! 位置识别的测试：常见编译器的 `文件:行:列` 写法、Windows 盘符与反斜杠、折行、
//! 引号带空格路径、不误认时间与端口、格数而非字数。

use super::*;

fn found(text: &str) -> Vec<(String, usize, Option<usize>, &str)> {
    let line = Line {
        text: text.into(),
        ..Line::default()
    };
    locations(&line, false)
        .into_iter()
        .map(|l| {
            let line_no = l.line().unwrap();
            let col_no = l.col();
            let cells: String = text.chars().skip(l.start).take(l.end - l.start).collect();
            (l.path, line_no, col_no, &*cells.leak())
        })
        .collect()
}

#[test]
fn recognizes_the_usual_compiler_formats() {
    type Expected<'a> = &'a [(&'a str, usize, Option<usize>, &'a str)];
    let cases: &[(&str, Expected)] = &[
        (
            "  --> src/main.rs:3:5",
            &[("src/main.rs", 3, Some(5), "src/main.rs:3:5")],
        ),
        (
            "a.c:10:2: error: expected ';'",
            &[("a.c", 10, Some(2), "a.c:10:2")],
        ),
        (
            "lib/x.rs:7:fn main() {",
            &[("lib/x.rs", 7, None, "lib/x.rs:7")],
        ),
        (
            "src/a.ts(3,15): error TS2322",
            &[("src/a.ts", 3, Some(15), "src/a.ts(3,15)")],
        ),
        (
            "src/a.ts(3, 15): error TS2322",
            &[("src/a.ts", 3, Some(15), "src/a.ts(3, 15)")],
        ),
        ("Foo.cs(12): warning", &[("Foo.cs", 12, None, "Foo.cs(12)")]),
        (
            r#"  File "/usr/lib/x.py", line 42, in <module>"#,
            &[("/usr/lib/x.py", 42, None, r#""/usr/lib/x.py", line 42"#)],
        ),
        (
            "./build.sh:3: and ../up/b.go:4:1",
            &[
                ("./build.sh", 3, None, "./build.sh:3"),
                ("../up/b.go", 4, Some(1), "../up/b.go:4:1"),
            ],
        ),
        (
            r"C:\proj\src\main.rs:10:5: error",
            &[(
                r"C:\proj\src\main.rs",
                10,
                Some(5),
                r"C:\proj\src\main.rs:10:5",
            )],
        ),
        (
            r"src\Makefile:3: missing",
            &[(r"src\Makefile", 3, None, r"src\Makefile:3")],
        ),
        (
            "Foo.cs:line 1260",
            &[("Foo.cs", 1260, None, "Foo.cs:line 1260")],
        ),
        (
            r#""my dir/foo.py", line 42, col 7"#,
            &[(
                "my dir/foo.py",
                42,
                Some(7),
                r#""my dir/foo.py", line 42, col 7"#,
            )],
        ),
        (
            "src/a.rs#L10-L20",
            &[("src/a.rs", 10, None, "src/a.rs#L10-L20")],
        ),
        (
            "src/a.rs[12, 4]",
            &[("src/a.rs", 12, Some(4), "src/a.rs[12, 4]")],
        ),
        (
            r#"File "script", line 3, in <module>"#,
            &[("script", 3, None, r#""script", line 3"#)],
        ),
        ("foo.log:12:0 error", &[("foo.log", 12, None, "foo.log:12")]),
        (
            "foo.log:12:10:20:30 ERROR",
            &[("foo.log", 12, Some(10), "foo.log:12:10")],
        ),
    ];
    for (text, expected) in cases {
        let expected: Vec<_> = expected
            .iter()
            .map(|&(p, l, c, s)| (p.to_string(), l, c, s))
            .collect();
        assert_eq!(found(text), expected, "{text:?}");
    }
}

#[test]
fn leaves_times_ports_and_prose_alone() {
    for text in [
        "finished at 12:30:45",
        "listening on localhost:8080",
        "see https://example.com/a",
        "warning: unused variable: `x`",
        "dir/:3",
        "File \"<stdin>\", line 1",
        "a.rs:0:1",
    ] {
        assert!(found(text).is_empty(), "{text:?}: {:?}", found(text));
    }
}

#[test]
fn links_also_take_bare_paths_and_urls() {
    let line = Line {
        text: "M src/main.rs, see https://example.com/a_(b). (http://x.io/y)".into(),
        ..Line::default()
    };
    let paths: Vec<_> = locations(&line, true)
        .into_iter()
        .map(|l| {
            let line_no = l.line();
            (l.path, line_no)
        })
        .collect();
    assert!(paths.contains(&("src/main.rs".into(), None)), "{paths:?}");
    let found: Vec<String> = urls(&line).into_iter().map(|u| u.2).collect();
    assert_eq!(found, ["https://example.com/a_(b)", "http://x.io/y"]);
    let none = Line {
        text: "nohttps://x and http:// alone".into(),
        ..Line::default()
    };
    assert!(urls(&none).is_empty());
}

#[test]
fn a_url_wrapped_over_several_rows_is_taken_whole() {
    let row = |text: &str, wrapped: bool| Line {
        text: text.into(),
        wrapped,
        ..Line::default()
    };
    let rows = [
        row("open https://exam", true),
        row("ple.com/device?co", true),
        row("de=AB-12 now", false),
    ];
    let rows: Vec<&Line> = rows.iter().collect();
    let url = "https://example.com/device?code=AB-12";
    // 鼠标在哪一行，返回的就是网址在那一行里占的格子。
    assert_eq!(url_across(&rows, 0, 8), Some((5, 17, url.into())));
    assert_eq!(url_across(&rows, 1, 0), Some((0, 17, url.into())));
    assert_eq!(url_across(&rows, 2, 7), Some((0, 8, url.into())));
    assert_eq!(url_across(&rows, 0, 2), None);
    assert_eq!(url_across(&rows, 2, 9), None);
}

#[test]
fn a_path_wrapped_over_rows_is_taken_whole() {
    let row = |text: &str, wrapped: bool| Line {
        text: text.into(),
        wrapped,
        ..Line::default()
    };
    let rows = [
        row("at crates/winc-app/src/", true),
        row("app/terminal/link.rs:42:5", false),
    ];
    let rows: Vec<&Line> = rows.iter().collect();
    let hit = location_across(&rows, 0, 5, true).unwrap();
    assert_eq!(hit.path, "crates/winc-app/src/app/terminal/link.rs");
    assert_eq!(hit.pos, Some(TargetPos::line_col(42, 5)));
    assert_eq!((hit.start, hit.end), (3, 23));

    let hit2 = location_across(&rows, 1, 21, true).unwrap();
    assert_eq!(hit2.path, "crates/winc-app/src/app/terminal/link.rs");
    assert_eq!((hit2.start, hit2.end), (0, 25));

    let logical = locations_in_logical(&rows);
    assert_eq!(logical.len(), 1);
    assert_eq!((logical[0].start_row, logical[0].start_col), (0, 3));
    assert_eq!((logical[0].end_row, logical[0].end_col), (1, 25));
}
