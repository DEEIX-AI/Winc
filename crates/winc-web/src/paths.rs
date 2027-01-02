//! 远端路径：相对路径校验、真实路径解析（resolve）与根边界判断。

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use winc_backend::Target;
use winc_backend::remote::{self, Exec};

use crate::error::ApiError;

/// 解析真实路径的等待时限。
pub const RESOLVE_TIMEOUT: Duration = Duration::from_secs(20);

/// 在远端由 `sh -c` 运行的真实路径解析脚本（与 Winc 桌面端
/// `winc-app/src/app/remote/path.rs` 的 `RESOLVE` 一致，来自同一 GPL-3.0-or-later 代码库）。
///
/// 参数是用户给出的路径（这里总是远端绝对 wire 路径）；先输出以 NUL 分隔的主目录，再输出解析结果。
/// 退出码：`0` 是目录，`4` 是文件（真实父目录 + 名字），`3` 是不存在（主目录、目标、最近存在的上级）。
pub const RESOLVE_SCRIPT: &str = concat!(
    r#"p=$1; case $p in ""|"~") p=. ;; "~/"*) p=${p#"~/"} ;; esac; "#,
    r#"if [ -n "$HOME" ] && cd -P 2>/dev/null; then h=$PWD; printf '%s\0' "$h"; "#,
    r#"else cd / || exit 1; h=/; printf '\0'; fi; "#,
    r#"if [ -f "$p" ]; then cd -- "$(dirname -- "$p")" || exit 1; "#,
    r#"printf '%s/%s\n' "$(pwd -P)" "$(basename -- "$p")"; exit 4; fi; "#,
    r#"if [ -e "$p" ]; then cd -- "$p" && pwd -P; exit; fi; "#,
    r#"case $p in /*) w=$p ;; *) w=$h/$p ;; esac; printf '%s\n%s\n' "$h" "$w"; "#,
    r#"while [ ! -d "$p" ]; do p=$(dirname -- "$p"); done; "#,
    r#"cd -- "$p" 2>/dev/null || cd 2>/dev/null || cd /; pwd -P; exit 3"#,
);

/// 真实路径解析结果的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveKind {
    /// 存在的目录。
    Dir,
    /// 存在的文件（或指向文件的链接）。
    File,
    /// 不存在。
    Missing,
}

/// 一次真实路径解析的结果。
#[derive(Debug, Clone)]
pub struct Resolved {
    /// 结果种类。
    pub kind: ResolveKind,
    /// `Dir`/`File` 时为真实路径；`Missing` 时为最近存在的上级目录的真实路径。
    pub path: Vec<u8>,
}

/// 把 wire 路径字节转换为本机路径（本机主机使用）。
#[cfg(unix)]
pub fn wire_to_local(wire: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(wire))
}

/// 把 wire 路径字节转换为本机路径（非 Unix 回退）。
#[cfg(not(unix))]
pub fn wire_to_local(wire: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(wire).into_owned())
}

/// 把本机路径转换为 wire 路径字节。
#[cfg(unix)]
pub fn local_to_wire(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

/// 把本机路径转换为 wire 路径字节（非 Unix 回退）。
#[cfg(not(unix))]
pub fn local_to_wire(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}

/// 规范化本机真实路径（解析符号链接）。
#[allow(
    clippy::disallowed_methods,
    reason = "网关部署在 Linux，不涉及 Windows 的 \\\\?\\ 前缀处理"
)]
pub fn local_canonicalize(path: &Path) -> io::Result<PathBuf> {
    std::fs::canonicalize(path)
}

/// 在本机解析绝对 wire 路径的真实路径（语义同远端 `resolve`）。
///
/// # Errors
///
/// 路径不是绝对路径、没有权限或文件系统错误时返回错误。
pub fn resolve_local(wire: &[u8]) -> Result<Resolved, ApiError> {
    let path = wire_to_local(wire);
    if !path.is_absolute() {
        return Err(ApiError::invalid("本机路径必须是绝对路径"));
    }
    match local_canonicalize(&path) {
        Ok(real) => {
            let meta = std::fs::metadata(&real).map_err(|error| ApiError::from_io(&error))?;
            let kind = if meta.is_dir() {
                ResolveKind::Dir
            } else {
                ResolveKind::File
            };
            Ok(Resolved {
                kind,
                path: local_to_wire(&real),
            })
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut current: &Path = &path;
            let nearest = loop {
                if let Some(parent) = current.parent() {
                    if let Ok(real) = local_canonicalize(parent) {
                        break real;
                    }
                    current = parent;
                } else {
                    break PathBuf::from("/");
                }
            };
            Ok(Resolved {
                kind: ResolveKind::Missing,
                path: local_to_wire(&nearest),
            })
        }
        Err(error) => Err(ApiError::from_io(&error)),
    }
}

/// 按主机类型解析真实路径：远端走 `resolve` 脚本，本机直接规范化。
///
/// # Errors
///
/// 主机未连接、路径不存在或解析失败时返回错误。
pub fn resolve_in(info: &crate::remote::ConnectionInfo, wire: &[u8]) -> Result<Resolved, ApiError> {
    match &info.target {
        Some(target) => resolve_wire(target, wire),
        None => resolve_local(wire),
    }
}

/// 绝对 wire 路径的父目录；根目录没有父目录。
pub fn parent_wire(path: &[u8]) -> Option<Vec<u8>> {
    if path.len() <= 1 {
        return None;
    }
    let position = path.iter().rposition(|&b| b == b'/')?;
    if position == 0 {
        Some(b"/".to_vec())
    } else {
        Some(path[..position].to_vec())
    }
}

/// 校验浏览器提交的相对根目录路径。
///
/// 拒绝绝对路径、NUL、空段、`.`、`..` 与超长路径。
///
/// # Errors
///
/// 路径非法时返回 400。
pub fn validate_rel(input: &str, allow_empty: bool) -> Result<(), ApiError> {
    if input.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(ApiError::invalid("路径不能为空"))
        };
    }
    if input.len() > 4096 {
        return Err(ApiError::invalid("路径过长"));
    }
    if input.starts_with('/') {
        return Err(ApiError::invalid("路径必须是相对根目录的 POSIX 路径"));
    }
    if input.contains('\0') {
        return Err(ApiError::invalid("路径不能包含 NUL"));
    }
    if input.ends_with('/') {
        return Err(ApiError::invalid("路径不能以 / 结尾"));
    }
    for segment in input.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(ApiError::invalid("路径不能包含空段、. 或 .."));
        }
    }
    Ok(())
}

/// 把相对路径接到远端绝对 wire 路径后面（`root` 已规范化，`rel` 已通过 [`validate_rel`]）。
pub fn join_wire(root: &[u8], rel: &str) -> Vec<u8> {
    if rel.is_empty() {
        return root.to_vec();
    }
    let mut out = Vec::with_capacity(root.len() + 1 + rel.len());
    out.extend_from_slice(root);
    if root != b"/" {
        out.push(b'/');
    }
    out.extend_from_slice(rel.as_bytes());
    out
}

/// `path` 等于 `root` 或位于 `root` 之下时，返回它相对于 `root` 的部分（等于时为 `Some(b"")`）。
///
/// 按路径分段比较，`/a/bc` 不在 `/a/b` 之下。两边的绝对路径都应是协议写法（以 `/` 开头、无末尾 `/`，
/// 根为 `/`）。
pub fn rel_under<'a>(path: &'a [u8], root: &[u8]) -> Option<&'a [u8]> {
    if root == b"/" {
        if path == b"/" {
            return Some(b"");
        }
        return path.strip_prefix(b"/");
    }
    if path == root {
        return Some(b"");
    }
    path.strip_prefix(root)?.strip_prefix(b"/")
}

/// `path` 严格位于 `root` 之内（不等于 `root` 本身）。
pub fn strict_inside(path: &[u8], root: &[u8]) -> bool {
    matches!(rel_under(path, root), Some(rel) if !rel.is_empty())
}

/// 相对路径（或相对部分）中是否经过 `.git` 目录（忽略大小写，同 Winc 的策略）。
pub fn touches_git(rel: &[u8]) -> bool {
    rel.split(|&b| b == b'/')
        .any(|segment| segment.eq_ignore_ascii_case(b".git"))
}

/// 把已校验的非空相对路径拆成 `(父目录相对路径, 最后一段)`；顶层条目父目录为空字符串。
pub fn split_parent(rel: &str) -> (&str, &str) {
    match rel.rsplit_once('/') {
        Some((parent, leaf)) => (parent, leaf),
        None => ("", rel),
    }
}

/// 在远端解析 `wire_arg` 的真实路径。
///
/// Unix 远端运行 [`RESOLVE_SCRIPT`]（原始字节传参，不受非 UTF-8 名称影响）；Windows 远端运行
/// `winc-server resolve`。网关 v1 仅接受 POSIX 远端为主，Windows 分支保留以兼容。
///
/// # Errors
///
/// 主机未连接、超时或远端解析失败时返回错误。
pub fn resolve_wire(target: &Target, wire_arg: &[u8]) -> Result<Resolved, ApiError> {
    let connection = remote::connection_to(target)
        .and_then(|weak| weak.upgrade())
        .ok_or_else(|| ApiError::not_connected("主机尚未连接"))?;
    let host = connection.host();
    let exec = if host.is_windows() {
        Exec::this_server().arg("resolve").arg(wire_arg)
    } else {
        Exec::new("sh")
            .arg("-c")
            .arg(RESOLVE_SCRIPT)
            .arg("winc")
            .arg(wire_arg)
    };
    let deadline = Instant::now() + RESOLVE_TIMEOUT;
    let cancel = || Instant::now() >= deadline;
    let output = connection
        .exec_at_root(exec, &cancel)
        .map_err(|error| ApiError::from_io(&error))?;
    let Some(code) = output.code else {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "internal",
            "真实路径解析被信号中止",
            true,
            None,
        ));
    };
    let rest: &[u8] = if host.is_windows() {
        &output.stdout
    } else {
        match output.stdout.iter().position(|&b| b == 0) {
            Some(pos) => &output.stdout[pos + 1..],
            None => return Err(ApiError::internal("真实路径解析输出缺少分隔符")),
        }
    };
    let mut text = rest;
    while text.last() == Some(&b'\n') {
        text = &text[..text.len() - 1];
    }
    let lines: Vec<&[u8]> = text.split(|&b| b == b'\n').collect();
    match code {
        0 => Ok(Resolved {
            kind: ResolveKind::Dir,
            path: lines.first().copied().unwrap_or_default().to_vec(),
        }),
        4 => Ok(Resolved {
            kind: ResolveKind::File,
            path: lines.first().copied().unwrap_or_default().to_vec(),
        }),
        3 => {
            let nearest = lines
                .get(2)
                .or_else(|| lines.last())
                .copied()
                .unwrap_or_default()
                .to_vec();
            Ok(Resolved {
                kind: ResolveKind::Missing,
                path: nearest,
            })
        }
        _ => Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "internal",
            format!(
                "真实路径解析失败（退出码 {code}）：{}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
            false,
            None,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_rel_rejects_bad_paths() {
        assert!(validate_rel("", true).is_ok());
        assert!(validate_rel("", false).is_err());
        assert!(validate_rel("src/main.rs", false).is_ok());
        assert!(validate_rel("中文/文件.txt", false).is_ok());
        for bad in [
            "/etc/passwd",
            "a/../b",
            "..",
            ".",
            "a//b",
            "a/",
            "a\0b",
            "./a",
            "a/./b",
        ] {
            assert!(validate_rel(bad, false).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn join_and_relative_are_segment_aware() {
        assert_eq!(join_wire(b"/srv/app", ""), b"/srv/app");
        assert_eq!(
            join_wire(b"/srv/app", "src/main.rs"),
            b"/srv/app/src/main.rs"
        );
        assert_eq!(join_wire(b"/", "tmp"), b"/tmp");
        assert_eq!(rel_under(b"/srv/app", b"/srv/app"), Some(&b""[..]));
        assert_eq!(rel_under(b"/srv/app/src", b"/srv/app"), Some(&b"src"[..]));
        assert_eq!(rel_under(b"/srv/apple", b"/srv/app"), None);
        assert_eq!(rel_under(b"/srv", b"/srv/app"), None);
        assert_eq!(rel_under(b"/", b"/"), Some(&b""[..]));
        assert_eq!(rel_under(b"/etc", b"/"), Some(&b"etc"[..]));
        assert!(!strict_inside(b"/srv/app", b"/srv/app"));
        assert!(strict_inside(b"/srv/app/src", b"/srv/app"));
    }

    #[test]
    fn git_check_and_split_parent() {
        assert!(touches_git(b"a/.git/config"));
        assert!(touches_git(b".GIT/hooks"));
        assert!(touches_git(b".git"));
        assert!(!touches_git(b"src/github.rs"));
        assert_eq!(split_parent("a/b/c.txt"), ("a/b", "c.txt"));
        assert_eq!(split_parent("top.txt"), ("", "top.txt"));
    }
}
