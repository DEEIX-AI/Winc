//! Windows 上 WSL 发行版共享路径（`\\wsl.localhost\<发行版>\…` 与 `\\wsl$\<发行版>\…`）的识别与
//! 换算。
//!
//! 工作区与工具运行统一走 `winc-server` 远端连接（`wsl=<发行版>`）。单独打开共享中的文件时，
//! Windows 无法跟随的符号链接由发行版解析。

use std::path::{Path, PathBuf};

/// Windows 用于公开 WSL 发行版文件系统的 UNC 主机名（不区分大小写）。
const HOSTS: [&str; 2] = ["wsl.localhost", "wsl$"];

/// 发行版中的一个位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// 发行版名称。
    pub distro: String,
    /// 发行版内的绝对路径。
    pub path: String,
}

/// 返回 `path` 对应的发行版位置；不是发行版中的路径时返回 `None`。
///
/// 接受 `\\?\UNC\` 前缀和两种斜杠，主机名不区分大小写。
#[must_use]
pub fn locate(path: &Path) -> Option<Location> {
    let text = path.to_string_lossy().replace('/', "\\");
    let verbatim = r"\\?\UNC\";
    let rest = text
        .strip_prefix(verbatim)
        .or_else(|| text.strip_prefix(r"\\"))?;
    let mut parts = rest.split('\\').filter(|part| !part.is_empty());
    let host = parts.next()?;
    if !HOSTS.iter().any(|h| h.eq_ignore_ascii_case(host)) {
        return None;
    }
    let distro = parts.next()?.to_owned();
    let path = parts.fold(String::new(), |path, part| path + "/" + part);
    Some(Location {
        distro,
        path: if path.is_empty() {
            "/".to_owned()
        } else {
            path
        },
    })
}

/// 同 [`locate`]，但仅在 Windows 上生效：其他平台上这种写法不表示发行版中的路径。
#[must_use]
pub fn locate_here(path: &Path) -> Option<Location> {
    if cfg!(windows) { locate(path) } else { None }
}

/// Windows 能识别共享中的 Linux 符号链接，但跟随它时可能报告路径不存在。
/// 仅在本机规范化失败且确实是链接时查询发行版，保留原 UNC 共享名。
#[cfg(windows)]
pub(crate) fn file_link_target(path: &Path) -> Option<PathBuf> {
    use crate::shell::{Cancel, process};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    let place = locate(path)?;
    if !winc_backend::fs::is_symlink(path) {
        return None;
    }
    let mut command = Command::new("wsl.exe");
    command
        .args(["-d", &place.distro, "--exec", "/usr/bin/readlink"])
        .args(["-ez", "--", &place.path])
        .stderr(Stdio::null());
    let output = process::run_limited(
        &mut command,
        Vec::new(),
        Duration::from_secs(2),
        &Cancel::default(),
        4096,
    )
    .ok()?;
    if !output.status.success() {
        return None;
    }
    // 禁止将 Linux 文件名误解成 Windows 路径分隔符、数据流或去掉末尾点和空格的同名文件。
    let target = std::str::from_utf8(&output.stdout)
        .ok()?
        .strip_suffix('\0')?
        .strip_prefix('/')?;
    let mut file = path.ancestors().last()?.to_path_buf();
    for part in target.split('/') {
        if part.is_empty() || part.contains(['\\', ':', '\0']) || part.ends_with(['.', ' ']) {
            return None;
        }
        file.push(part);
    }
    let file = winc_config::files::canonicalize(file).ok()?;
    winc_backend::fs::is_file(&file).then_some(file)
}

/// 返回发行版 `distro` 的根目录：优先使用 `wsl.localhost`，早期系统只有 `wsl$`。
#[must_use]
pub fn distro_root(distro: &str) -> PathBuf {
    let current = Path::new(r"\\wsl.localhost").join(distro);
    if winc_backend::fs::is_dir(&current) {
        current
    } else {
        Path::new(r"\\wsl$").join(distro)
    }
}

/// 把发行版 `distro` 中的命令行参数 `path` 转换为本机路径：`/` 开头的是发行版内的绝对路径，相对
/// 路径由启动进程的工作目录决定，原样返回。
#[must_use]
pub fn from_distro(distro: &str, path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix('/') {
        Some(rest) => rest
            .split('/')
            .fold(distro_root(distro), |dir, part| dir.join(part)),
        None => path,
    }
}
