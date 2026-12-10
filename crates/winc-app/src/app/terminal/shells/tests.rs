//! `shells` 的测试：Unix 和 Windows 上列出哪些 shell、顺序，WSL 列表的解析，程序名的取法。

use super::*;

fn names(shells: &[ShellChoice]) -> Vec<&str> {
    shells.iter().map(|shell| shell.name.as_str()).collect()
}

#[test]
fn unix_lists_what_exists_with_the_default_first() {
    let list = "# 注释\n/bin/bash\n/bin/csh\n/bin/sh\n/bin/zsh\n/usr/bin/bash\n";
    let exists = |path: &str| ["/bin/bash", "/bin/zsh", "/usr/bin/bash"].contains(&path);

    let shells = unix_shells(list, Some("/bin/bash"), exists);
    assert_eq!(names(&shells), ["bash", "zsh"]);
    assert_eq!(shells[0].command, "/bin/bash");

    // 没有默认 shell 时按固定顺序；同名只留第一个。
    let shells = unix_shells(list, None, exists);
    assert_eq!(names(&shells), ["zsh", "bash"]);
    assert_eq!(shells[1].command, "/bin/bash");
}

#[test]
fn git_bash_is_found_from_the_path_the_registry_or_the_default_folders() {
    let vars = |key: &str| match key {
        "ProgramFiles" => Some(r"C:\Program Files".to_owned()),
        "LocalAppData" => Some(r"C:\Users\me\AppData\Local".to_owned()),
        _ => None,
    };
    let path = [r"C:\Windows".to_owned(), r"D:\Tools\Git\cmd\".to_owned()];
    // 注册表中登记的安装：第一个已被移走，第二个还在。
    let installed = || [r"E:\Old Git".to_owned(), r"E:\Git".to_owned()];
    // `PATH` 中 `cmd` 目录里的 git.exe 指向安装目录，优先于登记的和默认的目录。
    let files = [
        r"D:\Tools\Git\cmd\git.exe",
        r"D:\Tools\Git\bin\bash.exe",
        r"E:\Git\bin\bash.exe",
        r"C:\Program Files\Git\bin\bash.exe",
    ];
    let exists = |path: &str| files.contains(&path);
    let found = git_bash(&path, vars, installed(), exists);
    assert_eq!(found.as_deref(), Some(r"D:\Tools\Git\bin\bash.exe"));
    // `PATH` 中没有 Git 时查找登记的目录，跳过已被移走的那个，优先于默认目录。
    let found = git_bash(&[], vars, installed(), exists);
    assert_eq!(found.as_deref(), Some(r"E:\Git\bin\bash.exe"));
    // 都没有时查找默认目录：全局安装、当前用户安装。
    let files = [r"C:\Users\me\AppData\Local\Programs\Git\bin\bash.exe"];
    let exists = |path: &str| files.contains(&path);
    let found = git_bash(&path, vars, installed(), exists);
    assert_eq!(found.as_deref(), Some(files[0]));
    assert_eq!(git_bash(&path, vars, installed(), |_: &str| false), None);
}

#[test]
fn commands_split_on_whitespace_outside_double_quotes() {
    let words = command_words(r#""C:\Program Files\Git\bin\bash.exe" --login  -i"#);
    assert_eq!(
        words,
        [r"C:\Program Files\Git\bin\bash.exe", "--login", "-i"]
    );
    assert_eq!(command_words(r#"sh -c "" x"#), ["sh", "-c", "", "x"]);
    assert_eq!(command_words(r#"a"b c"d"#), ["ab cd"]);
    assert!(command_words("   ").is_empty());
}

#[test]
fn remote_shells_come_from_what_the_host_reports() {
    let output = "motd line\nwinc-login:/usr/bin/fish\nwinc-shell:/usr/bin/fish\n\
                  winc-shell:/bin/bash\nwinc-shell:/bin/sh\nwinc-shell:/usr/local/bin/zsh\n";
    let shells = remote_shells(output);
    // 登录 shell 排在最前，其余按固定顺序；`sh` 不列出。
    assert_eq!(names(&shells), ["fish", "zsh", "bash"]);
    assert_eq!(shells[0].command, "/usr/bin/fish");
    assert_eq!(
        program_path(&shells[1].command).as_deref(),
        Some("/usr/local/bin/zsh")
    );
    // 什么也没有报告（连接失败、超时）时为空，菜单不显示。
    assert!(remote_shells("").is_empty());
    assert!(remote_candidates().contains(&"/usr/local/bin/fish".to_owned()));
}

/// 检测脚本在本机的 `sh` 上运行：输出能整理出至少一个 shell，登录 shell 排在最前。
#[cfg(unix)]
#[test]
fn the_remote_detection_script_runs_under_a_plain_sh() {
    let output = std::process::Command::new("sh")
        .arg("-c")
        .arg(REMOTE_DETECT)
        .arg("winc")
        .args(remote_candidates())
        .env("SHELL", "/bin/sh")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("winc-login:/bin/sh\n"), "{text}");
    let shells = remote_shells(&text);
    assert_eq!(shells.first().map(|shell| shell.name.as_str()), Some("sh"));
    assert!(shells.iter().all(|shell| shell.command.starts_with('/')));
}

#[test]
fn msys2_shells_start_as_login_shells_in_ucrt64() {
    let vars = |key: &str| match key {
        "SystemDrive" => Some("C:".to_owned()),
        "UserProfile" => Some(r"C:\Users\me".to_owned()),
        _ => None,
    };
    // 装了 bash 和 fish：各列一项。
    let files = [
        r"C:\msys64\usr\bin\env.exe",
        r"C:\msys64\usr\bin\bash.exe",
        r"C:\msys64\usr\bin\fish.exe",
    ];
    let shells = msys2_shells(vars, |path: &str| files.contains(&path));
    assert_eq!(names(&shells), ["MSYS2", "MSYS2 fish"]);
    assert_eq!(
        shells[0].command,
        r"C:\msys64\usr\bin\env.exe MSYSTEM=UCRT64 CHERE_INVOKING=1 /usr/bin/bash --login -i"
    );
    // 列在 Git Bash 之后、WSL 之前。
    let all = windows_shells(
        |_: &str| false,
        Some(r"C:\Git\bin\bash.exe"),
        shells,
        &["My Distro".to_owned()],
    );
    assert_eq!(
        names(&all),
        ["Git Bash", "MSYS2", "MSYS2 fish", "My Distro (WSL)"]
    );
    assert_eq!(all[3].command, "wsl.exe -d \"My Distro\"");
    // 路径有空白时加引号。
    let files = [r"C:\Users\me\scoop\apps\msys2\current\usr\bin\env.exe"];
    assert!(msys2_shells(vars, |path: &str| files.contains(&path)).is_empty());
    let spaced = |key: &str| (key == "UserProfile").then(|| r"C:\Users\my name".to_owned());
    let files = [
        r"C:\Users\my name\scoop\apps\msys2\current\usr\bin\env.exe",
        r"C:\Users\my name\scoop\apps\msys2\current\usr\bin\bash.exe",
    ];
    let shells = msys2_shells(spaced, |path: &str| files.contains(&path));
    assert!(shells[0].command.starts_with('"'), "{}", shells[0].command);
    // 没装：不列。
    assert!(msys2_shells(vars, |_: &str| false).is_empty());
}
