//! 版本信息的测试：os-release 的解析。

use super::*;

#[test]
fn os_release_prefers_the_pretty_name_and_unquotes_values() {
    let ubuntu = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n";
    assert_eq!(
        os_release_name(ubuntu).as_deref(),
        Some("Ubuntu 24.04.1 LTS")
    );
    // 没有 `PRETTY_NAME` 时由名称和版本组成；单引号和双引号内的转义都按规范处理。
    assert_eq!(
        os_release_name("NAME='Arch Linux'\nVERSION_ID=rolling\n").as_deref(),
        Some("Arch Linux rolling")
    );
    assert_eq!(
        os_release_name(r#"PRETTY_NAME="A \"quoted\" \$name""#).as_deref(),
        Some(r#"A "quoted" $name"#)
    );
    // 注释、空值和不成对的引号不算。
    assert_eq!(os_release_name("#PRETTY_NAME=x\nNAME=\"\"\n"), None);
    assert_eq!(os_release_name("PRETTY_NAME=\"broken\n"), None);
}
