//! 终端链接的测试：`file://` 地址换成路径，Windows 盘符路径按打开的目录所在的主机解析。

use super::*;

#[test]
fn file_urls_become_paths() {
    assert_eq!(
        file_url("file://host/Users/a%20b/x.rs"),
        Some(PathBuf::from("/Users/a b/x.rs"))
    );
    assert_eq!(file_url("https://x"), None);
}

#[cfg(windows)]
#[test]
fn windows_drive_uris_name_local_files() {
    let path = |root: Option<&Path>, url| match file_url_target(root, file_url(url).unwrap()) {
        Some(Target::File { path, .. }) => path,
        other => panic!("{other:?}"),
    };
    let wsl = Path::new(r"\\wsl.localhost\Ubuntu\work");
    for root in [None, Some(Path::new(r"C:\work")), Some(wsl)] {
        assert_eq!(
            path(root, "file:///C:/a%20b/x.txt"),
            PathBuf::from("C:/a b/x.txt")
        );
    }
    // 远端 Windows 主机上的路径同样写作 `/C:/…`，属于那台主机。
    let target = winc_backend::Target::new("me@windows-host").unwrap();
    let root = winc_backend::virtual_path(&target, b"/C:/work");
    assert_eq!(
        path(Some(&root), "file:///C:/x"),
        winc_backend::virtual_path(&target, b"/C:/x")
    );
}
