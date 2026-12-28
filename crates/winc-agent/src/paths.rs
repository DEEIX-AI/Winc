//! 路径的比较与显示：同一个位置可能写成不同的样子。

use std::path::{Path, PathBuf};

/// `a` 与 `b` 是否是同一个文件或目录。
///
/// 先按写法比较，不同时再解开符号链接、按磁盘上的写法比较。Winc 和 `git` 报来的路径是解开的，而
/// 这里的数据目录和工作目录按收到的原样保存：macOS 上 `/tmp` 指向 `/private/tmp`，Windows 上盘符
/// 的大小写也可能不同，只按写法比较会认不出同一个位置。两个路径都存在时才解开。
pub fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((real(a), real(b)), (Some(a), Some(b)) if a == b)
}

/// `path` 在目录 `base` 里面时的相对写法，其余时候原样返回。两边的写法不同（符号链接、大小写）时
/// 也认得出。
pub fn relative(path: &str, base: &Path) -> String {
    let shown =
        inside(Path::new(path), base).or_else(|| inside(&real(Path::new(path))?, &real(base)?));
    shown.map_or_else(
        || path.to_owned(),
        |relative| relative.to_string_lossy().into_owned(),
    )
}

/// `path` 是 `base` 里面的路径时返回它的相对部分。
fn inside(path: &Path, base: &Path) -> Option<PathBuf> {
    let mut rest = path.strip_prefix(base).ok()?.components().peekable();
    // 盘符等根的部分不属于 `base` 时 `strip_prefix` 已经失败；这里只剩 `..`。
    matches!(rest.peek(), Some(std::path::Component::Normal(_))).then(|| rest.collect())
}

/// 解开符号链接后的路径；不存在时为 `None`。
fn real(path: &Path) -> Option<PathBuf> {
    winc_config::files::canonicalize(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 目录里面的文件显示成相对写法，目录外的和目录本身原样显示；只按写法就认得出时不用求助于磁盘。
    #[test]
    fn paths_inside_a_folder_show_relative() {
        let dir = std::env::temp_dir().join("winc-agent-paths");
        let main = dir.join("src").join("main.rs");
        assert_eq!(
            relative(&main.to_string_lossy(), &dir),
            Path::new("src").join("main.rs").to_string_lossy()
        );
        assert_eq!(relative("/elsewhere/main.rs", &dir), "/elsewhere/main.rs");
        assert_eq!(
            relative(&dir.to_string_lossy(), &dir),
            dir.to_string_lossy()
        );
        assert!(same(&dir.join("missing"), &dir.join("missing")));
        assert!(!same(&dir.join("missing"), &dir.join("other")));
    }

    /// 只有写法不同的两个路径是同一个位置，里面的文件也显示成相对目录的写法。
    #[test]
    #[cfg(unix)]
    fn paths_that_differ_only_in_spelling_are_the_same() {
        let dir = std::env::temp_dir().join(format!("winc-agent-paths-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        // 同一个目录的另一种写法。系统临时目录常经由符号链接（macOS 的 `/var` 指向 `/private/var`），
        // 不是时另建一个。
        let alias = match real(&dir) {
            Some(real) if real != dir => real,
            _ => {
                std::os::unix::fs::symlink(&dir, dir.join("alias")).unwrap();
                dir.join("alias")
            }
        };
        let main = alias.join("src").join("main.rs");
        assert!(same(&dir.join("src"), &alias.join("src")));
        assert!(!same(&dir.join("src"), &alias.join("other")));
        // 不存在的路径解不开，只按写法比较。
        assert!(same(&dir.join("missing"), &dir.join("missing")));
        assert!(!same(&dir.join("missing"), &alias.join("missing")) || alias == dir);
        assert_eq!(
            relative(&main.to_string_lossy(), &dir),
            Path::new("src").join("main.rs").to_string_lossy()
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
