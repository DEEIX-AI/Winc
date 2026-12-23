//! 格式化命令的拆分和占位符展开：命令不经过 shell，按空白拆成参数。

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

pub(in crate::tools) use winc_config::split_tool_command as split;
use winc_i18n::t;

use super::{FormatError, ToolPlace};

/// 占位符：被格式化文件的完整路径。
pub(super) const FILE: &str = "{file}";
/// 占位符：交给工具就地改写的临时文件，工具的结果从该文件读回。
pub(super) const TEMP_FILE: &str = "{temp-file}";
/// 占位符：文件所属 crate 的 Rust 版次（`edition`）。
pub(super) const RUST_EDITION: &str = "{rust-edition}";
/// 占位符：本机上 winc 可执行文件所在的目录。
pub(super) const WINC_DIR: &str = "{winc-dir}";

/// 仅在命令引用本机安装目录时查询。远端工具无法使用本机路径。
pub(super) fn winc_dir(args: &[String], place: &ToolPlace) -> Result<Option<PathBuf>, FormatError> {
    if !args.iter().any(|arg| arg.contains(WINC_DIR)) {
        return Ok(None);
    }
    if *place != ToolPlace::Local {
        return Err(FormatError::Failed(
            t!("format-command-winc-dir-remote").to_owned(),
        ));
    }
    let mut exe = std::env::current_exe().map_err(|e| {
        FormatError::Failed(t!("format-command-winc-dir-failed", error = e.to_string()))
    })?;
    exe.pop();
    Ok(Some(exe))
}

/// 展开 `arg` 中的占位符 [`FILE`]、[`TEMP_FILE`]、[`RUST_EDITION`] 和 [`WINC_DIR`]，结果仍是同一个参数。
///
/// 文件路径按 `OsStr` 原样放入（非 UTF-8 的路径也不改变），其中的空格等字符不会把参数拆开。
/// `edition` 为 `None` 时，`{rust-edition}` 展开为 `2021`；`temp` 为 `None` 时 `{temp-file}`
/// 原样保留。
pub(super) fn expand(
    arg: &str,
    file: &Path,
    temp: Option<&Path>,
    edition: Option<&str>,
    winc_dir: Option<&Path>,
) -> OsString {
    let mut out = OsString::new();
    let mut rest = arg;

    loop {
        let next = [FILE, TEMP_FILE, RUST_EDITION, WINC_DIR]
            .into_iter()
            .filter_map(|p| rest.find(p).map(|at| (at, p)))
            .min();
        let Some((at, placeholder)) = next else {
            out.push(rest);
            return out;
        };

        out.push(&rest[..at]);
        match placeholder {
            FILE => out.push(file),
            TEMP_FILE => out.push(temp.map_or(OsStr::new(TEMP_FILE), Path::as_os_str)),
            WINC_DIR => out.push(winc_dir.map_or(OsStr::new(WINC_DIR), Path::as_os_str)),
            _ => out.push(edition.unwrap_or("2021")),
        }
        rest = &rest[at + placeholder.len()..];
    }
}

#[cfg(test)]
mod tests;
