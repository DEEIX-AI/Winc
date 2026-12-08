//! 列出选项的候选文件：文件模式逐段展开，`PATH` 中只列可执行文件，结果去重，检查当前值。

use std::ffi::OsString;

use super::super::tests::fake_tool;
use super::*;
use crate::test_util::scratch;

#[cfg(unix)] // 用不带扩展名的脚本冒充程序。Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn files_and_path_programs_are_listed_in_pattern_order_without_duplicates() {
    let dir = scratch("listed");
    let project = dir.join("project");
    for venv in [".venv", "venv1", "venv2", ".hidden"] {
        fake_tool(&project.join(venv).join("bin"), "python", "exit 0");
    }
    std::fs::create_dir_all(project.join("venv3/bin/python")).unwrap();
    let (first, second) = (dir.join("bin1"), dir.join("bin2"));
    for name in ["python3.12", "python3", "notpython"] {
        fake_tool(&first, name, "exit 0");
    }
    std::fs::write(first.join("python3-config"), "").unwrap();
    fake_tool(&second, "python3", "exit 0");
    let path = std::env::join_paths([&first, &second, &first]).unwrap();
    let formatter = Formatter::with_vars(vec![(OsString::from("PATH"), path)]);
    let files = [
        ".venv/bin/python",
        "venv*/bin/python",
        "*/bin/python",
        "missing/*",
    ]
    .map(str::to_owned);
    let names = ["python3*".to_owned()];
    let at = |path: PathBuf| path.to_string_lossy().into_owned();
    let lookup = |stored: &str, cancel: &Cancel| {
        let sources = (&files[..], &names[..]);
        formatter.discover_files(&ToolPlace::Local, &project, sources, stored, cancel)
    };
    let listed = lookup("", &Cancel::default());
    let expected = [
        at(project.join(".venv/bin/python")),
        at(project.join("venv1/bin/python")),
        at(project.join("venv2/bin/python")),
        at(first.join("python3")),
        at(first.join("python3.12")),
        at(second.join("python3")),
    ];
    assert_eq!(
        listed,
        Listed {
            values: expected.to_vec(),
            stored: None,
            home: std::env::home_dir().map(at),
        }
    );

    let stored = |value: &str| lookup(value, &Cancel::default()).stored;
    assert_eq!(stored(&expected[3]), Some(true));
    assert_eq!(stored(&at(first.join("python2"))), Some(false));
    assert_eq!(stored(&at(project.join("venv3/bin/python"))), Some(false));
    assert_eq!(stored("python3"), None);
    let cancel = Cancel::default();
    cancel.cancel();
    assert_eq!(lookup(&expected[3], &cancel), Listed::default());
    std::fs::remove_dir_all(&dir).unwrap();
}
