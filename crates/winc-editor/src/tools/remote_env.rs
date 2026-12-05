//! 远端主机上的程序：用户登录 shell 的 `PATH`、用户的主目录，以及按名字查找程序。
//!
//! 服务进程由 `ssh` 直接启动，它的环境不经过用户的登录脚本，`PATH` 里通常没有用户自己安装的
//! 工具（`~/.cargo/bin`、版本管理器的目录）。在远端运行用户的工具之前，先向登录 shell 问出
//! 它的 `PATH`；每台主机只问一次。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use winc_backend::Target;
use winc_backend::remote::{self, Exec};

/// 向远端查询环境或查找程序时最长等待的时间（5 秒，与本机查询工具链时的时限相同）：
/// 登录脚本正常在一秒内结束，超时按查不到处理。
const TIMEOUT: Duration = Duration::from_secs(5);

/// 输出中标出 `PATH` 的一行的前缀：登录脚本可能先输出别的内容。
const MARK: &str = "winc-path:";

/// 让用户的登录 shell 输出它的 `PATH`。由 `sh` 运行；内层的命令交给用户的 shell 解释，写法
/// 只用各种 shell 共有的部分。不接受 `-l` 与 `-c` 同用的 shell 改为不带 `-l` 再问一次。
const ASK: &str = r#"s=${SHELL:-sh}; c='printf "\nwinc-path:%s\n" "$PATH"'
"$s" -l -c "$c" 2>/dev/null || "$s" -c "$c""#;

/// 各台主机登录 shell 的 `PATH`；问不出来的记为 `None`，不反复再问。
static PATHS: Mutex<Option<HashMap<Target, Option<String>>>> = Mutex::new(None);

/// 各台主机上用户的主目录（远端路径）；问不出来的记为 `None`，不反复再问。
static HOMES: Mutex<Option<HashMap<Target, Option<Vec<u8>>>>> = Mutex::new(None);

/// 在 `dir` 所在的主机上运行 `exec`，返回它的退出状态和标准输出；失败或超时时返回 `None`。
fn run(dir: &Path, exec: &Exec) -> Option<(Option<i32>, String)> {
    let deadline = Instant::now() + TIMEOUT;
    let output = remote::exec(dir, exec, &|| Instant::now() >= deadline).ok()?;
    Some((
        output.code,
        String::from_utf8_lossy(&output.stdout).into_owned(),
    ))
}

/// 在 `dir` 所在的主机上运行 `exec`，返回它的标准输出；失败、超时或以非零状态退出时返回
/// `None`。
fn ask(dir: &Path, exec: &Exec) -> Option<String> {
    let (code, stdout) = run(dir, exec)?;
    (code == Some(0)).then_some(stdout)
}

/// 返回 `dir` 所在的远端主机上用户登录 shell 的 `PATH`；`dir` 不在远端或问不出来时返回
/// `None`，这时命令沿用服务进程的环境。第一次调用要等远端应答，在后台线程上调用。
pub fn login_path(dir: &Path) -> Option<String> {
    let at = winc_backend::locate(dir)?;
    // Windows 主机上服务进程经 `ssh` 在用户的登录会话中启动，环境中已是用户的 `PATH`。
    if on_windows(&at.target) {
        return None;
    }
    let known = |paths: &Option<HashMap<Target, Option<String>>>| {
        paths.as_ref().and_then(|all| all.get(&at.target).cloned())
    };
    if let Some(path) = known(&PATHS.lock().unwrap_or_else(PoisonError::into_inner)) {
        return path;
    }
    let root = winc_backend::virtual_path(&at.target, b"/");
    let output = ask(&root, &Exec::new("sh").arg("-c").arg(ASK));
    let path = output.and_then(|output| {
        let line = output.lines().rev().find_map(|l| l.strip_prefix(MARK))?;
        (!line.is_empty()).then(|| line.to_owned())
    });
    let mut paths = PATHS.lock().unwrap_or_else(PoisonError::into_inner);
    paths
        .get_or_insert_default()
        .insert(at.target, path.clone());
    path
}

/// 返回 `dir` 所在的远端主机上用户的主目录（虚拟路径）；`dir` 不在远端、主机是 Windows 或问不
/// 出来时返回 `None`。第一次调用要等远端应答，在后台线程上调用。
pub fn home_dir(dir: &Path) -> Option<PathBuf> {
    let at = winc_backend::locate(dir)?;
    if on_windows(&at.target) {
        return None;
    }
    let known = |homes: &Option<HashMap<Target, Option<Vec<u8>>>>| {
        homes.as_ref().and_then(|all| all.get(&at.target).cloned())
    };
    let cached = known(&HOMES.lock().unwrap_or_else(PoisonError::into_inner));
    let home = match cached {
        Some(home) => home,
        None => {
            let root = winc_backend::virtual_path(&at.target, b"/");
            let exec = Exec::new("sh").arg("-c").arg(r#"printf '%s' "$HOME""#);
            let home = ask(&root, &exec)
                .filter(|home| home.starts_with('/'))
                .map(String::into_bytes);
            let mut homes = HOMES.lock().unwrap_or_else(PoisonError::into_inner);
            homes
                .get_or_insert_default()
                .insert(at.target.clone(), home.clone());
            home
        }
    };
    Some(winc_backend::virtual_path(&at.target, &home?))
}

/// 在远端主机 `target` 上按登录 shell 的 `PATH` 依次查找程序 `names`，返回各自在那台主机上
/// 的路径，找不到的为 `None`；无法查询时返回 `None`。要等远端应答，在后台线程上调用。
pub fn find_programs(target: &Target, names: &[String]) -> Option<Vec<Option<PathBuf>>> {
    let root = winc_backend::virtual_path(target, b"/");
    // Windows 主机上没有 `sh`：有服务进程时由它按 `PATH` 和 `PATHEXT` 查找，SSH 命令模式用 PowerShell `Get-Command`。
    if on_windows(target) {
        if !remote::has_server(target) {
            const PS_WHICH: &str = concat!(
                "foreach($n in $args){",
                "$c=Get-Command $n -CommandType Application -ErrorAction SilentlyContinue|Select-Object -First 1;",
                "if($c){Write-Output $c.Path}else{Write-Output ''}}"
            );
            let exec = names.iter().fold(
                Exec::new("powershell")
                    .arg("-NoLogo")
                    .arg("-NoProfile")
                    .arg("-NonInteractive")
                    .arg("-Command")
                    .arg(PS_WHICH),
                |exec, name| exec.arg(name),
            );
            let out = ask(&root, &exec)?;
            let lines: Vec<&str> = out.lines().map(str::trim).collect();
            if lines.len() != names.len() {
                return None;
            }
            return Some(
                lines
                    .into_iter()
                    .map(|line| {
                        (!line.is_empty())
                            .then(|| {
                                winc_backend::host_path::from_windows_text(line)
                                    .and_then(|wire| winc_backend::host_path::windows_text(&wire))
                                    .map(PathBuf::from)
                            })
                            .flatten()
                    })
                    .collect(),
            );
        }
        let which = |name: &String| match run(&root, &Exec::this_server().arg("which").arg(name))? {
            (Some(0), found) => {
                let wire = found.lines().next()?.trim();
                Some(winc_backend::host_path::windows_text(wire.as_bytes()).map(PathBuf::from))
            }
            (Some(1), _) => Some(None),
            _ => None,
        };
        return names.iter().map(which).collect();
    }
    let script = Exec::new("sh")
        .arg("-c")
        .arg(crate::host::FIND_PROGRAMS)
        .arg("sh");
    let mut exec = names.iter().fold(script, |exec, name| exec.arg(name));
    if let Some(path) = login_path(&root) {
        exec = exec.env("PATH", path);
    }
    let found = ask(&root, &exec)?;
    crate::host::found_programs(found.as_bytes(), names.len(), |path| path.starts_with('/'))
}

/// 是否 `target` 是 Windows 主机。
pub(crate) fn on_windows(target: &Target) -> bool {
    remote::host(target).is_some_and(remote::Host::is_windows)
}
