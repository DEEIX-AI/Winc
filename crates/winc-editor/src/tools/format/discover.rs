//! 选项的 `discover`：在项目所在的主机上按文件模式与程序名模式列出已有的文件，不运行程序。

use std::path::{Path, PathBuf};

use winc_backend::fs::Metadata;
use winc_backend::host_path;
use winc_config::plugin::{MAX_DISCOVERED, glob_matches};

use super::{Formatter, ToolPlace};
use crate::tools::shell::Cancel;

/// 文件模式中间各段最多展开的目录数，多出的不再查看。
const MAX_SCANNED: usize = 1000;

/// 一次查找的结果。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Listed {
    /// 找到的文件在该主机上的路径，按模式的顺序排列，去掉重复，最多
    /// [`MAX_DISCOVERED`] 项。
    pub values: Vec<String>,
    /// 当前值是绝对路径或以 `~/` 开头时它是否仍是一个文件，其余情况和无法检查时为 `None`。
    pub stored: Option<bool>,
}

impl Formatter {
    /// 在 `place` 上列出与文件模式 `files` 或 `PATH` 中程序名模式 `names` 相符的文件，并检查
    /// 当前值 `stored`。
    ///
    /// `dir` 是该位置上的项目目录，没有项目时为主目录，文件模式相对于它，以 `~/` 开头时相对于
    /// 该位置上用户的主目录。`cancel` 取消后尽快返回。要访问文件或等待远端应答，在后台线程
    /// 调用。
    pub fn discover_files(
        &self,
        place: &ToolPlace,
        dir: &Path,
        (files, names): (&[String], &[String]),
        stored: &str,
        cancel: &Cancel,
    ) -> Listed {
        let host = Host::new(place, dir);
        let mut found = Vec::new();
        for pattern in files {
            let base = match pattern.strip_prefix("~/") {
                Some(rest) => host.home().map(|home| (home, rest)),
                None => Some((dir.to_path_buf(), pattern.as_str())),
            };
            if let Some((base, rest)) = base {
                host.expand(&base, rest, cancel, &mut found);
            }
        }
        if !names.is_empty() {
            for folder in host.path_dirs(self) {
                host.programs(&folder, names, cancel, &mut found);
            }
        }
        let mut values: Vec<String> = Vec::new();
        for path in found {
            let Some(value) = host.native(&path) else {
                continue;
            };
            if values.len() < MAX_DISCOVERED && !values.contains(&value) {
                values.push(value);
            }
        }
        let stored = (!cancel.is_cancelled())
            .then(|| host.is_file(stored))
            .flatten();
        Listed { values, stored }
    }
}

/// 查找所在的主机：位置与该位置上的项目目录。
struct Host<'a> {
    place: &'a ToolPlace,
    dir: &'a Path,
    /// 主机是 Windows：文件名不区分大小写，路径按 Windows 写法。
    windows: bool,
}

impl<'a> Host<'a> {
    fn new(place: &'a ToolPlace, dir: &'a Path) -> Self {
        let windows = place.plugin_windows();
        Self {
            place,
            dir,
            windows,
        }
    }

    /// 返回该主机上用户的主目录在本机的访问路径。
    fn home(&self) -> Option<PathBuf> {
        match self.place {
            ToolPlace::Local => std::env::home_dir(),
            ToolPlace::Wsl(_) => crate::wsl::home_dir(self.dir),
            ToolPlace::Remote(_) if self.windows => {
                let env = crate::remote_env::windows_env(self.dir)?;
                self.access(env.get("USERPROFILE")?)
            }
            ToolPlace::Remote(_) => crate::remote_env::home_dir(self.dir),
        }
    }

    /// 返回该主机上的绝对路径 `native` 在本机的访问路径，不是绝对路径时返回 `None`。
    fn access(&self, native: &str) -> Option<PathBuf> {
        match self.place {
            ToolPlace::Local => Path::new(native)
                .is_absolute()
                .then(|| PathBuf::from(native)),
            ToolPlace::Wsl(_) => {
                let at = crate::wsl::locate_here(self.dir)?;
                native.starts_with('/').then(|| at.windows_path(native))
            }
            ToolPlace::Remote(target) => {
                let wire = if self.windows {
                    host_path::from_windows_text(native)?
                } else {
                    native
                        .starts_with('/')
                        .then(|| native.as_bytes().to_vec())?
                };
                Some(winc_backend::virtual_path(target, &wire))
            }
        }
    }

    /// 返回访问路径 `path` 在该主机上的写法。
    fn native(&self, path: &Path) -> Option<String> {
        match self.place {
            ToolPlace::Local => path.to_str().map(str::to_owned),
            ToolPlace::Wsl(_) => Some(crate::wsl::locate_here(path)?.path),
            ToolPlace::Remote(_) => {
                let wire = winc_backend::locate(path)?.path;
                if self.windows {
                    host_path::windows_text(&wire)
                } else {
                    String::from_utf8(wire).ok()
                }
            }
        }
    }

    /// 返回该主机上 `PATH` 的各目录在本机的访问路径，去掉重复。
    fn path_dirs(&self, formatter: &Formatter) -> Vec<PathBuf> {
        let dirs: Vec<PathBuf> = match self.place {
            ToolPlace::Local => {
                let shell = formatter.shell();
                shell.resolve();
                let path = shell.path_now().unwrap_or_default();
                std::env::split_paths(&path).collect()
            }
            ToolPlace::Wsl(distro) => {
                let path = crate::wsl::login_path(distro).unwrap_or_default();
                path.split(':').filter_map(|dir| self.access(dir)).collect()
            }
            ToolPlace::Remote(_) if self.windows => {
                let env = crate::remote_env::windows_env(self.dir).unwrap_or_default();
                let path = env.get("PATH").map_or("", String::as_str);
                path.split(';').filter_map(|dir| self.access(dir)).collect()
            }
            ToolPlace::Remote(_) => {
                let path = crate::remote_env::login_path(self.dir).unwrap_or_default();
                path.split(':').filter_map(|dir| self.access(dir)).collect()
            }
        };
        let mut unique: Vec<PathBuf> = Vec::new();
        for dir in dirs {
            if !dir.as_os_str().is_empty() && !unique.contains(&dir) {
                unique.push(dir);
            }
        }
        unique
    }

    /// 按文件模式 `pattern` 从目录 `base` 逐段展开，把存在的文件加到 `found`。
    fn expand(&self, base: &Path, pattern: &str, cancel: &Cancel, found: &mut Vec<PathBuf>) {
        let mut current = vec![base.to_path_buf()];
        for part in pattern.split(['/', '\\']) {
            let mut next = Vec::new();
            for dir in &current {
                if cancel.is_cancelled() || next.len() >= MAX_SCANNED {
                    break;
                }
                if part.contains(['*', '?']) {
                    let names = self.matching(dir, &[part], cancel);
                    next.extend(names.iter().map(|name| winc_backend::join(dir, name)));
                } else {
                    next.push(winc_backend::join(dir, part));
                }
            }
            next.truncate(MAX_SCANNED);
            current = next;
        }
        let metadata = winc_backend::fs::metadata_many(&current);
        let files = current.into_iter().zip(metadata);
        found.extend(files.filter_map(|(path, m)| m.ok()?.is_file().then_some(path)));
    }

    /// 把 `PATH` 目录 `dir` 中与程序名模式 `names` 相符的可执行文件加到 `found`。
    fn programs(&self, dir: &Path, names: &[String], cancel: &Cancel, found: &mut Vec<PathBuf>) {
        let patterns: Vec<&str> = names.iter().map(String::as_str).collect();
        let paths: Vec<PathBuf> = (self.matching(dir, &patterns, cancel).iter())
            .map(|name| winc_backend::join(dir, name))
            .collect();
        let metadata = winc_backend::fs::metadata_many(&paths);
        let runnable = |m: &Metadata| m.is_file() && m.unix.is_none_or(|u| u.mode & 0o111 != 0);
        let files = paths.into_iter().zip(metadata);
        found.extend(files.filter_map(|(path, m)| runnable(&m.ok()?).then_some(path)));
    }

    /// 返回目录 `dir` 中与 `patterns` 之一相符的名字，按名字排序。以 `.` 开头的名字只与以
    /// `.` 开头的模式相符。
    fn matching(&self, dir: &Path, patterns: &[&str], cancel: &Cancel) -> Vec<String> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let Ok(entries) = winc_backend::fs::read_dir(dir) else {
            return Vec::new();
        };
        let matches = |name: &str| {
            patterns.iter().any(|pattern| {
                (pattern.starts_with('.') || !name.starts_with('.'))
                    && glob_matches(pattern, name, self.windows)
            })
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok()?.name.into_string().ok())
            .filter(|name| matches(name))
            .collect();
        names.sort();
        names.truncate(MAX_SCANNED);
        names
    }

    /// 当前值 `value` 是绝对路径或以 `~/` 开头时，返回它是否是一个文件。
    fn is_file(&self, value: &str) -> Option<bool> {
        let path = match value.strip_prefix("~/") {
            Some(rest) => winc_backend::join(&self.home()?, rest),
            None => self.access(value)?,
        };
        match winc_backend::fs::metadata(path) {
            Ok(metadata) => Some(metadata.is_file()),
            Err(error) if winc_backend::fs::is_absent(&error) => Some(false),
            Err(_) => None,
        }
    }
}

#[cfg(test)]
mod tests;
