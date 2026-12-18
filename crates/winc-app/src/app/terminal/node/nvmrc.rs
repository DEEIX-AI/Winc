//! 把当前解析到的 Node 版本写入项目根目录的 `.nvmrc`。
//!
//! 只写打开的本地根目录，内容为 `{version}\n`（纯数字版本，不带 `v` 前缀）；现有内容已经相同时
//! 不再提供写入。

use std::io;
use std::path::{Path, PathBuf};

use winc_backend::fs;

use super::semver::Version;

/// 要写入的 `.nvmrc`：写入的根目录与版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    /// 写入的目录（打开的根目录）。
    pub(crate) root: PathBuf,
    /// 写入的版本。
    pub(crate) version: Version,
}

/// `.nvmrc` 的目标内容：`{version}\n`，`Version` 的显示不带 `v` 前缀。
pub(crate) fn target_contents(version: Version) -> String {
    format!("{version}\n")
}

/// 根目录 `root` 下的 `.nvmrc` 是否与 `version` 的目标内容不同（不存在也算不同）。
pub(crate) fn needs_write(root: &Path, version: Version) -> bool {
    let path = root.join(".nvmrc");
    if !fs::is_file(&path) {
        return true;
    }
    match fs::read_to_string(&path) {
        Ok(existing) => existing != target_contents(version),
        Err(_) => true,
    }
}

/// 根目录 `root` 是否需要为 `version` 提供「写入 .nvmrc」操作；版本未知或内容已一致时为 `None`。
pub(crate) fn target(root: &Path, version: Option<Version>) -> Option<Target> {
    let version = version?;
    needs_write(root, version).then(|| Target {
        root: root.to_path_buf(),
        version,
    })
}

/// 把 `version` 写入 `<root>/.nvmrc`。
pub(crate) fn write(root: &Path, version: Version) -> io::Result<()> {
    fs::write(root.join(".nvmrc"), target_contents(version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::terminal::node::semver::parse;

    #[test]
    fn write_nvmrc_writes_version_and_skips_existing_same_content() {
        let dir = tempfile::tempdir().expect("temp dir");
        let version = parse("18.19.0").expect("version");
        assert!(needs_write(dir.path(), version));
        assert!(target(dir.path(), Some(version)).is_some());
        assert!(target(dir.path(), None).is_none());

        write(dir.path(), version).expect("write .nvmrc");
        let path = dir.path().join(".nvmrc");
        assert_eq!(
            std::fs::read_to_string(&path).expect("read .nvmrc"),
            "18.19.0\n"
        );
        assert!(!needs_write(dir.path(), version));
        assert!(target(dir.path(), Some(version)).is_none());
        assert!(needs_write(dir.path(), parse("20.0.0").expect("version")));
    }
}
