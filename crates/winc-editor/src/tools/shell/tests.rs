//! 在 `PATH` 中查找程序的测试：只考虑绝对路径的目录、Windows 上按 `PATHEXT` 补扩展名。

use super::*;
#[cfg(unix)]
use crate::test_util::scratch;
#[cfg(unix)]
use crate::tools::format::tests::fake_tool;

/// 验证 `PATH` 中相对路径的目录被忽略：其含义随当前目录而变，可能指向项目自带的同名程序。
/// 查找与清单给出相同的结果。
#[cfg(unix)] // 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn relative_path_directories_are_ignored() {
    let root = scratch("relative-path");
    let bin = root.join("bin");
    let tool = fake_tool(&bin, "prettier", "cat");
    // 从当前目录出发、指向同一目录的相对路径。
    let cwd = std::env::current_dir().unwrap();
    let up = "../".repeat(cwd.components().count() - 1);
    let relative = Path::new(&up).join(bin.strip_prefix("/").unwrap());
    assert!(relative.join("prettier").is_file());
    let cases = [
        (std::env::join_paths([&relative]).unwrap(), None),
        (std::env::join_paths([&relative, &bin]).unwrap(), Some(tool)),
    ];
    for (path, expected) in cases {
        assert_eq!(find_in_path("prettier", Some(&path)), expected, "{path:?}");
        let shell = Shell::with_vars(vec![("PATH".into(), path.clone())]);
        assert_eq!(shell.peek("prettier"), Some(expected.clone()), "{path:?}");
        assert_eq!(shell.find("prettier"), expected, "{path:?}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn windows_finds_the_path_variable_whatever_its_case() {
    let vars: Vars = vec![
        ("Other".into(), "x".into()),
        ("Path".into(), "C:\\Git\\cmd".into()),
    ];
    assert_eq!(path_value(&vars, true), Some(OsStr::new("C:\\Git\\cmd")));
    assert_eq!(path_value(&vars, false), None);
}

#[test]
fn windows_programs_are_looked_up_with_their_extensions() {
    assert_eq!(
        windows_names("prettier", ".COM;.EXE;.BAT;.CMD;.VBS"),
        [
            "prettier.com",
            "prettier.exe",
            "prettier.bat",
            "prettier.cmd",
            "prettier.vbs"
        ]
    );
    assert_eq!(windows_names("x", ";;EXE;.Cmd"), ["x.cmd"]);
    // 其他系统上就是程序名本身。
    if cfg!(not(windows)) {
        assert_eq!(file_names("prettier", None), ["prettier"]);
    }
}

/// 验证语言服务器命令复用格式化工具的环境，且自定义命令优先。
#[cfg(unix)]
#[test]
fn lsp_commands_use_formatter_environment_and_override_arguments() {
    let root = scratch("lsp-command");
    let bin = root.join("bin");
    let pyright = fake_tool(&bin, "pyright-langserver", "cat");
    let preferred = fake_tool(&bin, "basedpyright-langserver", "cat");
    let custom = fake_tool(&root.join("custom tools"), "server", "cat");
    let shell = Shell::with_vars(vec![
        ("PATH".into(), std::env::join_paths([bin]).unwrap()),
        ("WINC_LSP_TEST".into(), "value".into()),
    ]);
    let command = shell.lsp_command("python", &root, None).unwrap();
    assert_eq!(command.get_program(), preferred);
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["--stdio"]);
    // 此前启动失败的程序排在其他候选之后；没有别的候选时仍选它，失败的原因才看得到。
    let skipping = |failed: &[PathBuf]| {
        let command = shell.lsp_command_skipping("python", &root, None, failed);
        command.unwrap().get_program().to_owned()
    };
    assert_eq!(skipping(std::slice::from_ref(&preferred)), pyright);
    assert_eq!(skipping(&[preferred.clone(), pyright.clone()]), preferred);
    std::fs::remove_file(preferred).unwrap();
    assert_eq!(
        shell
            .lsp_command("python", &root, None)
            .unwrap()
            .get_program(),
        pyright
    );

    let configured = format!(r#""{}" "--flag value""#, custom.display());
    let command = shell
        .lsp_command("python", &root, Some(&configured))
        .unwrap();
    assert_eq!(command.get_program(), custom);
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["--flag value"]);
    assert!(
        command
            .get_envs()
            .any(|(name, value)| name == "WINC_LSP_TEST" && value == Some(OsStr::new("value")))
    );
    // 相对路径不按项目根目录解析：否则会运行各个项目自带的同名程序。
    assert_eq!(
        shell
            .lsp_command("python", &root, Some(r#""custom tools/server""#))
            .unwrap_err()
            .to_string(),
        winc_i18n::t!("lsp-command-relative")
    );
    // 拆分命令的错误说明前写明出错的是语言服务器命令。
    let invalid = shell.lsp_command("python", &root, Some("'")).unwrap_err();
    assert_eq!(invalid.kind(), ErrorKind::InvalidInput);
    let error = crate::tools::format::command::split("'", None).unwrap_err();
    assert_eq!(
        invalid.to_string(),
        winc_i18n::t!("lsp-command-invalid", error = error.as_str())
    );
    let missing = shell
        .lsp_command("python", &root, Some("/winc-missing/server"))
        .unwrap_err();
    assert_eq!(missing.kind(), ErrorKind::NotFound);
    assert_eq!(
        missing.to_string(),
        winc_i18n::t!("lsp-command-not-found", command = "/winc-missing/server")
    );
    // 错误说明直接显示在界面上，按界面语言写出。
    assert_eq!(
        shell
            .lsp_command("lua", &root, None)
            .unwrap_err()
            .to_string(),
        winc_i18n::t!("lsp-missing")
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// 验证设置页的检查与启动时选中同一个服务器：版本参数以 0 退出时记下版本，以非零状态退出时
/// 记下错误输出的第一行，自定义命令只检查程序是否存在。
#[cfg(unix)]
#[test]
fn lsp_checks_run_the_version_query_of_the_chosen_server() {
    let root = scratch("lsp-check");
    let bin = root.join("bin");
    let tools = std::env::join_paths([bin.clone(), "/usr/bin".into(), "/bin".into()]).unwrap();
    let shell = Shell::with_vars(vec![("PATH".into(), tools)]);
    // 模拟未安装组件的 rustup 代理：程序存在，查询版本时报错退出。
    let proxy = "echo; echo \"error: Unknown binary 'rust-analyzer'\" >&2; exit 1";
    let analyzer = fake_tool(&bin, "rust-analyzer", proxy);
    let check = shell.check_lsp("rust", &root, None);
    assert_eq!(check.program, Ok(analyzer.clone()));
    assert_eq!(
        check.server.map(|server| server.name),
        Some("rust-analyzer")
    );
    assert_eq!(
        check.version,
        VersionCheck::Failed("error: Unknown binary 'rust-analyzer'".into())
    );
    let command = shell.lsp_command("rust", &root, None).unwrap();
    assert_eq!(command.get_program(), analyzer);

    fake_tool(
        &bin,
        "gopls",
        "[ \"$1\" = version ] && echo 'golang.org/x/tools/gopls v0.16.2'",
    );
    let check = shell.check_lsp("go", &root, None);
    let version = Some("golang.org/x/tools/gopls v0.16.2".to_owned());
    assert_eq!(check.version, VersionCheck::Passed(version.clone()));
    // 选用内置服务器写入的命令同样查询版本；其他命令不知道安全的参数，只检查程序是否存在。
    assert_eq!(
        shell.check_lsp("go", &root, Some("gopls")).version,
        VersionCheck::Passed(version)
    );
    let custom = shell.check_lsp("go", &root, Some("gopls -remote=auto"));
    assert_eq!(
        (custom.server, custom.version),
        (None, VersionCheck::Skipped)
    );

    // 没有版本参数的服务器只检查是否存在；找不到程序时写明原因。
    fake_tool(&bin, "pyright-langserver", "exit 1");
    let check = shell.check_lsp("python", &root, None);
    assert_eq!(
        check.server.map(|server| server.name),
        Some("pyright-langserver")
    );
    assert_eq!(check.version, VersionCheck::Skipped);
    let missing = shell.check_lsp("lua", &root, None);
    assert_eq!(
        missing.program,
        Err(winc_i18n::t!("lsp-missing").to_owned())
    );
    let relative = shell.check_lsp("lua", &root, Some("tools/server"));
    assert_eq!(
        relative.program,
        Err(winc_i18n::t!("lsp-command-relative").to_owned())
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// 验证设置页提交命令前的检查只看写法：相对路径、空命令和无法拆分的命令被拒绝。
#[test]
fn lsp_command_validation_only_reads_the_text() {
    // Windows 上没有盘符的路径不是绝对路径。
    let absolute = if cfg!(windows) {
        "C:/opt/server"
    } else {
        "/opt/server"
    };
    assert_eq!(
        validate_lsp_command(&format!("{absolute} --stdio"), Path::new("/")),
        Ok(())
    );
    assert_eq!(
        validate_lsp_command("winc-missing-server", Path::new("/")),
        Ok(())
    );
    assert_eq!(
        validate_lsp_command("tools/server", Path::new("/")),
        Err(winc_i18n::t!("lsp-command-relative").to_owned())
    );
    assert_eq!(
        validate_lsp_command("\"\"", Path::new("/")),
        Err(winc_i18n::t!("lsp-command-empty").to_owned())
    );
    assert!(validate_lsp_command("'", Path::new("/")).is_err());
    // 远端主机按那里的写法判断，与本机的路径规则无关。
    let target = winc_backend::Target::new("host").unwrap();
    let remote = winc_backend::virtual_path(&target, b"/work");
    for (command, valid) in [
        ("/opt/server serve", true),
        ("~/bin/server", true),
        ("a/b", false),
    ] {
        let result = validate_lsp_command(command, &remote);
        assert_eq!(result.is_ok(), valid, "{command}");
    }
}

/// 验证 Windows 上带盘符前缀的命令名按路径处理：`C:server` 相对于该盘的当前目录，不在 `PATH`
/// 中查找。
#[test]
fn drive_relative_names_are_paths_on_windows() {
    for name in [
        "C:server",
        r"C:\tools\server.exe",
        r"tools\server",
        "tools/server",
    ] {
        assert!(names_a_path(name, true), "{name}");
    }
    for name in ["server", "C:server", r"tools\server"] {
        assert!(!names_a_path(name, false), "{name}");
    }
    assert!(names_a_path("tools/server", false));
}

/// 验证 Windows 上带盘符的相对命令不被接受。
#[cfg(windows)]
#[test]
fn drive_relative_lsp_commands_are_rejected() {
    let root = std::env::temp_dir();
    let error = Shell::with_vars(Vec::new())
        .lsp_command("python", &root, Some("C:server"))
        .unwrap_err();
    assert_eq!(error.to_string(), winc_i18n::t!("lsp-command-relative"));
}

/// 自动选择 TypeScript 的服务器：typescript-language-server 能找到 `tsserver.js` 时仍使用它；
/// 找不到（TypeScript 7）时改用项目的 `tsc`；也没有时说明原因。
#[cfg(unix)]
#[test]
fn typescript_7_replaces_a_server_that_cannot_find_tsserver() {
    use std::io::ErrorKind;

    let root = scratch("lsp-typescript");
    let package = |dir: &Path, tsserver: bool| {
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        std::fs::write(dir.join("package.json"), "{}").unwrap();
        if tsserver {
            std::fs::write(dir.join("lib/tsserver.js"), "").unwrap();
        }
    };
    // 全局安装：`bin` 中的程序链接到包内，包的旁边没有 TypeScript。
    let package_dir = root.join("global/lib/node_modules/typescript-language-server");
    package(&package_dir, false);
    let cli = fake_tool(&package_dir.join("lib"), "cli.mjs", "cat");
    let bin = root.join("global/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let server = bin.join("typescript-language-server");
    std::os::unix::fs::symlink(cli, &server).unwrap();
    let shell = Shell::with_vars(vec![("PATH".into(), bin.into())]);
    let pick = |project: &str| shell.lsp_command("typescript", &root.join(project), None);

    package(&root.join("old/node_modules/typescript"), true);
    let command = pick("old").unwrap();
    assert_eq!(command.get_program(), server);
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["--stdio"]);

    let new = root.join("new/node_modules");
    package(&new.join("typescript"), false);
    let tsc = fake_tool(&new.join(".bin"), "tsc", "cat");
    let command = pick("new").unwrap();
    assert_eq!(command.get_program(), tsc);
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["--lsp", "--stdio"]);

    std::fs::create_dir_all(root.join("none")).unwrap();
    let error = pick("none").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(
        error.to_string(),
        winc_i18n::t!("lsp-typescript-no-tsserver")
    );
    std::fs::remove_dir_all(root).unwrap();
}
