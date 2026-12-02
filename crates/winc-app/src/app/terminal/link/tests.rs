//! 终端链接的测试：`file://` 地址换成路径与行列（含 Windows 盘符与 `#L` 片段）。

use super::*;

#[test]
fn file_urls_become_paths() {
    assert_eq!(
        file_url("file://host/Users/a%20b/x.rs"),
        Some((PathBuf::from("/Users/a b/x.rs"), None))
    );
    assert_eq!(
        file_url("file:///C:/Users/a%20b/x.rs"),
        Some((PathBuf::from("C:/Users/a b/x.rs"), None))
    );
    assert_eq!(
        file_url("file:///Users/a/x.rs#L10-L20"),
        Some((
            PathBuf::from("/Users/a/x.rs"),
            Some(TargetPos::LineCol {
                line: 10,
                col: None,
                end_line: Some(20),
                end_col: None,
            })
        ))
    );
    assert_eq!(
        file_url("file:///C:/a/x.rs:10:5"),
        Some((PathBuf::from("C:/a/x.rs"), Some(TargetPos::line_col(10, 5))))
    );
    assert_eq!(
        file_url("file:///Users/a/note%3A12"),
        Some((PathBuf::from("/Users/a/note:12"), None))
    );
    assert_eq!(
        file_url("file:///Users/a/x.rs:10#L20"),
        Some((PathBuf::from("/Users/a/x.rs"), Some(TargetPos::line(20))))
    );
    assert_eq!(file_url("https://x"), None);
}
