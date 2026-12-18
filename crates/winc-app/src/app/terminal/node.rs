//! Node.js 版本：发现本机安装的版本、按项目配置自动解析，以及运行终端和命令时把选中的 Node
//! 放到 `PATH` 最前面。
//!
//! 用户可以为打开的这组目录选择一个 node 可执行文件（[`winc_config::Session::node`]），没有选择
//! 时按项目根目录的 `.nvmrc`、`.node-version`、`.tool-versions` 和 `package.json` 的
//! `engines.node` 自动解析（见 [`resolve`]）。远程主机和 WSL 发行版中的目录不使用本机的 Node。

pub(crate) mod download;
pub(crate) mod found;
pub(crate) mod nvmrc;
pub(crate) mod picker;
pub(crate) mod resolve;
pub(crate) mod semver;

pub(crate) use found::{NodeInstall, NodeSource, Places};
pub(crate) use resolve::{NodeResolution, NodeWarning};
pub(crate) use semver::Version;

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use winc_backend::fs;
use winc_i18n::t;

use super::helper::os_bytes;
use crate::app::App;
use crate::app::lifecycle::notice::NoticeKind;
use crate::app::workspace::picker::home_dir;

/// 一次解析中最多真实运行 `node --version` 的次数；其余的未知版本候选留到下次（成功的结果会
/// 缓存，下次不再重复运行）。
const PROBE_BUDGET: usize = 4;

/// 终端相关的 Node 状态：版本探测缓存、已提示过的警告与下载状态。
#[derive(Debug, Default)]
pub(crate) struct NodeState {
    /// `node --version` 的探测结果：可执行文件路径 → 版本（探测失败为 `None`）。
    pub(crate) probes: HashMap<PathBuf, Option<Version>>,
    /// 上一次提示过的警告文字；相同的警告不重复提示，警告消失后清空。
    pub(crate) warned: Option<String>,
    /// 可下载版本的索引与正在进行的下载。
    pub(crate) download: download::DownloadState,
}

impl App {
    /// 用户为打开的这组目录选择的 node 可执行文件；没有选择（自动）时为 `None`。
    pub(crate) fn chosen_node(&self) -> Option<PathBuf> {
        self.current_session()?.node.clone()
    }

    /// 为打开的这组目录选择 node 可执行文件，`None` 表示自动选择；写入现场。
    pub(in crate::app) fn choose_node(&mut self, node: Option<PathBuf>) {
        let Some(key) = self.session_key() else {
            return;
        };
        self.update_state(
            move |state| match state.sessions.iter_mut().find(|s| s.folder == key) {
                Some(session) => session.node = node,
                None => state.set_session(winc_config::Session {
                    folder: key,
                    node,
                    ..Default::default()
                }),
            },
        );
        self.terminal.node.warned = None;
    }

    /// 查找本机 Node 安装的位置与环境。
    pub(crate) fn node_places(&self) -> Places {
        let windows = cfg!(windows);
        let home = home_dir();
        let env_path = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let app_data = || {
            std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| {
                home.as_ref()
                    .map(|home| home.join("AppData").join("Roaming"))
            })
        };
        let nvm_windows = if windows {
            env_path("NVM_HOME").or_else(|| app_data().map(|dir| dir.join("nvm")))
        } else {
            None
        };
        let fnm = env_path("FNM_DIR").or_else(|| {
            if windows {
                app_data().map(|dir| dir.join("fnm"))
            } else {
                None
            }
        });
        let jetbrains = jetbrains_roots(home.as_deref(), windows);
        let path = self
            .format
            .formatter
            .shell()
            .path_now()
            .or_else(|| std::env::var_os("PATH"));
        Places {
            home,
            path,
            nvm: env_path("NVM_DIR"),
            nvm_windows,
            fnm,
            volta: env_path("VOLTA_HOME"),
            jetbrains,
            managed: found::managed_dir(),
            windows,
        }
    }

    /// 探测 node 可执行文件 `exe` 的版本（`node --version`），结果缓存；无法运行或超时为 `None`。
    pub(crate) fn node_probe(&mut self, exe: &Path) -> Option<Version> {
        if let Some(&cached) = self.terminal.node.probes.get(exe) {
            return cached;
        }
        let version = found::probe_version(exe);
        self.terminal.node.probes.insert(exe.to_path_buf(), version);
        version
    }

    /// 本机发现的 node 安装，按版本从高到低排列；目录名解析不出版本的候选在预算内探测一次。
    pub(crate) fn node_installations(&mut self) -> Vec<NodeInstall> {
        let places = self.node_places();
        let mut budget = PROBE_BUDGET;
        let mut probe = |exe: &Path| -> Option<Version> {
            if let Some(&cached) = self.terminal.node.probes.get(exe) {
                return cached;
            }
            if budget == 0 {
                return None;
            }
            budget -= 1;
            self.node_probe(exe)
        };
        found::installations(&places, &mut probe)
    }

    /// 为打开的目录解析实际使用的 node：显式选择优先，否则按根目录的 pin 文件与 `engines.node`
    /// 自动选择。远程主机和 WSL 发行版中的目录没有结果。
    pub(crate) fn node_resolution(&mut self) -> NodeResolution {
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return NodeResolution::none();
        };
        if winc_backend::is_remote(&root) || winc_editor::wsl::locate_here(&root).is_some() {
            return NodeResolution::none();
        }
        let windows = cfg!(windows);
        let pins = resolve::read_pins(&root);
        let mut installs = self.node_installations();
        let chosen = self.chosen_node();
        if let Some(chosen) = &chosen
            && fs::is_file(chosen)
            && !installs.iter().any(|install| {
                found::path_key(&install.exe, windows) == found::path_key(chosen, windows)
            })
        {
            let version = found::version_from_path(chosen).or_else(|| self.node_probe(chosen));
            installs.push(NodeInstall {
                exe: chosen.clone(),
                version,
                source: NodeSource::Path,
                path_rank: 0,
            });
        }
        resolve::resolve(chosen.as_deref(), &pins, &installs)
    }

    /// 在目录 `dir` 启动终端、运行配置或插件命令时，选中的 node 所在目录（放到 `PATH` 最前面）；
    /// `dir` 不在打开的目录中、在远程主机或 WSL 发行版中、或者找不到 node 时为 `None`。
    ///
    /// 解析出的警告与上一次不同时提示一次（见 [`App::note_node_warnings`]）。
    pub(crate) fn node_bin_for(&mut self, dir: &Path) -> Option<PathBuf> {
        if winc_backend::is_remote(dir) || winc_editor::wsl::locate_here(dir).is_some() {
            return None;
        }
        let root = self.editor.root()?.to_path_buf();
        if winc_backend::is_remote(&root) || winc_editor::wsl::locate_here(&root).is_some() {
            return None;
        }
        let folders = std::iter::once(root).chain(self.extra_folders());
        if !folders.into_iter().any(|folder| dir.starts_with(&folder)) {
            return None;
        }
        let resolution = self.node_resolution();
        self.note_node_warnings(&resolution.warnings);
        resolution
            .exe
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
    }

    fn note_node_warnings(&mut self, warnings: &[NodeWarning]) {
        if warnings.is_empty() {
            self.terminal.node.warned = None;
            return;
        }
        let message = warnings
            .iter()
            .map(warning_text)
            .collect::<Vec<_>>()
            .join(" ");
        if self.terminal.node.warned.as_deref() == Some(message.as_str()) {
            return;
        }
        self.terminal.node.warned = Some(message.clone());
        self.notify(NoticeKind::Warning, message);
    }
}

/// 警告在界面上的文字。
pub(crate) fn warning_text(warning: &NodeWarning) -> String {
    match warning {
        NodeWarning::PinMissing(pin) => t!("terminal-node-warn-pin-missing", pin = pin.clone()),
        NodeWarning::ChosenMissing(path) => {
            t!(
                "terminal-node-warn-chosen-missing",
                path = path.display().to_string()
            )
        }
        NodeWarning::EnginesMismatch { required, version } => t!(
            "terminal-node-warn-engines",
            version = version.to_string(),
            range = required.clone()
        ),
    }
}

/// 来源在界面上的文字：`PATH`、nvm、fnm、Volta、`JetBrains` 或 Winc。
pub(crate) fn source_label(source: NodeSource) -> &'static str {
    match source {
        NodeSource::Path => t!("terminal-node-source-path"),
        NodeSource::Nvm => t!("terminal-node-source-nvm"),
        NodeSource::Fnm => t!("terminal-node-source-fnm"),
        NodeSource::Volta => t!("terminal-node-source-volta"),
        NodeSource::JetBrains => t!("terminal-node-source-jetbrains"),
        NodeSource::Managed => t!("terminal-node-source-managed"),
    }
}

/// `JetBrains` 各平台产品目录的父目录：其下 `<产品>/node/versions/<版本>` 是 IDE 自带的 Node。
fn jetbrains_roots(home: Option<&Path>, windows: bool) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if windows {
        if let Some(dir) = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| home.map(|home| home.join("AppData").join("Roaming")))
        {
            roots.push(dir.join("JetBrains"));
        }
        if let Some(dir) = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| home.map(|home| home.join("AppData").join("Local")))
        {
            roots.push(dir.join("JetBrains"));
        }
    } else if cfg!(target_os = "macos") {
        if let Some(home) = home {
            roots.push(
                home.join("Library")
                    .join("Application Support")
                    .join("JetBrains"),
            );
            roots.push(home.join("Library").join("Caches").join("JetBrains"));
        }
    } else if let Some(home) = home {
        roots.push(home.join(".config").join("JetBrains"));
        roots.push(home.join(".cache").join("JetBrains"));
        roots.push(home.join(".local").join("share").join("JetBrains"));
    }
    roots
}

/// 把目录 `bin` 放到传给终端的环境变量 `env` 中的 `PATH` 最前面（Windows 上键名不区分大小写）；
/// 没有 `PATH` 时新建。`bin` 已经在第一个位置时不重复添加。
pub(crate) fn prepend_path(env: &mut Vec<(Vec<u8>, Vec<u8>)>, bin: &Path, windows: bool) {
    let separator = if windows { b';' } else { b':' };
    let bin = os_bytes(bin.as_os_str());
    let at = env.iter().position(|(key, _)| match windows {
        true => key.eq_ignore_ascii_case(b"PATH"),
        false => key.as_slice() == b"PATH",
    });
    let Some(at) = at else {
        env.push((b"PATH".to_vec(), bin));
        return;
    };
    let old = &env[at].1;
    if old
        .split(|&byte| byte == separator)
        .next()
        .is_some_and(|first| same_path_bytes(first, &bin, windows))
    {
        return;
    }
    let mut value = Vec::with_capacity(bin.len() + 1 + old.len());
    value.extend_from_slice(&bin);
    if !old.is_empty() {
        value.push(separator);
        value.extend_from_slice(old);
    }
    env[at].1 = value;
}

fn same_path_bytes(a: &[u8], b: &[u8], windows: bool) -> bool {
    match windows {
        true => a.eq_ignore_ascii_case(b),
        false => a == b,
    }
}

/// 与 [`prepend_path`] 相同，作用于 `Command::env` 的 `OsStr` 路径值：把 `bin` 放到 `path` 的
/// 最前面；`path` 为 `None` 时结果只有 `bin`。
pub(crate) fn prepend_path_os(path: Option<&OsStr>, bin: &Path, windows: bool) -> OsString {
    let existing: Vec<PathBuf> = path
        .map(|path| std::env::split_paths(path).collect())
        .unwrap_or_default();
    if let Some(first) = existing.first()
        && same_path_os(first.as_os_str(), bin.as_os_str(), windows)
    {
        return path.unwrap_or_default().to_os_string();
    }
    let separator: &OsStr = if windows {
        OsStr::new(";")
    } else {
        OsStr::new(":")
    };
    let mut value = bin.as_os_str().to_os_string();
    for entry in existing
        .iter()
        .filter(|entry| !entry.as_os_str().is_empty())
    {
        value.push(separator);
        value.push(entry.as_os_str());
    }
    value
}

fn same_path_os(a: &OsStr, b: &OsStr, windows: bool) -> bool {
    match windows {
        true => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
        false => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepend_path_handles_windows_case_insensitive_key() {
        let mut env = vec![
            (b"Path".to_vec(), b"C:\\Windows;C:\\Tools".to_vec()),
            (b"HOME".to_vec(), b"C:\\Users\\dev".to_vec()),
        ];
        prepend_path(&mut env, Path::new("C:\\node\\v16.20.2"), true);
        assert_eq!(
            env[0],
            (
                b"Path".to_vec(),
                b"C:\\node\\v16.20.2;C:\\Windows;C:\\Tools".to_vec()
            )
        );
        // 已经在第一个位置时不重复添加。
        prepend_path(&mut env, Path::new("c:\\NODE\\v16.20.2"), true);
        assert_eq!(
            env[0].1,
            b"C:\\node\\v16.20.2;C:\\Windows;C:\\Tools".to_vec()
        );

        let mut unix = vec![(b"PATH".to_vec(), b"/usr/bin".to_vec())];
        prepend_path(&mut unix, Path::new("/opt/node/bin"), false);
        assert_eq!(unix[0].1, b"/opt/node/bin:/usr/bin".to_vec());

        let os_path = prepend_path_os(
            Some(OsStr::new("C:\\Windows;C:\\Tools")),
            Path::new("C:\\node\\v16.20.2"),
            true,
        );
        assert_eq!(
            os_path,
            OsString::from("C:\\node\\v16.20.2;C:\\Windows;C:\\Tools")
        );
        assert_eq!(
            prepend_path_os(None, Path::new("/opt/node/bin"), false),
            OsString::from("/opt/node/bin")
        );
    }
}
