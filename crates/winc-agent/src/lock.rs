//! Claude Code 的 lock 文件：CLI 启动后按它找到 IDE 的端口和鉴权值。

use std::io;
#[cfg(unix)]
use std::io::Write as _;
use std::path::{Path, PathBuf};

use winc_config::Json;

/// 返回 Claude Code 的配置目录；无法确定用户目录时返回 `None`。
///
/// 与 CLI 一致：设置了 `CLAUDE_CONFIG_DIR` 时用它，否则是用户目录下的 `.claude`。
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(name).map(|home| PathBuf::from(home).join(".claude"))
}

/// 写入 `<dir>/ide/<port>.lock`，返回文件路径。
///
/// # Errors
///
/// 无法创建目录或写文件时返回错误。
pub fn write(dir: &Path, port: u16, token: &str, folders: &[PathBuf]) -> io::Result<PathBuf> {
    let dir = dir.join("ide");
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let path = dir.join(format!("{port}.lock"));
    let folders = Json::Array(
        folders
            .iter()
            .map(|folder| Json::String(folder.to_string_lossy().into_owned()))
            .collect(),
    );
    let lock = Json::object([
        ("pid", Json::Number(std::process::id() as f64)),
        ("workspaceFolders", folders),
        ("ideName", Json::String("Winc".into())),
        ("transport", Json::String("ws".into())),
        ("runningInWindows", Json::Bool(cfg!(windows))),
        ("authToken", Json::String(token.into())),
    ])
    .compact();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(lock.as_bytes())?;
    }
    #[cfg(not(unix))]
    std::fs::write(&path, lock)?;
    Ok(path)
}
