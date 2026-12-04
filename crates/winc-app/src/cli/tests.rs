//! 命令行参数的测试：选项、`--` 之后的参数、`文件:行[:列]` 的拆分与用法。

use super::*;

fn args(list: &[&str]) -> Result<Args, String> {
    parse(list.iter().map(OsString::from))
}

/// 打开 `path` 的目标；`line`、`col` 从 0 起。
fn at(path: &str, line: Option<usize>, col: Option<usize>) -> Target {
    Target {
        path: PathBuf::from(path),
        pos: position(line, col),
    }
}

/// 由从 0 起的行号、列号得到位置。
fn position(line: Option<usize>, col: Option<usize>) -> Option<TargetPos> {
    line.map(|line| TargetPos::point(line as i64 + 1, col.map(|col| col + 1)))
}

/// 选中第 `line` 至 `end` 行（从 1 起）的位置。
fn lines(line: i64, end: usize) -> Option<TargetPos> {
    Some(TargetPos {
        line,
        col: None,
        end: Some((end, None)),
    })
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
    // `-g` 之后同样是 `文件:行[:列]`；范围、行号锚点和 `文件(行,列)` 也拆出位置。
    let parsed = args(&[
        "-g",
        "/no/such/a.rs:10-20",
        "/no/such/b.rs#L10-L20",
        "/no/such/c.ts(3,15)",
    ]);
    let ranged = |path: &str| Target {
        path: PathBuf::from(path),
        pos: lines(10, 20),
    };
    assert_eq!(
        parsed.unwrap().targets,
        [
            ranged("/no/such/a.rs"),
            ranged("/no/such/b.rs"),
            at("/no/such/c.ts", Some(2), Some(14)),
        ]
    );
}

#[test]
fn add_requires_existing_local_directories() {
    for flag in ["-a", "--add"] {
        let parsed = args(&[flag, ".", ".."]).unwrap();
        assert!(parsed.add);
        assert_eq!(parsed.targets, [at(".", None, None), at("..", None, None)]);
        assert!(check_inputs(&parsed).is_ok());
    }
    for argv in [
        &["-a"][..],
        &["-a", "-w", "."],
        &["-a", "-"],
        &["-a", "-d", "a", "b"],
        &["-a", "-m", "a", "b", "c", "d"],
    ] {
        assert!(args(argv).is_err(), "{argv:?}");
    }
    for path in [
        "Cargo.toml",
        "missing-folder-for-add",
        "ssh://box/work",
        ".:12",
    ] {
        let parsed = args(&["-a", path]).unwrap();
        assert!(check_inputs(&parsed).is_err(), "{path:?}");
    }
    assert!(!args(&["--", "--add"]).unwrap().add);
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

/// `-m`、`--merge` 之后的四个参数依次是当前、对方、共同祖先和结果（不拆出行号，不当作选项）；
/// 结果文件同时作为目标打开。不足四个文件时说明原因，不能与 `ssh://` 参数一起使用。
#[test]
fn merges_take_four_files_and_open_the_result() {
    let parsed = args(&["-w", "-m", "l.rs", "-r.rs", "b.rs", "out.rs:3"]).unwrap();
    let merge = Merge {
        ours: PathBuf::from("l.rs"),
        theirs: PathBuf::from("-r.rs"),
        base: PathBuf::from("b.rs"),
        result: PathBuf::from("out.rs:3"),
    };
    assert_eq!(parsed.merges, [merge]);
    assert_eq!(parsed.targets, [at("out.rs:3", None, None)]);
    for list in [&["-m", "a", "b", "c"][..], &["--merge"]] {
        assert!(args(list).unwrap_err().contains("--merge"), "{list:?}");
    }
    let mixed = args(&["ssh://host/srv/a.rs", "-m", "a", "b", "c", "d"]).unwrap_err();
    assert!(mixed.contains("ssh://"), "{mixed}");
}

/// 要比较的文件、要合并的三个版本都存在且是文件时才通过检查，合并的结果可以不存在；目录和不存在
/// 的路径说明原因。
#[test]
fn diff_and_merge_inputs_must_name_existing_files() {
    let dir = std::env::temp_dir().join(format!("winc-cli-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(&file, "a").unwrap();
    let check = |right: &std::path::Path| {
        let diffs = vec![Diff {
            left: file.clone(),
            right: right.to_path_buf(),
        }];
        check_inputs(&Args {
            diffs,
            ..Args::default()
        })
    };
    let merge = |base: &std::path::Path| {
        let merges = vec![Merge {
            ours: file.clone(),
            theirs: file.clone(),
            base: base.to_path_buf(),
            result: dir.join("missing-result.txt"),
        }];
        check_inputs(&Args {
            merges,
            ..Args::default()
        })
    };
    assert_eq!((check(&file), merge(&file)), (Ok(()), Ok(())));
    for bad in [dir.clone(), dir.join("missing.txt")] {
        for error in [check(&bad).unwrap_err(), merge(&bad).unwrap_err()] {
            assert!(error.contains(&*bad.to_string_lossy()), "{error}");
        }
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
    assert_eq!(parsed.targets[0].pos, position(Some(2), Some(1)));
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
    // 路径末尾没有位置时，片段可以是行号锚点。
    let anchored = link(&format!("{url}/a.rs#L10-L20")).unwrap();
    assert_eq!(anchored.pos, lines(10, 20));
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
    let at = |path: &str, line, col| Target {
        path: winc_backend::virtual_path(&host, path.as_bytes()),
        pos: position(line, col),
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
    // 带范围的位置写回参数时用行号锚点，起点的列号不会被读成同一行内的结束列。
    let ranged = Target {
        pos: Some(TargetPos {
            col: Some(5),
            ..lines(10, 20).unwrap()
        }),
        ..file.clone()
    };
    for target in [&folder, &file, &ranged] {
        let again = parse([argument(target)]).unwrap();
        assert_eq!(again.targets, std::slice::from_ref(target));
    }

    // IPv6 地址。
    let scoped = winc_backend::Target::new("me@[fe80::1%eth0]:2222").unwrap();
    let parsed = args(&["ssh://me@[fe80::1%25eth0]:2222/srv/app/a.rs:3"]).unwrap();
    assert_eq!(
        parsed.targets[0].path,
        winc_backend::virtual_path(&scoped, b"/srv/app/a.rs")
    );
    assert_eq!(parsed.targets[0].pos, position(Some(2), None));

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
