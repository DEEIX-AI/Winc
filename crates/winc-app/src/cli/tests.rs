//! 命令行参数的测试：选项、`--` 之后的参数、`文件:行[:列]` 的拆分与用法。

use super::*;

fn args(list: &[&str]) -> Result<Args, String> {
    parse(list.iter().map(OsString::from))
}

fn at(path: &str, line: Option<usize>, col: Option<usize>) -> Target {
    let pos = line.map(|l| match col {
        Some(c) => TargetPos::line_col((l + 1) as i64, c + 1),
        None => TargetPos::line((l + 1) as i64),
    });
    Target {
        path: PathBuf::from(path),
        pos,
    }
}

fn at_pos(path: &str, pos: TargetPos) -> Target {
    Target {
        path: PathBuf::from(path),
        pos: Some(pos),
    }
}

#[test]
fn files_lines_and_options() {
    assert_eq!(args(&[]).unwrap(), Args::default());
    let parsed = args(&["-w", "/no/such/a.rs:12", "/no/such/b.rs:3:7", "c"]).unwrap();
    assert!(parsed.wait && !parsed.stdin && parsed.one_off());
    assert_eq!(
        parsed.targets,
        [
            at("/no/such/a.rs", Some(11), None),
            at("/no/such/b.rs", Some(2), Some(6)),
            at("c", None, None),
        ]
    );
    assert!(args(&["-"]).unwrap().stdin);
    // 另开一个进程不是临时打开：仍然恢复现场、记录最近列表。
    let parsed = args(&["-n", "."]).unwrap();
    assert!(parsed.new_instance && !parsed.one_off());
    assert_eq!(parsed.targets, [at(".", None, None)]);
    assert!(args(&["--new-instance"]).unwrap().new_instance);
    // `--` 之后的参数都按文件处理，包括 `-x`。
    assert_eq!(args(&["--", "-x"]).unwrap().targets, [at("-x", None, None)]);
    // 行号为 0、行号不是数字、冒号前的路径为空时，不拆分。
    assert_eq!(args(&["a:0"]).unwrap().targets, [at("a:0", None, None)]);
    assert_eq!(args(&["a:b"]).unwrap().targets, [at("a:b", None, None)]);
    assert_eq!(args(&[":3"]).unwrap().targets, [at(":3", None, None)]);

    // 兼容 `-g` / `--goto` 以及更多常见行列与范围写法。
    let goto = args(&[
        "-g",
        "/no/such/a.rs:10:",
        "--goto",
        "/no/such/b.ts(3,15)",
        "/no/such/c.rs#L12",
        "/no/such/d.rs:10-20",
        "/no/such/e.rs:10:5-20:10",
        "/no/such/f.rs#L10C5-L20C10",
        "/no/such/g.rs(10,5,20,10)",
    ])
    .unwrap();
    assert_eq!(
        goto.targets,
        [
            at("/no/such/a.rs", Some(9), None),
            at("/no/such/b.ts", Some(2), Some(14)),
            at("/no/such/c.rs", Some(11), None),
            at_pos(
                "/no/such/d.rs",
                TargetPos::LineCol {
                    line: 10,
                    col: None,
                    end_line: Some(20),
                    end_col: None,
                },
            ),
            at_pos(
                "/no/such/e.rs",
                TargetPos::LineCol {
                    line: 10,
                    col: Some(5),
                    end_line: Some(20),
                    end_col: Some(10),
                },
            ),
            at_pos(
                "/no/such/f.rs",
                TargetPos::LineCol {
                    line: 10,
                    col: Some(5),
                    end_line: Some(20),
                    end_col: Some(10),
                },
            ),
            at_pos(
                "/no/such/g.rs",
                TargetPos::LineCol {
                    line: 10,
                    col: Some(5),
                    end_line: Some(20),
                    end_col: Some(10),
                },
            ),
        ]
    );
}

#[test]
fn existing_files_with_colons_open_as_they_are() {
    let dir = std::env::temp_dir().join(format!("winc-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let odd = dir.join("note:12");
    std::fs::write(&odd, "").unwrap();
    let parsed = parse([odd.clone().into_os_string()]).unwrap();
    assert_eq!(parsed.targets[0].path, odd);
    assert_eq!(parsed.targets[0].pos, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `-d`、`--diff` 之后的两个参数是要比较的文件（不拆出行号，不当作选项），可以多次给出，可与
/// 其他目标和 `--wait` 一起使用；不足两个文件时说明原因，不能与 `ssh://` 参数一起使用。
#[test]
fn diffs_take_two_files_each() {
    let diff = |left: &str, right: &str| Diff {
        left: PathBuf::from(left),
        right: PathBuf::from(right),
    };
    let parsed = args(&["-d", "a.rs", "-b.rs:3", "c.rs", "--diff", "x", "y"]).unwrap();
    assert_eq!(parsed.diffs, [diff("a.rs", "-b.rs:3"), diff("x", "y")]);
    assert_eq!(parsed.targets, [at("c.rs", None, None)]);
    let parsed = args(&["-w", "-d", "a", "b"]).unwrap();
    assert!(parsed.wait && parsed.targets.is_empty());
    for list in [&["-d"][..], &["--diff", "a"]] {
        assert!(args(list).unwrap_err().contains("--diff"), "{list:?}");
    }
    let mixed = args(&["ssh://host/srv/a.rs", "-d", "a", "b"]).unwrap_err();
    assert!(mixed.contains("ssh://"), "{mixed}");
}

/// 要比较的文件都存在且是文件时才通过检查；目录和不存在的路径说明原因。
#[test]
fn diffs_must_name_existing_files() {
    let dir = std::env::temp_dir().join(format!("winc-cli-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(&file, "a").unwrap();
    let check = |right: &std::path::Path| {
        let diffs = vec![Diff {
            left: file.clone(),
            right: right.to_path_buf(),
        }];
        check_diffs(&Args {
            diffs,
            ..Args::default()
        })
    };
    assert_eq!(check(&file), Ok(()));
    for bad in [dir.clone(), dir.join("missing.txt")] {
        let error = check(&bad).unwrap_err();
        assert!(error.contains(&*bad.to_string_lossy()), "{error}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn wsl_resolves_absolute_paths_inside_the_distribution() {
    let parsed =
        parse(["--wsl", "Ubuntu", "/home/me/a.rs:3:2", "b.rs"].map(OsString::from)).unwrap();
    let place = winc_editor::wsl::locate(&parsed.targets[0].path).unwrap();
    assert_eq!(
        (place.distro.as_str(), place.path.as_str()),
        ("Ubuntu", "/home/me/a.rs")
    );
    assert_eq!((parsed.targets[0].pos), Some(TargetPos::line_col(3, 2)));
    assert_eq!(parsed.targets[1].path, PathBuf::from("b.rs"));
}

#[test]
fn wsl_needs_a_distribution_name() {
    assert!(parse([OsString::from("--wsl")]).is_err());
}

#[test]
fn the_launcher_flag_is_recorded_and_dropped_when_relaunching() {
    let parsed = args(&["--launcher", "-n", "a"]).unwrap();
    assert!(parsed.launcher && parsed.new_instance);
    assert_eq!(parsed.targets, [at("a", None, None)]);
    // 启动脚本传入的标记不列入用法说明。
    assert!(!usage().contains(LAUNCHER_FLAG));

    // 转到后台的新进程不带该标记；`--` 之后的同名参数是文件名，保留。
    let relaunched = without_launcher_flag(
        ["--launcher", "--wsl", "Ubuntu", "a", "--", "--launcher"].map(OsString::from),
    );
    assert_eq!(
        relaunched,
        ["--wsl", "Ubuntu", "a", "--", "--launcher"].map(OsString::from)
    );
    assert!(!args(&["a"]).unwrap().launcher);
}

/// `winc://file/<绝对路径>[:行[:列]]` 链接：百分号编码解码，忽略查询和片段，Windows 盘符路径去掉
/// 开头的斜杠；没有盘符的 Windows 路径、编码不完整的链接报错，不当作文件名。
#[test]
fn winc_links_open_files_at_a_line() {
    // 绝对路径：Windows 上带盘符，链接写作 `winc://file/C:/…`。
    let (url, dir) = if cfg!(windows) {
        ("winc://file/C:/no/such", "C:/no/such")
    } else {
        ("winc://file/no/such", "/no/such")
    };
    assert_eq!(
        link(&format!("{url}/a%20b.rs:12:3?windowId=1#x")),
        Some(at(&format!("{dir}/a b.rs"), Some(11), Some(2)))
    );
    assert_eq!(
        link(&format!("{url}/a.rs#L10")),
        Some(at(&format!("{dir}/a.rs"), Some(9), None))
    );
    assert_eq!(
        link(&format!("{url}/a.rs#L10-L20")),
        Some(at_pos(
            &format!("{dir}/a.rs"),
            TargetPos::LineCol {
                line: 10,
                col: None,
                end_line: Some(20),
                end_col: None,
            },
        ))
    );
    assert_eq!(
        link(&format!("{url}/a.rs#L10C5-L20C10")),
        Some(at_pos(
            &format!("{dir}/a.rs"),
            TargetPos::LineCol {
                line: 10,
                col: Some(5),
                end_line: Some(20),
                end_col: Some(10),
            },
        ))
    );
    let upper = url.replacen("winc", "WINC", 1);
    assert_eq!(
        link(&format!("{upper}/dir")),
        Some(at(&format!("{dir}/dir"), None, None))
    );
    if cfg!(windows) {
        assert_eq!(link("winc://file/no/drive"), None);
    }
    for bad in [
        "winc://file".to_owned(),
        "winc://open/no/such/a.rs".to_owned(),
        format!("{url}/%e4"),
        format!("{url}/%zz"),
        "vscode://file/no/such/a.rs".to_owned(),
        // 网络路径和设备路径：链接可以来自网页，不能让本机去连接别的主机。
        "winc://file//host/share/a.rs".to_owned(),
        "winc://file/%5C%5Chost%5Cshare%5Ca.rs".to_owned(),
        "winc://file/%2F%2Fhost/share/a.rs".to_owned(),
    ] {
        assert_eq!(link(&bad), None, "{bad}");
    }
    let parsed = args(&[&format!("{url}/a.rs:2")]).unwrap();
    assert_eq!(parsed.targets, [at(&format!("{dir}/a.rs"), Some(1), None)]);
    assert!(args(&[&format!("{url}/%zz")]).is_err());
}

/// `ssh://` 参数：主机按 `ssh` 的写法校验，路径按百分号编码解码，末尾的行号和列号拆出；按写法
/// 分出项目目录和文件；写回参数后解析出同样的目标。
#[test]
fn ssh_arguments_name_a_remote_folder_and_files() {
    let host = winc_backend::Target::new("me@devbox:2222").unwrap();
    let at = |path: &str, line: Option<usize>, col: Option<usize>| Target {
        path: winc_backend::virtual_path(&host, path.as_bytes()),
        pos: line.map(|l| match col {
            Some(c) => TargetPos::line_col((l + 1) as i64, c + 1),
            None => TargetPos::line((l + 1) as i64),
        }),
    };
    let at_pos = |path: &str, pos| Target {
        path: winc_backend::virtual_path(&host, path.as_bytes()),
        pos: Some(pos),
    };
    let parsed = args(&[
        "ssh://me@devbox:2222/home/me/project",
        "SSH://me@devbox:2222/home/me/project/src/a%20b.py:12:3?x#y",
    ])
    .unwrap();
    let (folder, file) = (
        at("/home/me/project", None, None),
        at("/home/me/project/src/a b.py", Some(11), Some(2)),
    );
    assert_eq!(parsed.targets, [folder.clone(), file.clone()]);
    let open = remote_open(&parsed.targets).unwrap();
    assert_eq!(
        open,
        RemoteOpen {
            target: host.clone(),
            folder: folder.path.clone(),
            files: vec![file.clone()],
        }
    );
    let range_file = at_pos(
        "/home/me/project/src/range.rs",
        TargetPos::LineCol {
            line: 10,
            col: Some(5),
            end_line: Some(20),
            end_col: Some(10),
        },
    );
    let half_col_range = at_pos(
        "/home/me/project/src/half.rs",
        TargetPos::LineCol {
            line: 10,
            col: Some(5),
            end_line: Some(20),
            end_col: None,
        },
    );
    let line_range = at_pos(
        "/home/me/project/src/lines.rs",
        TargetPos::LineCol {
            line: 10,
            col: None,
            end_line: Some(20),
            end_col: None,
        },
    );
    for target in [&folder, &file, &range_file, &half_col_range, &line_range] {
        let again = parse([argument(target)]).unwrap();
        assert_eq!(again.targets, std::slice::from_ref(target));
    }

    // 远端 `#L...` 与 `:行:列-行:列` 均保留完整范围。
    let parsed_frag = args(&[
        "ssh://me@devbox:2222/srv/app/a.rs#L10-L20",
        "ssh://me@devbox:2222/srv/app/b.rs#L10C5-L20C10",
        "ssh://me@devbox:2222/srv/app/c.rs:10:5-20:10",
    ])
    .unwrap();
    assert_eq!(
        parsed_frag.targets,
        [
            at_pos(
                "/srv/app/a.rs",
                TargetPos::LineCol {
                    line: 10,
                    col: None,
                    end_line: Some(20),
                    end_col: None,
                },
            ),
            at_pos(
                "/srv/app/b.rs",
                TargetPos::LineCol {
                    line: 10,
                    col: Some(5),
                    end_line: Some(20),
                    end_col: Some(10),
                },
            ),
            at_pos(
                "/srv/app/c.rs",
                TargetPos::LineCol {
                    line: 10,
                    col: Some(5),
                    end_line: Some(20),
                    end_col: Some(10),
                },
            ),
        ]
    );

    // IPv6 地址。
    let scoped = winc_backend::Target::new("me@[fe80::1%eth0]:2222").unwrap();
    let parsed = args(&["ssh://me@[fe80::1%25eth0]:2222/srv/app/a.rs:3"]).unwrap();
    assert_eq!(
        parsed.targets[0].path,
        winc_backend::virtual_path(&scoped, b"/srv/app/a.rs")
    );
    assert_eq!(parsed.targets[0].pos, Some(TargetPos::line(3)));

    // 只有一个不带行号的参数是目录；只给出文件时项目是它所在的目录；`%3A` 不当作行号。
    let one = |text: &str| remote_open(&args(&[text]).unwrap().targets).unwrap();
    let open = one("ssh://me@devbox:2222/srv/app");
    assert_eq!(
        (open.folder, open.files),
        (at("/srv/app", None, None).path, vec![])
    );
    let open = one("ssh://me@devbox:2222/srv/app/main.rs:3");
    let main = at("/srv/app/main.rs", Some(2), None);
    assert_eq!(
        (open.folder, open.files),
        (at("/srv/app", None, None).path, vec![main])
    );
    let twice = args(&[
        "ssh://me@devbox:2222/srv/app",
        "ssh://me@devbox:2222/srv/app",
    ])
    .unwrap();
    assert_eq!(remote_open(&twice.targets).unwrap().files, []);
    let colon = args(&["ssh://me@devbox:2222/srv/a%3A3"]).unwrap();
    assert_eq!(colon.targets, [at("/srv/a:3", None, None)]);

    // 主机以 `-` 开头会被 `ssh` 当作选项，不接受；没有路径、编码不完整时同样报错。
    for bad in [
        "ssh://-oProxyCommand=x/srv",
        "ssh://devbox",
        "ssh://dev box/srv",
        "ssh://devbox/srv/%zz",
    ] {
        assert!(args(&[bad]).is_err(), "{bad}");
    }
    // 不能与本机路径、其他主机、`--wait` 一起使用；两个互不包含的目录无法决定项目。
    for list in [
        &["ssh://devbox/srv", "/no/such/local"][..],
        &["/no/such/local", "ssh://devbox/srv"],
        &["ssh://devbox/srv", "ssh://other/srv/a.rs:1"],
        &["-w", "ssh://devbox/srv/a.rs:1"],
        &["ssh://devbox/srv/a", "ssh://devbox/srv/b"],
    ] {
        assert!(args(list).is_err(), "{list:?}");
    }
}

/// 资源管理器在盘符根目录传入的 `"C:\"` 到程序里是 `C:"`：补回结尾的反斜杠。
#[test]
fn a_path_that_lost_its_trailing_backslash_gets_it_back() {
    assert_eq!(unquoted("C:\""), Some("C:\\".to_owned()));
    assert_eq!(unquoted("D:\\work\""), Some("D:\\work\\".to_owned()));
    assert_eq!(unquoted("C:\\work"), None);
    assert_eq!(unquoted("\""), None);
    assert_eq!(unquoted("a\"b\""), None);
}
