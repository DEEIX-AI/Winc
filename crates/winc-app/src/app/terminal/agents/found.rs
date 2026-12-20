//! 找出本机已安装的 AI 编程助理 CLI：在 `PATH` 中查找已知的几个启动指令。
//!
//! 只检查文件是否存在，不执行。

#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：在本机的 PATH 中查找已安装的助理"
)]

use std::ffi::OsStr;
use std::path::PathBuf;

/// 已知的助理 CLI 及其启动指令。
struct Known {
    name: &'static str,
    command: &'static str,
}

const KNOWN: &[Known] = &[
    Known {
        name: "Claude Code",
        command: "claude",
    },
    Known {
        name: "Codex",
        command: "codex",
    },
    Known {
        name: "Google Antigravity",
        command: "agy",
    },
    Known {
        name: "Grok",
        command: "grok",
    },
    Known {
        name: "opencode",
        command: "opencode",
    },
];

/// 在 `PATH` 中找到的一个助理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Agent {
    /// 显示名字，例如 `Claude Code`。
    pub(crate) name: &'static str,
    /// 启动指令，例如 `claude`。
    pub(crate) command: &'static str,
    /// 可执行文件的完整路径。
    pub(crate) path: PathBuf,
}

/// 按 [`KNOWN`] 的顺序，在 `path`（环境变量 `PATH` 的值）中查找已安装的助理。
pub(crate) fn agents(path: Option<&OsStr>) -> Vec<Agent> {
    let Some(path) = path else {
        return Vec::new();
    };
    let dirs: Vec<PathBuf> = std::env::split_paths(path).collect();
    KNOWN
        .iter()
        .filter_map(|known| {
            let file = find_in(&dirs, known.command)?;
            Some(Agent {
                name: known.name,
                command: known.command,
                path: file,
            })
        })
        .collect()
}

/// 在 `dirs` 中找 `name`；Windows 上额外按常见的包装脚本后缀查找。
fn find_in(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) {
        vec![
            name.to_owned(),
            format!("{name}.cmd"),
            format!("{name}.exe"),
        ]
    } else {
        vec![name.to_owned()]
    };
    dirs.iter().find_map(|dir| {
        names
            .iter()
            .map(|n| dir.join(n))
            .find(|candidate| candidate.is_file())
    })
}

#[cfg(test)]
mod tests;
