//! 在 `PATH` 上查找 agent 的程序。辅助进程从 Winc 继承登录 shell 的环境，`PATH` 与用户在终端里
//! 看到的一致。

use std::path::{Path, PathBuf};

/// 返回启动 `program` 时应给出的路径：`program` 带有目录时原样使用，否则在 `PATH` 的各个目录中查找。
/// 找不到时为 `None`。
pub fn program(name: &str) -> Option<PathBuf> {
    if name.contains(['/', '\\']) {
        return is_program(Path::new(name)).then(|| PathBuf::from(name));
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .find_map(|dir| candidates(&dir, name).find(|candidate| is_program(candidate)))
}

/// `dir` 里名为 `name` 的程序的候选，按尝试的先后。先试带扩展名的：同一个目录里常有一个同名、
/// 没有扩展名的 shell 脚本，它在 Windows 上启动不起来。
#[cfg(windows)]
fn candidates(dir: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    const DEFAULT: &str = ".COM;.EXE;.BAT;.CMD";
    let pattern = std::env::var("PATHEXT").unwrap_or_else(|_| DEFAULT.to_owned());
    let names: Vec<String> = pattern
        .split(';')
        .map(|ext| ext.trim().trim_start_matches('.'))
        .filter(|ext| !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|ext| format!("{name}.{ext}"))
        .collect();
    names
        .into_iter()
        .map(move |name| dir.join(name))
        .chain(std::iter::once(dir.join(name)))
}

/// `dir` 里名为 `name` 的程序的候选。
#[cfg(not(windows))]
fn candidates(dir: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    std::iter::once(dir.join(name))
}

/// 路径是否是一个可以直接启动的文件。
fn is_program(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 带有目录的程序原样返回；`PATH` 上找不到的程序为 `None`。
    #[test]
    fn explicit_paths_and_missing_programs() {
        assert_eq!(program("no-such-dir/no-such-program"), None);
        assert_eq!(
            program("./no-such-dir/no-such-program"),
            None,
            "不存在的路径不作程序"
        );
        assert_eq!(program("winc-agent-no-such-program-7f3a"), None);
    }
}
