//! 找出本机上的 Node.js：nvm、nvm-windows、fnm、Volta、`JetBrains` IDE 自带的 Node、Winc
//! 下载托管的版本，以及 `PATH` 中的 node。
//!
//! 版本优先取自版本目录名（`v16.20.2` 等），解析不到时（典型是 `PATH` 中的 node）才调用传入的
//! 探测闭包运行 `node --version`。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use winc_backend::fs;

use super::semver::{self, Version};

/// `node --version` 的最长等待时间。
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Node 版本的来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeSource {
    /// `PATH` 中的 node。
    Path,
    /// nvm（Unix）或 nvm-windows 安装的版本。
    Nvm,
    /// fnm 安装的版本。
    Fnm,
    /// Volta 安装的版本。
    Volta,
    /// `JetBrains` IDE（WebStorm 等）自带的 Node。
    JetBrains,
    /// Winc 下载并托管的版本。
    Managed,
}

/// 本机上的一个 Node 安装。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NodeInstall {
    /// node 可执行文件。
    pub(crate) exe: PathBuf,
    /// 版本号；路径解析不到且未探测出时为 `None`。
    pub(crate) version: Option<Version>,
    /// 来源。
    pub(crate) source: NodeSource,
    /// 在 `PATH` 中的次序（从 1 起）；不在 `PATH` 中时为 0。
    pub(crate) path_rank: usize,
}

/// 查找 Node 安装的位置：主目录、`PATH`、各版本管理器的根目录（`None` 时按主目录取默认位置）、
/// `JetBrains` 产品目录、Winc 托管目录与平台。
#[derive(Debug, Clone, Default)]
pub(crate) struct Places {
    /// 用户主目录：取默认的 nvm、fnm、Volta 根目录。
    pub(crate) home: Option<PathBuf>,
    /// 环境变量 `PATH` 的值。
    pub(crate) path: Option<std::ffi::OsString>,
    /// nvm 根目录（`NVM_DIR`）；`None` 时为 `~/.nvm`。
    pub(crate) nvm: Option<PathBuf>,
    /// nvm-windows 根目录（`NVM_HOME`）；`None` 时 Windows 上为 `%APPDATA%\nvm`。
    pub(crate) nvm_windows: Option<PathBuf>,
    /// fnm 根目录（`FNM_DIR`）；`None` 时取各平台的默认数据目录。
    pub(crate) fnm: Option<PathBuf>,
    /// Volta 根目录（`VOLTA_HOME`）；`None` 时为 `~/.volta`。
    pub(crate) volta: Option<PathBuf>,
    /// `JetBrains` 各产品的父目录，其下 `<产品>/node/versions/<版本>` 是自带的 Node。
    pub(crate) jetbrains: Vec<PathBuf>,
    /// Winc 托管目录（`<cache_dir>/node`），其下 `v<版本>` 是下载的版本。
    pub(crate) managed: Option<PathBuf>,
    /// 是否按 Windows 上的目录布局查找。
    pub(crate) windows: bool,
}

/// Winc 下载的 Node 版本的托管目录：`<cache_dir>/node`；取不到缓存目录时为 `None`。
pub(crate) fn managed_dir() -> Option<PathBuf> {
    winc_config::files::cache_dir().map(|dir| dir.join("node"))
}

/// 列出 `places` 中的 Node 安装：同一可执行文件只保留先发现的一个，按版本从高到低稳定排列
/// （未知版本排在最后，同版本保持发现顺序）。
///
/// `probe` 只在目录名解析不出版本时调用，真实运行时由调用方缓存与限流。
pub(crate) fn installations(
    places: &Places,
    probe: &mut dyn FnMut(&Path) -> Option<Version>,
) -> Vec<NodeInstall> {
    let windows = places.windows;
    let mut raw: Vec<(PathBuf, Option<Version>, NodeSource, usize)> = Vec::new();
    let push_dir = |raw: &mut Vec<(PathBuf, Option<Version>, NodeSource, usize)>,
                    dir: &Path,
                    source: NodeSource| {
        let Some(exe) = exe_in(dir, windows) else {
            return;
        };
        let version = dir
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(semver::parse);
        raw.push((exe, version, source, 0));
    };

    let nvm = places
        .nvm
        .clone()
        .or_else(|| places.home.as_ref().map(|home| home.join(".nvm")));
    if let Some(root) = nvm {
        for dir in subdirs(&root.join("versions").join("node")) {
            push_dir(&mut raw, &dir, NodeSource::Nvm);
        }
    }

    let nvm_windows = places.nvm_windows.clone().or_else(|| {
        if places.windows {
            places
                .home
                .as_ref()
                .map(|home| home.join("AppData").join("Roaming").join("nvm"))
        } else {
            None
        }
    });
    if let Some(root) = nvm_windows {
        for dir in subdirs(&root) {
            if !has_v_prefix(&dir) {
                continue;
            }
            push_dir(&mut raw, &dir, NodeSource::Nvm);
        }
    }

    let fnm = places.fnm.clone().or_else(|| {
        let home = places.home.as_ref()?;
        if places.windows {
            Some(home.join("AppData").join("Roaming").join("fnm"))
        } else if cfg!(target_os = "macos") {
            Some(home.join("Library").join("Application Support").join("fnm"))
        } else {
            Some(home.join(".local").join("share").join("fnm"))
        }
    });
    if let Some(root) = fnm {
        for dir in subdirs(&root.join("node-versions")) {
            let installation = dir.join("installation");
            let Some(exe) = exe_in(&installation, windows) else {
                continue;
            };
            let version = dir
                .file_name()
                .and_then(OsStr::to_str)
                .and_then(semver::parse);
            raw.push((exe, version, NodeSource::Fnm, 0));
        }
    }

    let volta = places
        .volta
        .clone()
        .or_else(|| places.home.as_ref().map(|home| home.join(".volta")));
    if let Some(root) = volta {
        for dir in subdirs(&root.join("tools").join("image").join("node")) {
            push_dir(&mut raw, &dir, NodeSource::Volta);
        }
    }

    for root in &places.jetbrains {
        for product in subdirs(root) {
            for dir in subdirs(&product.join("node").join("versions")) {
                push_dir(&mut raw, &dir, NodeSource::JetBrains);
            }
        }
    }

    if let Some(root) = &places.managed {
        for dir in subdirs(root) {
            if !has_v_prefix(&dir) {
                continue;
            }
            push_dir(&mut raw, &dir, NodeSource::Managed);
        }
    }

    for (index, exe) in path_nodes(places.path.as_deref(), windows)
        .into_iter()
        .enumerate()
    {
        raw.push((exe, None, NodeSource::Path, index + 1));
    }

    let mut found: Vec<NodeInstall> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (exe, hint, source, path_rank) in raw {
        let key = path_key(&exe, windows);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let version = hint
            .or_else(|| version_from_path(&exe))
            .or_else(|| probe(&exe));
        found.push(NodeInstall {
            exe,
            version,
            source,
            path_rank,
        });
    }
    found.sort_by_key(|install| {
        (
            install.version.is_none(),
            std::cmp::Reverse(install.version),
        )
    });
    found
}

/// 描述指定的 node 可执行文件（例如用户输入的路径）：版本先取自所在目录名，解析不到时调用
/// `probe`；来源记为 `PATH` 之外的自定义文件，不参与自动选择里的 PATH 优先级。
pub(crate) fn describe(exe: &Path, probe: &mut dyn FnMut(&Path) -> Option<Version>) -> NodeInstall {
    let version = version_from_path(exe).or_else(|| probe(exe));
    NodeInstall {
        exe: exe.to_path_buf(),
        version,
        source: NodeSource::Path,
        path_rank: 0,
    }
}

/// 从可执行文件所在目录名解析版本：`.../v16.20.2/node.exe`、`.../v16.20.2/bin/node`。
pub(crate) fn version_from_path(exe: &Path) -> Option<Version> {
    let dir = exe.parent()?;
    let name = dir.file_name().and_then(OsStr::to_str);
    if let Some(version) = name.and_then(semver::parse) {
        return Some(version);
    }
    if name.is_some_and(|name| matches!(name, "bin" | "installation")) {
        return dir
            .parent()?
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(semver::parse);
    }
    None
}

/// 比较路径用的规范键：解析符号链接；Windows 上忽略大小写。
pub(crate) fn path_key(path: &Path, windows: bool) -> String {
    let real = winc_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = real.to_string_lossy().into_owned();
    match windows {
        true => text.to_ascii_lowercase(),
        false => text,
    }
}

/// 解析 `node --version` 的输出（如 `v16.20.2`）。
pub(crate) fn parse_probe_output(output: &str) -> Option<Version> {
    output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .and_then(semver::parse)
}

/// 运行 `node --version` 取得版本；无法启动、退出失败或超过 [`PROBE_TIMEOUT`] 时返回 `None`。
pub(crate) fn probe_version(exe: &Path) -> Option<Version> {
    let mut command = Command::new(exe);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    parse_probe_output(&text)
}

/// 目录 `dir` 中的 node 可执行文件：Windows 上为 `node.exe`（版本目录或 `bin` 下），其他平台
/// 为 `bin/node`（或版本目录下的 `node`）。
fn exe_in(dir: &Path, windows: bool) -> Option<PathBuf> {
    let candidates = if windows {
        [dir.join("node.exe"), dir.join("bin").join("node.exe")]
    } else {
        [dir.join("bin").join("node"), dir.join("node")]
    };
    candidates.into_iter().find(|exe| fs::is_file(exe))
}

/// 目录 `dir` 的直接子目录，按名字排列。
fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.kind.is_dir())
        .map(|entry| entry.path())
        .collect();
    dirs.sort();
    dirs
}

fn has_v_prefix(dir: &Path) -> bool {
    dir.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.starts_with(['v', 'V']))
}

/// `PATH` 中的 node，按 `PATH` 的顺序；Windows 上跳过应用商店的占位程序（`WindowsApps`）。
fn path_nodes(path: Option<&OsStr>, windows: bool) -> Vec<PathBuf> {
    let Some(path) = path else {
        return Vec::new();
    };
    let names: &[&str] = if windows { &["node.exe"] } else { &["node"] };
    let dirs = std::env::split_paths(path).filter(|dir| {
        !windows
            || !dir
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains("windowsapps")
    });
    (dirs.flat_map(|dir| names.iter().map(move |name| dir.join(name))))
        .filter(|exe| fs::is_file(exe))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().expect("parent")).expect("create dirs");
        fs::write(path, b"").expect("write file");
    }

    fn version(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    #[test]
    fn discovers_versions_from_managers_path_and_managed_dirs_deduped_and_sorted() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();
        let nvm = root.join("nvm");
        let volta = root.join("volta");
        let managed = root.join("managed");
        let path_bin = root.join("pathbin");
        let path_exe = path_bin.join("node");
        let nvm_exe = nvm
            .join("versions")
            .join("node")
            .join("v16.20.2")
            .join("bin")
            .join("node");
        let volta_exe = volta
            .join("tools")
            .join("image")
            .join("node")
            .join("20.11.0")
            .join("bin")
            .join("node");
        let managed_exe = managed.join("v18.19.0").join("bin").join("node");
        touch(&path_exe);
        touch(&nvm_exe);
        touch(&volta_exe);
        touch(&managed_exe);
        // PATH 中第二个目录与 nvm 的 bin 相同：去重后只保留先发现的 nvm 安装。
        let path = std::env::join_paths([
            path_bin.clone(),
            nvm.join("versions")
                .join("node")
                .join("v16.20.2")
                .join("bin"),
        ])
        .expect("join path");
        let places = Places {
            home: None,
            path: Some(path),
            nvm: Some(nvm),
            nvm_windows: None,
            fnm: None,
            volta: Some(volta),
            jetbrains: Vec::new(),
            managed: Some(managed),
            windows: false,
        };
        let mut probed = Vec::new();
        let mut probe = |exe: &Path| {
            probed.push(exe.to_path_buf());
            Some(version(21, 0, 0))
        };
        let found = installations(&places, &mut probe);
        assert_eq!(probed.as_slice(), std::slice::from_ref(&path_exe));
        let exes: Vec<&Path> = found.iter().map(|install| install.exe.as_path()).collect();
        assert_eq!(
            exes,
            [
                path_exe.as_path(),
                volta_exe.as_path(),
                managed_exe.as_path(),
                nvm_exe.as_path(),
            ]
        );
        assert_eq!(found[0].source, NodeSource::Path);
        assert_eq!(found[0].path_rank, 1);
        assert_eq!(found[0].version, Some(version(21, 0, 0)));
        assert_eq!(found[1].source, NodeSource::Volta);
        assert_eq!(found[1].version, Some(version(20, 11, 0)));
        assert_eq!(found[2].source, NodeSource::Managed);
        assert_eq!(found[2].version, Some(version(18, 19, 0)));
        assert_eq!(found[3].source, NodeSource::Nvm);
        assert_eq!(found[3].version, Some(version(16, 20, 2)));
    }
}
