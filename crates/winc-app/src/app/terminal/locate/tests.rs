//! 位置识别的测试：常见编译器的 `文件:行:列` 写法、不误认时间与端口、格数而非字数。

use super::*;

fn found(text: &str) -> Vec<(String, usize, Option<usize>, &str)> {
    let line = Line {
        text: text.into(),
        ..Line::default()
    };
    locations(&line, false)
        .into_iter()
        .map(|l| {
            let cells: String = text.chars().skip(l.start).take(l.end - l.start).collect();
            (l.path, l.line.unwrap(), l.col, &*cells.leak())
        })
        .collect()
}

/// Windows 的盘符路径连同盘符一起认，`\` 也是路径的分隔符。
#[test]
fn windows_paths_keep_the_drive_in_the_target_and_link_span() {
    for (text, path, line, col) in [
        (
            r"D:\work\src\main.rs:10:5",
            r"D:\work\src\main.rs",
            10,
            Some(5),
        ),
        ("C:/work/src/main.rs:10", "C:/work/src/main.rs", 10, None),
        (r"C:\work\Foo.cs(12,3)", r"C:\work\Foo.cs", 12, Some(3)),
        (r"C:\work\Makefile:12", r"C:\work\Makefile", 12, None),
    ] {
        assert_eq!(found(text), [(path.to_owned(), line, col, text)], "{text}");
    }
}

/// 软换行的路径连同折行拼成完整路径，且只返回鼠标所在那一行的格子范围。
#[test]
fn wrapped_paths_and_positions_join_across_rows() {
    let row0 = Line {
        text: "open /home/user/workspace/project/src/".into(),
        wrapped: true,
        ..Line::default()
    };
    let row1 = Line {
        text: "very_long_module/file.rs:42:7 ok".into(),
        wrapped: false,
        ..Line::default()
    };
    let rows = [&row0, &row1];
    let full = "/home/user/workspace/project/src/very_long_module/file.rs";

    // 点击上一行里的路径：得到完整路径和行列号，范围落在第 0 行。
    let on_first = location_across(&rows, 0, 10, true).expect("first row should match");
    assert_eq!(on_first.path, full);
    assert_eq!((on_first.line, on_first.col), (Some(42), Some(7)));
    assert_eq!((on_first.start, on_first.end), (5, 38));

    // 点击下一行里的续行部分（包括行号）：得到同一完整路径，范围落在第 1 行。
    let on_second = location_across(&rows, 1, 5, true).expect("second row should match");
    assert_eq!(on_second.path, full);
    assert_eq!((on_second.line, on_second.col), (Some(42), Some(7)));
    assert_eq!((on_second.start, on_second.end), (0, 29));

    // 路径之后的词不受影响。
    assert_eq!(
        location_across(&rows, 1, 30, true).map(|l| l.path),
        Some("ok".to_owned())
    );
}
