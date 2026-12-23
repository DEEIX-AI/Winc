//! 格式化命令拆分的测试：按空白与引号拆参数、`~/` 展开，以及占位符展开后仍是同一个参数。

use super::*;

#[test]
fn placeholders_stay_one_argument() {
    let file = Path::new("/tmp/有 空格/it's $(x).rs");
    assert_eq!(
        expand("--stdin-filepath={file}", file, None, None, None),
        OsString::from("--stdin-filepath=/tmp/有 空格/it's $(x).rs")
    );
    assert_eq!(
        expand("{rust-edition}", file, None, Some("2024"), None),
        "2024"
    );
    assert_eq!(expand("{rust-edition}", file, None, None, None), "2021");
    assert_eq!(expand("{a: .b}", file, None, None, None), "{a: .b}");
    assert_eq!(
        expand("{file}:{file}", Path::new("a"), None, None, None),
        OsString::from("a:a")
    );
    let dir = Path::new("/opt/Winc {file}");
    assert_eq!(
        expand("--config={winc-dir}/tool.json", file, None, None, Some(dir)),
        OsString::from("--config=/opt/Winc {file}/tool.json")
    );
    let temp = Path::new("/tmp/.winc 1.fs");
    assert_eq!(
        expand("--out={temp-file}", file, Some(temp), None, None),
        OsString::from("--out=/tmp/.winc 1.fs")
    );
    assert_eq!(expand("{temp-file}", file, None, None, None), "{temp-file}");
}
