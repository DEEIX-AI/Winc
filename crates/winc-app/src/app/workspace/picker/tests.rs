//! `picker` 模块的测试：快速打开查询位置后缀拆分与前缀解析。

use super::*;
use winc_editor::goto::TargetPos;

#[test]
fn quick_open_queries_split_off_line_numbers() {
    assert_eq!(split_goto("main.rs"), ("main.rs", None));
    assert_eq!(
        split_goto("main.rs:42"),
        ("main.rs", Some(TargetPos::line(42)))
    );
    assert_eq!(
        split_goto("main.rs:42:"),
        ("main.rs", Some(TargetPos::line(42)))
    );
    assert_eq!(
        split_goto("main.rs:42:7"),
        ("main.rs", Some(TargetPos::line_col(42, 7)))
    );
    assert_eq!(
        split_goto("main.rs(3, 15)"),
        ("main.rs", Some(TargetPos::line_col(3, 15)))
    );
    assert_eq!(
        split_goto("main.rs#L10"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(split_goto(":42"), ("", Some(TargetPos::line(42))));
    assert_eq!(split_goto(":42-"), ("", Some(TargetPos::line(42))));
    assert_eq!(split_goto("::128"), ("", Some(TargetPos::Offset(128))));
    assert_eq!(split_goto("a:b"), ("a:b", None));
    assert_eq!(split_goto("main.rs:"), ("main.rs", None));
    assert_eq!(
        split_goto("main.rs:42-"),
        ("main.rs", Some(TargetPos::line(42)))
    );
    assert_eq!(
        split_goto("main.rs#L10-L"),
        ("main.rs", Some(TargetPos::line(10)))
    );
    assert_eq!(
        split_goto("main.rs(10,"),
        ("main.rs", Some(TargetPos::line(10)))
    );
}

#[test]
fn strip_root_prefix_handles_non_ascii_and_windows_case() {
    assert_eq!(
        strip_root_prefix_with("测试文件", Path::new(r"C:\repo"), true),
        None
    );
    assert_eq!(
        strip_root_prefix_with("中文目录/文件.rs", Path::new(r"C:\repo"), true),
        None
    );
    assert_eq!(
        strip_root_prefix_with(r"c:\REPO\src\main.rs", Path::new(r"C:\repo"), true),
        Some("src/main.rs".into())
    );
    assert_eq!(
        strip_root_prefix_with(r"c:\REPO\src\main.rs", Path::new(r"C:\repo"), false),
        None
    );
    assert_eq!(
        strip_root_prefix_with("/repo/src/main.rs", Path::new("/repo"), false),
        Some("src/main.rs".into())
    );
}

#[test]
fn remote_preview_col_maps_back_to_symbol_start_col() {
    // 无缩进：`fn foo_bar() {}`，查询 `bar` 命中第 7 列，`foo_bar` 起始在预览第 3 列 -> 源文件第 3 列。
    let preview = "fn foo_bar() {}";
    let syms =
        winc_editor::symbols::symbols(&ropey::Rope::from_str(preview), winc_syntax::detect("a.rs"));
    assert_eq!(syms[0].name, "foo_bar");
    assert_eq!(
        modes::preview_col_to_source_col(7, preview, 7, syms[0].col),
        3
    );

    // 带 4 空格缩进：`    fn foo_bar() {}`，`bar` 在源文件第 11 列，预览去掉了缩进，因此符号起始应在源文件第 7 列。
    assert_eq!(
        modes::preview_col_to_source_col(11, preview, 7, syms[0].col),
        7
    );

    // 超过 PREVIEW_BEFORE 时预览以 `…` 截断前部：`…` 占 1 字符（3 字节），
    // `foo_bar` 在预览第 22 列，`bar` 在预览第 26 列；若源文中 `bar` 在第 38 列，则 `foo_bar` 应在源文件第 34 列。
    let clipped = "…fn very_long_prefix_foo_bar() {}";
    let foo_col = clipped[..clipped.find("foo_bar").unwrap()].chars().count();
    let highlight_byte = clipped.find("bar").unwrap();
    assert_eq!(
        modes::preview_col_to_source_col(38, clipped, highlight_byte, foo_col),
        34
    );
}

#[test]
fn workspace_symbol_scan_skips_files_exceeding_max_bytes() {
    let dir = std::env::temp_dir().join(format!("winc-sym-limit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let small = dir.join("small.rs");
    std::fs::write(&small, "fn kept_symbol() {}\n").unwrap();

    let huge = dir.join("huge.rs");
    let mut big = String::from("fn skipped_symbol() {}\n");
    big.push_str(&"// ".repeat((modes::WORKSPACE_SYMBOL_MAX_BYTES / 3) + 100));
    assert!(big.len() > modes::WORKSPACE_SYMBOL_MAX_BYTES);
    std::fs::write(&huge, big).unwrap();

    let cancel = std::sync::atomic::AtomicBool::new(false);
    let syms = modes::extract_workspace_symbols(
        vec![
            (small.clone(), "small.rs".into()),
            (huge.clone(), "huge.rs".into()),
        ],
        Default::default(),
        Vec::new(),
        &cancel,
    );
    let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["kept_symbol"]);

    let _ = std::fs::remove_dir_all(&dir);
}
