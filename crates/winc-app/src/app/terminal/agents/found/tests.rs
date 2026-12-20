//! 用临时目录模拟 `PATH`，不依赖测试机上实际安装了哪些助理。

use std::ffi::OsString;

use super::*;

fn touch(path: &std::path::Path) {
    std::fs::write(path, b"").unwrap();
}

#[test]
fn finds_known_commands_present_in_path() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("claude"));
    touch(&dir.path().join("grok"));

    let path: OsString = dir.path().as_os_str().to_owned();
    let found = agents(Some(&path));

    let commands: Vec<&str> = found.iter().map(|a| a.command).collect();
    assert_eq!(commands, ["claude", "grok"]);
}

#[test]
fn returns_nothing_when_path_has_none_of_the_commands() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("bash"));

    let path: OsString = dir.path().as_os_str().to_owned();
    assert!(agents(Some(&path)).is_empty());
}

#[test]
fn returns_nothing_without_a_path() {
    assert!(agents(None).is_empty());
}
