//! 检查插件命令生成的文件并决定打开方式。

use std::collections::VecDeque;

use super::*;

pub(super) enum OutputFile {
    Editor(PathBuf, Box<winc_editor::Opened>),
    External(PathBuf),
    Error(String),
}

impl OutputFile {
    pub(super) fn read(base: &Path, relative: &str) -> Self {
        let path = winc_backend::join(base, relative);
        let display = || winc_backend::display(&path).unwrap_or_else(|| path.display().to_string());
        let resolved = match output_path(base, relative) {
            Ok(resolved) => resolved,
            Err(error) if fs::is_absent(&error) => {
                return Self::Error(t!(
                    "settings-plugin-command-output-missing",
                    path = display()
                ));
            }
            Err(error) => {
                return Self::Error(t!(
                    "settings-plugin-command-output-open-failed",
                    path = display(),
                    error = error.to_string()
                ));
            }
        };
        let opened = winc_editor::Document::read_any(&resolved);
        if opened.can_open_in_editor() {
            Self::Editor(path, Box::new(opened))
        } else if fs::is_file(&resolved) {
            Self::External(path)
        } else {
            Self::Error(t!(
                "settings-plugin-command-output-missing",
                path = display()
            ))
        }
    }
}

fn output_path(base: &Path, relative: &str) -> io::Result<PathBuf> {
    let outside = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            t!("settings-plugin-command-output-path"),
        )
    };
    let path = winc_backend::join(base, relative);
    let resolved = if let Some(at) = winc_backend::locate(base) {
        let root = std::str::from_utf8(&at.path).map_err(|_| outside())?;
        remote_output_path(base, root, relative)?
    } else {
        let resolved = winc_config::files::canonicalize(path)?;
        let base = winc_config::files::canonicalize(base)?;
        if !resolved.starts_with(base) {
            return Err(outside());
        }
        resolved
    };
    if fs::metadata(&resolved)?.kind.is_file() {
        Ok(resolved)
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

fn remote_output_path(base: &Path, root: &str, relative: &str) -> io::Result<PathBuf> {
    let outside = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            t!("settings-plugin-command-output-path"),
        )
    };
    let mut pending: VecDeque<String> = relative.split('/').map(str::to_owned).collect();
    let mut resolved = base.to_path_buf();
    let mut links = 0;
    while let Some(segment) = pending.pop_front() {
        match segment.as_str() {
            "" | "." => continue,
            ".." if resolved != base => {
                resolved.pop();
                continue;
            }
            ".." => return Err(outside()),
            _ => {}
        }
        let child = winc_backend::join(&resolved, &segment);
        if !fs::symlink_metadata(&child)?.is_symlink() {
            resolved = child;
            continue;
        }
        links += 1;
        if links > 40 {
            return Err(outside());
        }
        let target = fs::read_link(&child)?;
        let target = target.to_str().ok_or_else(outside)?;
        let target = if target.starts_with('/') {
            resolved = base.to_path_buf();
            if root == "/" {
                target
            } else {
                let tail = target.strip_prefix(root).ok_or_else(outside)?;
                if tail.is_empty() || tail.starts_with('/') {
                    tail
                } else {
                    return Err(outside());
                }
            }
        } else {
            target
        };
        for part in target.rsplit('/') {
            pending.push_front(part.to_owned());
        }
    }
    Ok(resolved)
}
