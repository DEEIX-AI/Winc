//! 查找插件需要的程序：项目中的目录先于 `PATH`，路径须存在且是文件。

use std::ffi::OsString;

use super::super::tests::fake_tool;
use super::*;
use crate::test_util::scratch;

#[cfg(unix)] // 用不带扩展名的脚本冒充程序。Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn programs_are_looked_up_in_project_folders_before_path() {
    let dir = scratch("project-before-path");
    let project = dir.join("project");
    let src = project.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let local = fake_tool(&project.join("tools"), "local-tool", "exit 0");
    fake_tool(&project.join("node_modules/.bin"), "node-tool", "exit 0");
    let bin = dir.join("bin");
    fake_tool(&bin, "path-tool", "exit 0");
    let formatter = Formatter::with_vars(vec![(OsString::from("PATH"), bin.into_os_string())]);
    let program = |name: &str| Wanted::Program(name.to_owned());
    let path = |path: &Path| Wanted::Path(path.to_string_lossy().into_owned());
    let wanted = [
        program("local-tool"),
        program("node-tool"),
        program("path-tool"),
        program("winc-missing-tool"),
        path(&local),
        path(&project.join("tools/missing")),
        path(&project.join("tools")),
    ];
    let find = |dirs| formatter.find_wanted(&ToolPlace::Local, (&src, None), &wanted, dirs);
    let listed = ["tools".to_owned()];
    let (yes, no) = (Some(true), Some(false));
    assert_eq!(
        find(ProgramDirs::Listed(&listed)),
        [yes, no, yes, no, yes, no, no]
    );
    assert_eq!(find(ProgramDirs::Default), [no, yes, yes, no, yes, no, no]);
    assert_eq!(find(ProgramDirs::None), [no, no, yes, no, yes, no, no]);
    std::fs::remove_dir_all(&dir).unwrap();
}
