//! 任务的改动统计与工作树列表，调用本机的 `git`。
//!
//! 都在工作线程上运行：`git` 可能很慢，引擎在得到结果之前的那几轮里先沿用旧的统计。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::locate;

/// 一次 `git` 调用最长的等待时间。
const GIT_TIMEOUT: Duration = Duration::from_secs(30);
/// 统计未跟踪文件的行数时最多读取的字节数；更大的文件不读，只算作一个改动的文件。
const MAX_COUNTED: u64 = 8 << 20;

/// 一个文件相对任务开始时的改动。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// 相对任务工作目录的路径。
    pub path: String,
    /// 新增的行数；二进制文件与过大的文件为 0。
    pub added: u64,
    /// 删除的行数。
    pub removed: u64,
}

/// 工作目录里的全部改动：相对 `HEAD` 的修改，加上未跟踪的文件。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Changes {
    /// 各个文件，按路径排序。
    pub files: Vec<Change>,
    /// 新增的行数合计。
    pub added: u64,
    /// 删除的行数合计。
    pub removed: u64,
}

/// 仓库的一个工作树。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    /// 工作树的目录。
    pub path: PathBuf,
    /// 签出的分支；游离的 `HEAD` 时为 `None`。
    pub branch: Option<String>,
}

/// 在 `cwd` 里运行 `git`，返回标准输出；找不到 `git`、超时或失败时为 `None`。
fn git(cwd: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let program = locate::program("git")?;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // 辅助进程自己没有窗口，`git` 也不弹出控制台窗口。
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let deadline = Instant::now() + GIT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Err(_) => return None,
        }
    };
    let bytes = reader.join().unwrap_or_default();
    status.success().then_some(bytes)
}

/// 统计 `cwd` 里的改动，只看这个目录以下。不是 Git 仓库、没有 `git` 或运行失败时为 `None`。
pub fn changes(cwd: &Path) -> Option<Changes> {
    // 还没有提交时没有 `HEAD` 可比：暂存区相对空目录的部分，加上工作目录相对暂存区的部分。
    let diffs: Vec<Vec<u8>> = if git(cwd, &["rev-parse", "--verify", "-q", "HEAD"]).is_some() {
        vec![git(
            cwd,
            &["diff", "--numstat", "-z", "--relative", "HEAD", "--", "."],
        )?]
    } else {
        [
            &[
                "diff",
                "--numstat",
                "-z",
                "--relative",
                "--cached",
                "--",
                ".",
            ][..],
            &["diff", "--numstat", "-z", "--relative", "--", "."][..],
        ]
        .into_iter()
        .filter_map(|args| git(cwd, args))
        .collect()
    };
    let untracked = git(
        cwd,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ],
    )?;
    let mut files: std::collections::BTreeMap<String, Change> = std::collections::BTreeMap::new();
    for diff in &diffs {
        for (path, added, removed) in numstat(diff) {
            let file = files.entry(path.clone()).or_insert(Change {
                path,
                added: 0,
                removed: 0,
            });
            file.added += added;
            file.removed += removed;
        }
    }
    for path in fields(&untracked).into_iter().flatten() {
        files.entry(path.clone()).or_insert_with(|| Change {
            added: count_lines(&cwd.join(&path)),
            removed: 0,
            path,
        });
    }
    let files: Vec<Change> = files.into_values().collect();
    Some(Changes {
        added: files.iter().map(|file| file.added).sum(),
        removed: files.iter().map(|file| file.removed).sum(),
        files,
    })
}

/// 读出 `--numstat -z` 的各项：新增与删除的行数，以及相对工作目录的路径。
///
/// 每一项是 `新增\t删除\t路径`；改名的项是 `新增\t删除\t`，后面跟着旧路径和新路径两个字段。
/// 二进制文件的行数写成 `-`，按 0 计。
fn numstat(bytes: &[u8]) -> Vec<(String, u64, u64)> {
    let fields = fields(bytes);
    let lines = |text: Option<&str>| text.and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(Ok(stat)) = fields.get(at) {
        let mut parts = stat.splitn(3, '\t');
        let added = lines(parts.next());
        let removed = lines(parts.next());
        let path = match parts.next() {
            Some("") | None => {
                // 改名：新路径在两个字段之后。
                at += 2;
                match fields.get(at) {
                    Some(Ok(path)) => path.clone(),
                    _ => {
                        at += 1;
                        continue;
                    }
                }
            }
            Some(path) => path.to_owned(),
        };
        out.push((path, added, removed));
        at += 1;
    }
    out
}

/// 按 NUL 切分，空的字段不算。
fn fields(bytes: &[u8]) -> Vec<Result<String, std::str::Utf8Error>> {
    bytes
        .split(|&b| b == 0)
        .filter(|field| !field.is_empty())
        .map(|bytes| std::str::from_utf8(bytes).map(str::to_owned))
        .collect()
}

/// 文本的行数；读不到或是过大的文件时为 0。
fn count_lines(path: &Path) -> u64 {
    let Ok(metadata) = std::fs::metadata(path) else {
        return 0;
    };
    if !metadata.is_file() || metadata.len() > MAX_COUNTED {
        return 0;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return 0;
    };
    let breaks = bytes.iter().filter(|&&b| b == b'\n').count() as u64;
    breaks + u64::from(bytes.last().is_some_and(|&b| b != b'\n'))
}

/// 列出 `cwd` 所在仓库的工作树，主工作树在前；不是 Git 仓库或运行失败时为空。
pub fn worktrees(cwd: &Path) -> Vec<Worktree> {
    git(cwd, &["worktree", "list", "--porcelain", "-z"])
        .map(|bytes| parse_worktrees(&bytes))
        .unwrap_or_default()
}

/// 解析 `worktree list --porcelain -z` 的输出：记录之间是 NUL，记录里的字段各占一行。
fn parse_worktrees(bytes: &[u8]) -> Vec<Worktree> {
    let mut out = Vec::new();
    for field in fields(bytes).into_iter().flatten() {
        if let Some(path) = field.strip_prefix("worktree ") {
            out.push(Worktree {
                path: path.into(),
                branch: None,
            });
        } else if let Some(branch) = field.strip_prefix("branch refs/heads/")
            && let Some(tree) = out.last_mut()
        {
            tree.branch = Some(branch.to_owned());
        }
    }
    out
}

/// 对照仓库中的原文和磁盘内容。仅处理工作目录内的普通文本文件。
pub(crate) fn versions(cwd: &Path, path: &str) -> Option<(String, String)> {
    if !Path::new(path)
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let file = cwd.join(path);
    let new = if file.try_exists().ok()? {
        if !winc_config::files::canonicalize(&file)
            .ok()?
            .starts_with(winc_config::files::canonicalize(cwd).ok()?)
            || file.metadata().ok()?.len() > MAX_COUNTED
        {
            return None;
        }
        std::fs::read_to_string(file).ok()?
    } else {
        String::new()
    };
    let old = String::from_utf8(git(cwd, &["show", &format!("HEAD:./{path}")]).unwrap_or_default())
        .ok()?;
    (!old.contains(char::from(0)) && !new.contains(char::from(0))).then_some((old, new))
}
#[cfg(test)]
mod tests {
    use super::*;

    /// `--numstat -z` 的各项读出行数与路径，改名时取新路径，二进制文件按 0 计。
    #[test]
    fn numstat_entries_are_read() {
        let bytes = b"3\t1\tsrc/a.rs\0-\t-\tlogo.png\x0012\t0\t\0old name.txt\0new name.txt\0";
        assert_eq!(
            numstat(bytes),
            [
                ("src/a.rs".to_owned(), 3, 1),
                ("logo.png".to_owned(), 0, 0),
                ("new name.txt".to_owned(), 12, 0),
            ]
        );
    }

    /// 工作树列表：主工作树在前，游离的 `HEAD` 没有分支。
    #[test]
    fn worktrees_are_listed_with_their_branches() {
        let bytes = b"worktree /w/main\0HEAD abc\0branch refs/heads/dev\0\0\
                      worktree /w/other\0HEAD def\0detached\0\0";
        assert_eq!(
            parse_worktrees(bytes),
            [
                Worktree {
                    path: PathBuf::from("/w/main"),
                    branch: Some("dev".to_owned()),
                },
                Worktree {
                    path: PathBuf::from("/w/other"),
                    branch: None,
                },
            ]
        );
    }
}
