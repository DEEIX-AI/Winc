//! `run` 的测试：覆盖 shell 的判断、引号规则和启动参数。

use super::*;

fn config() -> RunConfig {
    RunConfig {
        name: "api".into(),
        command: "cargo run".into(),
        args: vec!["--release".into(), "a b".into(), "it's".into()],
        cwd: Some("crates/api".into()),
        env: vec![("RUST_LOG".into(), "debug info".into())],
    }
}

fn texts(args: &[Vec<u8>]) -> Vec<String> {
    let args = args.iter().map(|arg| String::from_utf8_lossy(arg));
    args.map(|arg| arg.into_owned()).collect()
}

/// 按程序名判断 shell，路径和 `.exe` 后缀不影响结果。
#[test]
fn shells_are_told_apart_by_name() {
    for (program, kind) in [
        ("/bin/zsh", ShellKind::Posix),
        ("/usr/bin/bash", ShellKind::Posix),
        ("fish", ShellKind::Fish),
        ("nu.exe", ShellKind::Nu),
        ("pwsh", ShellKind::PowerShell),
        (r"C:\Windows\System32\PowerShell.exe", ShellKind::PowerShell),
        ("cmd.exe", ShellKind::Cmd),
        ("wsl.exe", ShellKind::Wsl),
    ] {
        assert_eq!(shell_kind(program.as_bytes()), kind, "{program}");
    }
}

/// 各 shell 的引号规则：普通参数不加引号，其他的按原样传给程序。
#[test]
fn arguments_are_quoted_for_the_shell() {
    assert_eq!(quote("--port=80", ShellKind::Posix), "--port=80");
    assert_eq!(quote("", ShellKind::Posix), "''");
    assert_eq!(quote("it's", ShellKind::Posix), r"'it'\''s'");
    assert_eq!(quote("$HOME", ShellKind::Wsl), "'$HOME'");
    assert_eq!(quote("it's", ShellKind::PowerShell), "'it''s'");
    assert_eq!(quote("a \"b\"", ShellKind::Cmd), "\"a \"\"b\"\"\"");
    assert_eq!(quote(r"it's a\b", ShellKind::Fish), r"'it\'s a\\b'");
    assert_eq!(quote(r#"it's "a\b""#, ShellKind::Nu), r#""it's \"a\\b\"""#);
}

/// 文件名、选区和输入中的特殊字符不能结束引号或改变参数的个数。
#[test]
fn hostile_arguments_stay_one_argument_in_each_shell() {
    let powershell = |arg| quote(arg, ShellKind::PowerShell);
    assert_eq!(powershell("notes’$(calc)’.md"), "'notes’’$(calc)’’.md'");
    assert_eq!(powershell("‘$(calc)‛"), "'‘‘$(calc)‛‛'");
    for word in ["a,--output=x.md", "@name", "--%", "-x"] {
        assert_eq!(powershell(word), format!("'{word}'"));
    }
    let cmd = |arg| quote(arg, ShellKind::Cmd);
    assert_eq!(cmd(r"C:\"), r#""C:\\""#);
    assert_eq!(cmd(r"C:\out dir\"), r#""C:\out dir\\""#);
    assert_eq!(cmd(r#"a\"b"#), r#""a\\""b""#);
    assert_eq!(cmd(r"a\b"), r#""a\b""#);
    for kind in [ShellKind::Posix, ShellKind::Wsl, ShellKind::Fish] {
        assert_eq!(quote("=foo.txt", kind), "'=foo.txt'");
    }
    assert_eq!(quote(r"\'(id)#.md", ShellKind::Fish), r"'\\\'(id)#.md'");
}

/// WSL 中插件的命令行经环境变量交给 `/bin/sh`，登录 shell 只解释固定的一行。后台运行时命令行
/// 守着标准输入，本机一端不在时结束。
#[test]
fn wsl_plugin_lines_reach_the_login_shell_only_through_the_environment() {
    let hostile = RunConfig {
        command: "tool".into(),
        args: vec![r"\'(id)#.md".into()],
        cwd: None,
        env: vec![("A".into(), "1".into())],
        ..config()
    };
    let root = Path::new(r"\\wsl.localhost\Ubuntu\home\me\project");
    let (launch, _) = run_launch_mode(&hostile, root, None, true, Vec::new(), false, true);
    let args = texts(&launch.args);
    let tool = format!("tool {}", quote(r"\'(id)#.md", ShellKind::Posix));
    let line = format!("{}={}", plugin::RUN_LINE, plugin::watched_line(&tool));
    assert_eq!(args[args.len() - 3..], [plugin::LOGIN_RUN, "A=1", &line]);
}

/// 横幅中的控制字符换成空格：运行配置来自项目文件，不能借此向终端写入控制序列。
#[test]
fn the_banner_replaces_control_characters() {
    let config = RunConfig {
        command: "run\x1b[2J\nmore".into(),
        args: Vec::new(),
        cwd: Some("out\x07".into()),
        ..config()
    };
    assert_eq!(
        String::from_utf8(banner(&config, ShellKind::Posix)).unwrap(),
        "\x1b]133;A\x07\x1b]133;B\x07\x1b[2m▶ run [2J more  (out )\x1b[0m\r\n\x1b]133;C\x07"
    );
}

/// Unix 上由默认 shell 以交互方式执行命令行，相对目录基于打开的目录，环境变量覆盖继承的同名变量。
#[test]
fn posix_runs_the_line_in_the_default_shell() {
    let env = vec![
        (b"RUST_LOG".to_vec(), b"old".to_vec()),
        (b"HOME".to_vec(), b"/h".to_vec()),
    ];
    let (launch, env) = run_launch(&config(), Path::new("/p"), None, false, env);
    assert_eq!(launch.program, None);
    assert!(launch.login);
    assert_eq!(
        launch.cwd,
        os_bytes(Path::new("/p").join("crates/api").as_os_str())
    );
    assert_eq!(
        texts(&launch.args),
        ["-i", "-c", r"cargo run --release 'a b' 'it'\''s'"]
    );
    assert_eq!(
        env,
        [
            (b"HOME".to_vec(), b"/h".to_vec()),
            (b"RUST_LOG".to_vec(), b"debug info".to_vec()),
        ]
    );
}

/// 没有写目录时在打开的目录运行；配置的 shell 带自己的参数时保留在前面。
#[test]
fn configured_shells_keep_their_arguments() {
    let plain = RunConfig {
        cwd: None,
        args: Vec::new(),
        env: Vec::new(),
        ..config()
    };
    let shell = Some("/bin/bash --norc");
    let (launch, _) = run_launch(&plain, Path::new("/p"), shell, false, Vec::new());
    assert_eq!(launch.program.as_deref(), Some(&b"/bin/bash"[..]));
    assert_eq!(launch.cwd, b"/p");
    assert_eq!(texts(&launch.args), ["--norc", "-i", "-c", "cargo run"]);
}

/// Windows 上默认用 PowerShell，环境变量名不区分大小写。
#[test]
fn windows_uses_powershell_and_ignores_variable_case() {
    let env = vec![(b"rust_log".to_vec(), b"old".to_vec())];
    let root = Path::new(r"C:\p");
    let (launch, env) = run_launch(&config(), root, None, true, env);
    assert_eq!(launch.program, None);
    assert_eq!(
        texts(&launch.args),
        ["-NoLogo", "-Command", "cargo run '--release' 'a b' 'it''s'"]
    );
    assert_eq!(env, [(b"RUST_LOG".to_vec(), b"debug info".to_vec())]);
}

/// WSL 在发行版内设置环境变量，Windows 一侧的环境保持原样。
#[test]
fn wsl_sets_variables_inside_the_distribution() {
    let plain = RunConfig {
        args: Vec::new(),
        cwd: None,
        ..config()
    };
    let (launch, env) = run_launch(&plain, Path::new("/p"), Some("wsl.exe"), true, Vec::new());
    assert!(env.is_empty());
    assert_eq!(
        texts(&launch.args),
        [
            "--exec",
            "sh",
            "-c",
            r#"command=$1; shift; exec env -- "$@" "${SHELL:-/bin/sh}" -lic "$command""#,
            "sh",
            "cargo run",
            "RUST_LOG=debug info",
        ]
    );
}

/// 默认 shell 是本机的命令：项目在 WSL 发行版中时，配置的命令仍在发行版内运行。
#[test]
fn a_project_in_a_wsl_distro_runs_inside_it_despite_the_default_shell() {
    let config = RunConfig {
        name: "test".into(),
        command: "cargo".into(),
        args: vec!["test".into()],
        cwd: None,
        env: Vec::new(),
    };
    let root = Path::new(r"\\wsl.localhost\Ubuntu\home\me\project");
    let (launch, _) = run_launch(&config, root, Some("pwsh.exe"), true, Vec::new());
    assert_eq!(launch.program.as_deref(), Some(&b"wsl.exe"[..]));
    // 本机的项目按设置的 shell 运行。
    let local = Path::new(r"C:\code\project");
    let (launch, _) = run_launch(&config, local, Some("pwsh.exe"), true, Vec::new());
    assert_eq!(launch.program.as_deref(), Some(&b"pwsh.exe"[..]));
}

/// 脚本的运行方式：Windows 上按扩展名交给命令提示符、PowerShell 或 Python，写法随执行这一行的
/// shell 而定；其他系统上直接执行带 `#!` 的可执行文件，或按扩展名交给 Python、对应的 shell。
#[test]
fn scripts_run_with_the_program_for_their_kind() {
    use script::{Python, script_config};

    let root = Path::new("/code/project");
    let command = |name: &str, kind, system| {
        let python = || Python::Command("uv run python");
        let config = script_config(&root.join(name), root, kind, system, python);
        config.map(|config| config.command)
    };
    let powershell = "powershell -NoLogo -ExecutionPolicy Bypass -File";
    for (name, kind, expected) in [
        ("build.bat", ShellKind::PowerShell, Some("cmd /C")),
        ("build.CMD", ShellKind::Cmd, Some("call")),
        ("build.cmd", ShellKind::Posix, Some("cmd //C")),
        ("setup.ps1", ShellKind::Cmd, Some(powershell)),
        ("tool.PY", ShellKind::PowerShell, Some("uv run python")),
        ("build.bat", ShellKind::Wsl, None),
        ("tool.py", ShellKind::Wsl, None),
        ("build.sh", ShellKind::PowerShell, None),
        ("notes.txt", ShellKind::PowerShell, None),
    ] {
        let found = command(name, kind, (true, false));
        assert_eq!(found.as_deref(), expected, "{name}");
    }
    for (name, expected) in [
        ("build.sh", Some("sh")),
        ("build.bash", Some("bash")),
        ("build.zsh", Some("zsh")),
        ("build.fish", Some("fish")),
        ("build.bat", None),
        ("tool.py", Some("uv run python")),
        ("Makefile", None),
    ] {
        let found = command(name, ShellKind::Posix, (false, false));
        assert_eq!(found.as_deref(), expected, "{name}");
    }
    // 带 `#!` 的可执行文件直接执行，不看扩展名：例如 `uv run --script` 的 Python 脚本。
    for name in ["tool.py", "deploy", "build.sh"] {
        let direct = command(name, ShellKind::Posix, (false, true));
        assert_eq!(direct.as_deref(), Some("exec"), "{name}");
    }
}

/// 脚本的配置以文件名命名，路径作为参数按 shell 的规则加引号，工作目录是脚本所在的目录。
#[test]
fn a_script_runs_in_its_own_folder_under_its_file_name() {
    use script::script_config;

    let root = Path::new("/code/my project");
    let config = |path: &str| {
        let system = (false, false);
        script_config(
            Path::new(path),
            root,
            ShellKind::Posix,
            system,
            || unreachable!(),
        )
        .unwrap()
    };
    let nested = config("/code/my project/tools/ci/build.sh");
    assert_eq!(nested.name, "build.sh");
    assert_eq!(nested.cwd.as_deref(), Some("tools/ci"));
    assert_eq!(nested.args, ["/code/my project/tools/ci/build.sh"]);
    assert!(nested.env.is_empty());
    // 就在打开的目录里：工作目录是打开的目录；在它之外：写绝对路径。
    assert_eq!(config("/code/my project/build.sh").cwd, None);
    assert_eq!(config("/tmp/x/build.sh").cwd.as_deref(), Some("/tmp/x"));

    let (launch, _) = run_launch(&nested, root, Some("/bin/zsh"), false, Vec::new());
    let line = "sh '/code/my project/tools/ci/build.sh'";
    assert_eq!(texts(&launch.args), ["-i", "-c", line]);
}

/// 名字写成绝对路径、上级目录的配置，许可的键仍在配置文件的路径下面，不会是别的目录的键。
#[test]
fn approval_keys_stay_below_the_run_configs_file() {
    let root = Path::new(if cfg!(windows) { "C:\\work" } else { "/work" });
    let file = run_configs_path(root);
    assert_eq!(trust_key(root, &config()), file.join("api"));
    for name in ["/work", "/", "C:\\work", "../../.."] {
        let key = trust_key(
            root,
            &RunConfig {
                name: name.into(),
                ..config()
            },
        );
        assert!(key.starts_with(&file), "{name}: {}", key.display());
        assert_ne!(key, root);
    }
}

/// 虚拟环境中的解释器写成相对于脚本所在目录的路径，只由 `.`、`..` 和固定的目录名组成，含空格的
/// 目录也不需要加引号；Windows 上在 `Scripts` 下，分隔符随执行这一行的 shell 而定。选择的解释器
/// 写成绝对路径，按 shell 加引号，PowerShell 中带引号的路径前加 `&`。
#[test]
fn virtual_environments_run_relative_to_the_script() {
    use script::{Python, script_config};

    let root = Path::new("/code/my project");
    let command = |python, kind, windows| {
        let path = root.join("run.py");
        let config = script_config(&path, root, kind, (windows, false), || python);
        config.unwrap().command
    };
    for (python, kind, windows, expected) in [
        (
            Python::Venv(".venv", 0),
            ShellKind::Posix,
            false,
            "./.venv/bin/python",
        ),
        (
            Python::Venv("venv", 2),
            ShellKind::Posix,
            false,
            "../../venv/bin/python",
        ),
        (
            Python::Venv(".venv", 1),
            ShellKind::Cmd,
            true,
            r"..\.venv\Scripts\python.exe",
        ),
        (
            Python::Venv(".venv", 0),
            ShellKind::PowerShell,
            true,
            r".\.venv\Scripts\python.exe",
        ),
        (
            Python::Venv(".venv", 1),
            ShellKind::Posix,
            true,
            "../.venv/Scripts/python.exe",
        ),
        (
            Python::Command("python3"),
            ShellKind::Posix,
            false,
            "python3",
        ),
        (
            Python::Chosen("/opt/py/bin/python3.12".into()),
            ShellKind::Posix,
            false,
            "/opt/py/bin/python3.12",
        ),
        (
            Python::Chosen("/opt/my env/bin/python".into()),
            ShellKind::Posix,
            false,
            "'/opt/my env/bin/python'",
        ),
        (
            Python::Chosen(r"C:\Py 3\python.exe".into()),
            ShellKind::PowerShell,
            true,
            r"& 'C:\Py 3\python.exe'",
        ),
        (
            Python::Chosen(r"C:\Py 3\python.exe".into()),
            ShellKind::Cmd,
            true,
            r#""C:\Py 3\python.exe""#,
        ),
    ] {
        assert_eq!(
            command(python.clone(), kind, windows),
            expected,
            "{python:?} {kind:?}"
        );
    }

    let path = Path::new("/code/my project/tools/ci/run.py");
    let python = || Python::Venv(".venv", 2);
    let config = script_config(path, root, ShellKind::Posix, (false, false), python).unwrap();
    assert_eq!(config.cwd.as_deref(), Some("tools/ci"));
    let (launch, _) = run_launch(&config, root, Some("/bin/zsh"), false, Vec::new());
    let line = "../../.venv/bin/python '/code/my project/tools/ci/run.py'";
    assert_eq!(texts(&launch.args), ["-i", "-c", line]);
}

/// Python 脚本的解释器：用户选择过时用选择的，其次项目由 uv 或 Poetry 管理时交给它们，再次是项目
/// 目录中的虚拟环境（只认有 `pyvenv.cfg` 的目录，`.venv` 优先），都没有或脚本不在项目目录中时用
/// 系统的解释器。
#[test]
fn python_scripts_use_the_project_tool_or_environment() {
    use script::{Python, python_for};

    let dir = std::env::temp_dir().join(format!("winc-python-for-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("tools")).unwrap();
    let script = dir.join("tools/run.py");
    assert_eq!(
        python_for(&script, &dir, false, None),
        Python::Command("python3")
    );
    assert_eq!(
        python_for(&script, &dir, true, None),
        Python::Command("python")
    );

    std::fs::create_dir_all(dir.join(".venv")).unwrap();
    assert_eq!(
        python_for(&script, &dir, false, None),
        Python::Command("python3")
    );
    std::fs::create_dir_all(dir.join("venv")).unwrap();
    std::fs::write(dir.join("venv/pyvenv.cfg"), "").unwrap();
    assert_eq!(
        python_for(&script, &dir, false, None),
        Python::Venv("venv", 1)
    );
    std::fs::write(dir.join(".venv/pyvenv.cfg"), "").unwrap();
    assert_eq!(
        python_for(&script, &dir, false, None),
        Python::Venv(".venv", 1)
    );
    assert_eq!(
        python_for(&dir.join("run.py"), &dir, false, None),
        Python::Venv(".venv", 0)
    );
    let outside = Path::new("/elsewhere/run.py");
    assert_eq!(
        python_for(outside, &dir, false, None),
        Python::Command("python3")
    );

    std::fs::write(dir.join("poetry.lock"), "").unwrap();
    assert_eq!(
        python_for(&script, &dir, false, None),
        Python::Command("poetry run python")
    );
    std::fs::write(dir.join("uv.lock"), "").unwrap();
    assert_eq!(
        python_for(&script, &dir, false, None),
        Python::Command("uv run python")
    );
    let chosen = Path::new("/opt/conda/envs/ml/bin/python");
    assert_eq!(
        python_for(&script, &dir, false, Some(chosen)),
        Python::Chosen(chosen.to_path_buf())
    );

    let _ = std::fs::remove_dir_all(&dir);
}
