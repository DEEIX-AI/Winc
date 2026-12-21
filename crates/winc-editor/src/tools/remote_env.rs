//! 远端主机上的程序：用户登录 shell 的环境、用户的主目录，以及按名字查找程序。
//!
//! 服务进程由 `ssh` 直接启动，它的环境不经过用户的登录脚本，通常缺少用户自己安装的工具路径
//! （`~/.cargo/bin`、版本管理器的目录）以及登录脚本导出的环境变量。在远端运行用户的工具之前，
//! 先向登录 shell 问出它的环境（取不到完整环境时回退到 `PATH`），同时读取只有交互式 shell
//! 才读的脚本。每条连接只问一次。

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
/// 完整环境输出前后的标记（`env -0` 的 NUL 分隔输出）。
const ENV_MARK: &[u8] = b"__WINC_ENV_0__";
/// 不支持 `env -0` 时按行输出前后的标记。
const ENV_LINE_MARK: &str = "__WINC_ENV_LINE__";

/// 需要排除的变量：`PWD`、`OLDPWD`、`SHLVL`、`_` 是探测用临时 shell 的状态，
/// `WINC_RESOLVING_ENVIRONMENT` 是本程序设置的标志，都不属于用户的环境配置。
const LOGIN_ENV_EXCLUDED: [&str; 5] = ["PWD", "OLDPWD", "SHLVL", "_", RESOLVING];

/// 让用户的交互式登录 shell 输出它的 `PATH`，`~/.zshrc` 这类只有交互式 shell 才读的脚本也会
/// 生效。由 `sh` 运行，内层的命令交给用户的 shell 解释，写法只用各种 shell 共有的部分。标准
/// 错误丢弃，因为没有终端的交互式 shell 会报告无法控制作业。
const ASK_INTERACTIVE: &str = r#"s=${SHELL:-sh}; c='printf "\nwinc-path:%s\n" "$PATH"'
"$s" -i -l -c "$c" 2>/dev/null"#;

/// 让用户的登录 shell 输出它的 `PATH`，不读只有交互式 shell 才读的脚本。由 `sh` 运行，写法同
/// [`ASK_INTERACTIVE`]。不接受 `-l` 与 `-c` 同用的 shell 改为不带 `-l` 再问一次。
const ASK: &str = r#"s=${SHELL:-sh}; c='printf "\nwinc-path:%s\n" "$PATH"'
"$s" -l -c "$c" 2>/dev/null || "$s" -c "$c""#;

/// 让用户的交互式登录 shell 输出完整环境，`~/.zshrc` 这类只有交互式 shell 才读的脚本也会生效。
/// 内层交给 `/bin/sh` 执行，优先使用 `command env -0`；对不支持 `-0` 的系统在同一轮内直接降级为
/// 按行输出，既兼容非 POSIX 登录 shell，也避免额外的远程探测往返。
const ASK_ENV_INTERACTIVE: &str = r#"s=${SHELL:-sh}; c='/bin/sh -c "printf __WINC_ENV_0__; if command env -0 2>/dev/null; then printf __WINC_ENV_0__; else echo; echo __WINC_ENV_LINE__; command env; echo; echo __WINC_ENV_LINE__; fi"'
"$s" -i -l -c "$c" 2>/dev/null"#;

/// 让用户的登录 shell 输出完整环境，不读只有交互式 shell 才读的脚本。写法同 [`ASK_ENV_INTERACTIVE`]；
/// 不接受 `-l` 与 `-c` 同用的 shell 改为不带 `-l` 再问一次。
const ASK_ENV: &str = r#"s=${SHELL:-sh}; c='/bin/sh -c "printf __WINC_ENV_0__; if command env -0 2>/dev/null; then printf __WINC_ENV_0__; else echo; echo __WINC_ENV_LINE__; command env; echo; echo __WINC_ENV_LINE__; fi"'
"$s" -l -c "$c" 2>/dev/null || "$s" -c "$c""#;

/// 告知用户的启动脚本正在解析环境的变量，脚本可以据此跳过无关的工作。
const RESOLVING: &str = "WINC_RESOLVING_ENVIRONMENT";

/// 各台主机登录 shell 的 `PATH`（按连接编号缓存）；问不出来的记为 `None`，不反复再问。
static PATHS: Mutex<Option<HashMap<Target, (u64, Option<String>)>>> = Mutex::new(None);

/// 各台主机登录 shell 的完整环境（按连接编号缓存）；问不出来的记为 `None`，不反复再问。
type LoginEnvironment = Vec<(String, String)>;
static LOGIN_ENVS: Mutex<Option<HashMap<Target, (u64, Option<LoginEnvironment>)>>> =
    Mutex::new(None);

/// 各台主机上用户的主目录（远端路径）；问不出来的记为 `None`，不反复再问。
static HOMES: Mutex<Option<HashMap<Target, Option<Vec<u8>>>>> = Mutex::new(None);

/// 各台 Windows 主机上服务进程的 `PATH`，问不出来的记为 `None`，不反复再问。
static WINDOWS_PATHS: Mutex<Option<HashMap<Target, Option<String>>>> = Mutex::new(None);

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

/// 在 `dir` 所在的主机上运行 `exec`，区分连接/超时失败（`Err(())`）与远端命令执行结果。
fn ask_checked(dir: &Path, exec: &Exec) -> Result<Option<String>, ()> {
    ask_bytes_checked(dir, exec)
        .map(|stdout| stdout.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

/// 在 `dir` 所在的主机上运行 `exec` 并保留原始字节输出，区分连接/超时失败与命令非零退出。
fn ask_bytes_checked(dir: &Path, exec: &Exec) -> Result<Option<Vec<u8>>, ()> {
    let deadline = Instant::now() + TIMEOUT;
    let output = remote::exec(dir, exec, &|| Instant::now() >= deadline).map_err(|_| ())?;
    Ok((output.code == Some(0)).then_some(output.stdout))
}

/// 解析远程登录 shell 的环境输出：优先解析成对 [`ENV_MARK`] 之间的 NUL 分隔内容，
/// 否则解析成对 [`ENV_LINE_MARK`] 之间的按行输出。
fn parse_marked_environment(output: &[u8]) -> Option<LoginEnvironment> {
    marked_environment(output)
        .or_else(|| marked_environment_lines(&String::from_utf8_lossy(output)))
}

/// 解析两个 ENV_MARK 之间由 env -0 输出的环境变量。
fn marked_environment(output: &[u8]) -> Option<LoginEnvironment> {
    let start = output
        .windows(ENV_MARK.len())
        .position(|part| part == ENV_MARK)?
        + ENV_MARK.len();
    let end = start
        + output[start..]
            .windows(ENV_MARK.len())
            .rposition(|part| part == ENV_MARK)?;
    let env: LoginEnvironment = output[start..end]
        .split(|byte| *byte == 0)
        .filter_map(|item| {
            let separator = item.iter().position(|byte| *byte == b'=')?;
            let (name, value) = item.split_at(separator);
            let value = &value[1..];
            let name = std::str::from_utf8(name).ok()?;
            (!name.is_empty() && !LOGIN_ENV_EXCLUDED.contains(&name))
                .then(|| (name.to_owned(), String::from_utf8_lossy(value).into_owned()))
        })
        .collect();
    has_non_empty_path(&env).then_some(env)
}

/// 解析两个 ENV_LINE_MARK 之间按行输出的环境变量（用于不支持 env -0 的系统）。
/// 任何无法完整解析的行都会使整个 fallback 失效，避免静默截断带换行符的变量值。
fn marked_environment_lines(output: &str) -> Option<LoginEnvironment> {
    let lines: Vec<&str> = output
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    let start = lines.iter().position(|line| *line == ENV_LINE_MARK)?;
    let end = start
        + 1
        + lines[start + 1..]
            .iter()
            .rposition(|line| *line == ENV_LINE_MARK)?;
    let mut env = LoginEnvironment::new();
    for line in &lines[start + 1..end] {
        let (name, value) = line.split_once('=')?;
        if name.is_empty() || name.bytes().any(|b| b <= b' ' || b == b'=' || b == 0x7f) {
            return None;
        }
        if LOGIN_ENV_EXCLUDED.contains(&name) {
            continue;
        }
        env.push((name.to_owned(), value.to_owned()));
    }
    has_non_empty_path(&env).then_some(env)
}

fn has_non_empty_path(env: &[(String, String)]) -> bool {
    env.iter()
        .any(|(name, value)| name == "PATH" && !value.is_empty())
}

fn cached_login_env(target: &Target, conn: u64) -> Option<Option<LoginEnvironment>> {
    let envs = LOGIN_ENVS.lock().unwrap_or_else(PoisonError::into_inner);
    envs.as_ref()
        .and_then(|all| all.get(target))
        .filter(|(cached_conn, _)| *cached_conn == conn)
        .map(|(_, env)| env.clone())
}

fn cached_login_path(target: &Target, conn: u64) -> Option<Option<String>> {
    let paths = PATHS.lock().unwrap_or_else(PoisonError::into_inner);
    paths
        .as_ref()
        .and_then(|all| all.get(target))
        .filter(|(cached_conn, _)| *cached_conn == conn)
        .map(|(_, path)| path.clone())
}

/// 返回 `dir` 所在的远端主机上用户登录 shell 的完整环境，按连接生命周期缓存。
pub fn login_env(dir: &Path) -> Option<Vec<(String, String)>> {
    let at = winc_backend::locate(dir)?;
    if on_windows(&at.target) {
        return None;
    }
    let conn = remote::connection_id(&at.target)?;
    if let Some(env) = cached_login_env(&at.target, conn) {
        return env;
    }
    let root = winc_backend::virtual_path(&at.target, b"/");
    let query = |script| Exec::new("sh").arg("-c").arg(script).env(RESOLVING, "1");
    let mut transport_error = false;
    let mut run_query = |script| match ask_bytes_checked(&root, &query(script)) {
        Ok(Some(output)) => parse_marked_environment(&output),
        Ok(None) => None,
        Err(()) => {
            transport_error = true;
            None
        }
    };
    let env = run_query(ASK_ENV_INTERACTIVE).or_else(|| run_query(ASK_ENV));
    if (env.is_some() || !transport_error) && remote::connection_id(&at.target) == Some(conn) {
        let mut envs = LOGIN_ENVS.lock().unwrap_or_else(PoisonError::into_inner);
        envs.get_or_insert_default()
            .insert(at.target, (conn, env.clone()));
    }
    env
}

/// 返回 `dir` 所在的远端主机上用户登录 shell 的 `PATH`；`dir` 不在远端或问不出来时返回
/// `None`，这时命令沿用服务进程的环境。
///
/// 先以交互式登录 shell 询问，得不到 `PATH`（非零退出、超时或没有输出标记行）时改以登录 shell
/// 询问。每次询问各有自己的时限。第一次调用要等远端应答，在后台线程上调用。
pub fn login_path(dir: &Path) -> Option<String> {
    let at = winc_backend::locate(dir)?;
    // Windows 主机上服务进程经 `ssh` 在用户的登录会话中启动，环境中已是用户的 `PATH`。
    if on_windows(&at.target) {
        return None;
    }
    let conn = remote::connection_id(&at.target)?;
    if let Some(Some(env)) = cached_login_env(&at.target, conn)
        && let Some((_, path)) = env.into_iter().rev().find(|(name, _)| name == "PATH")
        && !path.is_empty()
    {
        return Some(path);
    }
    if let Some(path) = cached_login_path(&at.target, conn) {
        return path;
    }
    let root = winc_backend::virtual_path(&at.target, b"/");
    let query = |script| Exec::new("sh").arg("-c").arg(script).env(RESOLVING, "1");
    let mut transport_error = false;
    let mut run_path = |script| match marked_path_checked(&root, &query(script)) {
        Ok(path) => path,
        Err(()) => {
            transport_error = true;
            None
        }
    };
    let path = run_path(ASK_INTERACTIVE).or_else(|| run_path(ASK));
    if (path.is_some() || !transport_error) && remote::connection_id(&at.target) == Some(conn) {
        let mut paths = PATHS.lock().unwrap_or_else(PoisonError::into_inner);
        paths
            .get_or_insert_default()
            .insert(at.target, (conn, path.clone()));
    }
    path
}

/// 在 `dir` 所在的主机上运行 `exec`，返回输出中以 [`MARK`] 标出的 `PATH`。
fn marked_path_checked(dir: &Path, exec: &Exec) -> Result<Option<String>, ()> {
    let Some(output) = ask_checked(dir, exec)? else {
        return Ok(None);
    };
    let line = output.lines().rev().find_map(|l| l.strip_prefix(MARK));
    Ok(line.filter(|line| !line.is_empty()).map(str::to_owned))
}

/// 忘记记下的远端主机 `target` 的登录 shell 环境与 `PATH`，下一次重新询问。
pub fn forget_login_path(target: &Target) {
    let mut paths = PATHS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(all) = paths.as_mut() {
        all.remove(target);
    }
    let mut envs = LOGIN_ENVS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(all) = envs.as_mut() {
        all.remove(target);
    }
}

/// 忘记全部远端主机的登录 shell 环境与 `PATH` 缓存。
pub fn forget_all() {
    let mut paths = PATHS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(all) = paths.as_mut() {
        all.clear();
    }
    let mut envs = LOGIN_ENVS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(all) = envs.as_mut() {
        all.clear();
    }
}

/// 返回在 `dir` 所在的远端主机上启动用户的工具时要设置的环境变量，不在远端时为空。
///
/// `login` 为真时先放登录 shell 的完整环境（见 [`login_env`]，取不到时回退到 [`login_path`]），
/// 再放用户为那台主机设置的变量（见 `winc_backend::remote::env`），同名时后者生效。`PATH` 的值中
/// 的 `$PATH` 换成那台主机上原有的 `PATH`，查不到时不设置这一项。查询要等远端应答，在后台线程上调用。
pub fn tool_env(dir: &Path, login: bool) -> Vec<(String, String)> {
    let Some(at) = winc_backend::locate(dir) else {
        return Vec::new();
    };
    let query = remote::may_block();
    let mut env = Vec::new();
    if login && query {
        if let Some(login_env) = login_env(dir) {
            env.extend(login_env);
        } else if let Some(path) = login_path(dir) {
            env.push(("PATH".to_owned(), path));
        }
    }
    let windows = on_windows(&at.target);
    let mut base: Option<Option<String>> = (!windows)
        .then(|| {
            env.iter()
                .rev()
                .find(|(name, _)| name == "PATH")
                .map(|(_, value)| value.clone())
        })
        .flatten()
        .map(Some);
    for (name, value) in remote::env(&at.target) {
        let path = name == "PATH" || windows && name.eq_ignore_ascii_case("PATH");
        if !path || !value.contains(remote::PATH_REFERENCE) {
            env.push((name, value));
            continue;
        }
        let base = base.get_or_insert_with(|| match (query, windows) {
            (false, _) => None,
            (true, true) => windows_path(&at.target),
            (true, false) => login_path(dir),
        });
        if let Some(base) = base {
            env.push((name, value.replace(remote::PATH_REFERENCE, base)));
        }
    }
    env
}

/// 返回在 `dir` 所在的远端主机上查找用户的工具所用的 `PATH`，即 [`tool_env`] 最终设置的
/// `PATH`，不设置时返回 `None`，沿用服务进程的。
pub fn search_path(dir: &Path) -> Option<String> {
    (tool_env(dir, true).into_iter().rev())
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
        .map(|(_, value)| value)
}

/// 返回 Windows 主机 `target` 上服务进程的 `PATH`，问不出来时返回 `None`。要等远端应答，在
/// 后台线程上调用。
fn windows_path(target: &Target) -> Option<String> {
    let known = |paths: &Option<HashMap<Target, Option<String>>>| {
        paths.as_ref().and_then(|all| all.get(target).cloned())
    };
    if let Some(path) = known(&WINDOWS_PATHS.lock().unwrap_or_else(PoisonError::into_inner)) {
        return path;
    }
    let root = winc_backend::virtual_path(target, b"/");
    let output = ask(&root, &Exec::this_server().arg("env"));
    // Windows 的环境变量名不区分大小写。
    let path = output.and_then(|env| {
        let mut pairs = env.lines().filter_map(|line| line.split_once('='));
        let found = pairs.find(|(name, _)| name.eq_ignore_ascii_case("PATH"));
        found.map(|(_, value)| value.to_owned())
    });
    let mut paths = WINDOWS_PATHS.lock().unwrap_or_else(PoisonError::into_inner);
    paths
        .get_or_insert_default()
        .insert(target.clone(), path.clone());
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

/// 返回虚拟路径 `path` 在其所在的远端主机上解析符号链接后的路径（虚拟路径）。`path` 不在远端、
/// 主机是 Windows 或解析失败时返回 `None`。要等远端应答，在后台线程上调用。
pub fn real_path(path: &Path) -> Option<PathBuf> {
    let at = winc_backend::locate(path)?;
    if on_windows(&at.target) {
        return None;
    }
    let root = winc_backend::virtual_path(&at.target, b"/");
    let output = ask(
        &root,
        &Exec::new("readlink").arg("-f").arg("--").arg(&at.path),
    )?;
    let real = output.trim_end_matches(['\r', '\n']);
    real.starts_with('/')
        .then(|| winc_backend::virtual_path(&at.target, real.as_bytes()))
}

/// 返回 `dir` 所在的 Windows 远端主机上服务进程的环境变量，名字换成大写；`dir` 不在远端或
/// 问不出来时返回 `None`。要等远端应答，在后台线程上调用。
pub fn windows_env(dir: &Path) -> Option<HashMap<String, String>> {
    let at = winc_backend::locate(dir)?;
    let root = winc_backend::virtual_path(&at.target, b"/");
    let output = ask(&root, &Exec::this_server().arg("env"))?;
    let pairs = output.lines().filter_map(|line| line.split_once('='));
    Some(
        pairs
            .map(|(key, value)| (key.to_ascii_uppercase(), value.to_owned()))
            .collect(),
    )
}

/// 在远端主机 `target` 上按登录 shell 的 `PATH` 依次查找程序 `names`，返回各自在那台主机上
/// 的路径，找不到的为 `None`；无法查询时返回 `None`。要等远端应答，在后台线程上调用。
pub fn find_programs(target: &Target, names: &[String]) -> Option<Vec<Option<PathBuf>>> {
    find_programs_mode(target, names, false)
}

pub(crate) fn find_programs_mode(
    target: &Target,
    names: &[String],
    exact: bool,
) -> Option<Vec<Option<PathBuf>>> {
    let root = winc_backend::virtual_path(target, b"/");
    // Windows 主机上没有 `sh`：由服务进程按 `PATH` 和 `PATHEXT` 逐个查找，没找到时以 1 退出。
    let path = search_path(&root);
    if on_windows(target) {
        let helper = if exact { "which-exact" } else { "which" };
        let exec = |name: &String| {
            let exec = Exec::this_server().arg(helper).arg(name);
            path.iter().fold(exec, |exec, path| exec.env("PATH", path))
        };
        let which = |name: &String| match run(&root, &exec(name))? {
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
    if let Some(path) = path {
        exec = exec.env("PATH", path);
    }
    let found = ask(&root, &exec)?;
    crate::host::found_programs(found.as_bytes(), names.len(), |path| path.starts_with('/'))
}

/// 是否 `target` 是 Windows 主机。
pub(crate) fn on_windows(target: &Target) -> bool {
    remote::host(target).is_some_and(remote::Host::is_windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forget_login_path_clears_both_path_and_env_caches() {
        let target = Target::new("remote-env-forget-test").unwrap();
        let conn = 42;
        PATHS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_default()
            .insert(target.clone(), (conn, Some("/usr/bin".to_owned())));
        LOGIN_ENVS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_default()
            .insert(
                target.clone(),
                (conn, Some(vec![("PATH".to_owned(), "/usr/bin".to_owned())])),
            );

        assert!(cached_login_path(&target, conn).is_some());
        assert!(cached_login_env(&target, conn).is_some());
        // 连接编号变化（如断开重连）后，旧缓存不再命中。
        assert!(cached_login_path(&target, conn + 1).is_none());
        assert!(cached_login_env(&target, conn + 1).is_none());

        forget_login_path(&target);
        assert!(cached_login_path(&target, conn).is_none());
        assert!(cached_login_env(&target, conn).is_none());
    }

    #[test]
    fn connection_id_changes_across_reconnects() {
        let target = crate::test_util::loopback("remote-env-conn-id");
        let first = remote::connection_id(&target).expect("active connection should have id");
        remote::disconnect(&target);
        assert_eq!(remote::connection_id(&target), None);

        let reconnected = crate::test_util::loopback("remote-env-conn-id");
        let second = remote::connection_id(&reconnected).expect("reconnected should have id");
        assert_ne!(first, second);
        remote::disconnect(&reconnected);
    }

    #[test]
    fn marked_environment_uses_paired_markers_and_skips_internal_vars() {
        let output = format!(
            "Welcome!\n{m}PATH=/usr/local/bin:/usr/bin\0MULTI=line1\nline2\0\
             PWD=/tmp\0OLDPWD=/\0SHLVL=2\0_=/usr/bin/env\0\
             WINC_RESOLVING_ENVIRONMENT=1\0broken-entry\0=empty\0{m}logout bye\n",
            m = std::str::from_utf8(ENV_MARK).unwrap()
        );
        let env = parse_marked_environment(output.as_bytes()).unwrap();
        let get = |name: &str| {
            env.iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(get("PATH"), Some("/usr/local/bin:/usr/bin"));
        assert_eq!(get("MULTI"), Some("line1\nline2"));
        assert_eq!(get("PWD"), None);
        assert_eq!(get("OLDPWD"), None);
        assert_eq!(get("SHLVL"), None);
        assert_eq!(get("_"), None);
        assert_eq!(get("WINC_RESOLVING_ENVIRONMENT"), None);
        assert_eq!(env.len(), 2);

        // 缺少结束标记或缺少 PATH 时不视为有效结果。
        let unclosed = format!("{}PATH=/usr/bin\0", std::str::from_utf8(ENV_MARK).unwrap());
        assert!(parse_marked_environment(unclosed.as_bytes()).is_none());
        let no_path = format!(
            "{m}FOO=bar\0{m}",
            m = std::str::from_utf8(ENV_MARK).unwrap()
        );
        assert!(parse_marked_environment(no_path.as_bytes()).is_none());
    }

    #[test]
    fn line_fallback_parses_between_markers_and_skips_noise() {
        let output = format!(
            "Welcome!\n{m0}\n{ml}\nPATH=/usr/bin\nCNB_TOKEN=abc=123\n\
             WINC_RESOLVING_ENVIRONMENT=1\nPWD=/tmp\n{ml}\n\
             LOGOUT_NOISE=should_not_appear\n",
            m0 = std::str::from_utf8(ENV_MARK).unwrap(),
            ml = ENV_LINE_MARK
        );
        let env = parse_marked_environment(output.as_bytes()).unwrap();
        assert_eq!(
            env,
            vec![
                ("PATH".to_owned(), "/usr/bin".to_owned()),
                ("CNB_TOKEN".to_owned(), "abc=123".to_owned()),
            ]
        );

        let no_path = format!("{ENV_LINE_MARK}\nFOO=bar\n{ENV_LINE_MARK}\n");
        assert!(parse_marked_environment(no_path.as_bytes()).is_none());

        let split_value =
            format!("{ENV_LINE_MARK}\nPATH=/usr/bin\nMULTI=first\nsecond\n{ENV_LINE_MARK}\n");
        assert!(parse_marked_environment(split_value.as_bytes()).is_none());
    }
}
