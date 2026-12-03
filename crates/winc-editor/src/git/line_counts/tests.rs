use std::process::Command;

use super::super::tests::fixtures::{init_repo, remove_repo, set_identity};
use super::super::tests::real_git;
use super::*;

fn root() -> PathBuf {
    PathBuf::from("/repo")
}

#[test]
fn parse_numstat_reads_renames_and_skips_binary_and_zero() {
    let raw = b"12\t3\tsrc/main.rs\0\
        5\t0\t\0old/a.rs\0new/b.rs\0\
        -\t-\timg.png\0\
        0\t0\tpure-rename.rs\0\
        0\t4\t\xe4\xb8\xad\xe6\x96\x87 file.md\0";
    let stats = parse_numstat(raw, &root());
    assert_eq!(stats.len(), 3);
    assert_eq!(stats.get(&root().join("src/main.rs")), Some(&(12, 3)));
    assert_eq!(stats.get(&root().join("new/b.rs")), Some(&(5, 0)));
    assert_eq!(stats.get(&root().join("中文 file.md")), Some(&(0, 4)));
    assert!(!stats.contains_key(&root().join("img.png")));
    assert!(!stats.contains_key(&root().join("pure-rename.rs")));
}

#[test]
fn parse_grep_counts_reads_names_with_line_breaks_and_skips_zero() {
    let raw = b"a b.txt\x003\nline\nbreak.txt\x001\nempty.txt\x000\n";
    let stats = parse_grep_counts(raw, &root());
    assert_eq!(stats.len(), 2);
    assert_eq!(stats.get(&root().join("a b.txt")), Some(&(3, 0)));
    assert_eq!(stats.get(&root().join("line\nbreak.txt")), Some(&(1, 0)));
}

#[test]
fn line_counts_cover_staged_unstaged_partial_and_unborn() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-status-diff-stats");
    let root = winc_config::files::canonicalize(&dir).unwrap();
    let sh = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}: {:?}", args, out.stderr);
    };
    init_repo(&root);
    set_identity(&root, "Test", "test@example.com");
    sh(&["config", "core.autocrlf", "false"]);

    // 首次提交前（无 HEAD）：暂存新增后又在工作区追加一行。
    let unborn = root.join("unborn.txt");
    std::fs::write(&unborn, "a\nb\n").unwrap();
    sh(&["add", "unborn.txt"]);
    std::fs::write(&unborn, "a\nb\nc\n").unwrap();
    let status = git.status(&root, &Cancel::default()).unwrap();
    // 读状态本身不统计行数。
    assert_eq!(status.line_counts, LineCounts::default());
    let counts = git.line_counts(
        &root,
        &status,
        &UntrackedLines::default(),
        &Cancel::default(),
    );
    let e = status.entries.iter().find(|e| e.path == unborn).unwrap();
    assert_eq!(counts.staged_of(e), Some((2, 0)));
    assert_eq!(counts.unstaged_of(e), Some((1, 0)));
    assert_eq!(counts.whole_of(e), Some((3, 0)));

    // 建立基线提交。
    let modified = root.join("mod.txt");
    let partial = root.join("partial.txt");
    let reverted = root.join("reverted.txt");
    let binary = root.join("bin.dat");
    std::fs::write(&modified, "1\n2\n3\n").unwrap();
    std::fs::write(&partial, "p1\np2\n").unwrap();
    std::fs::write(&reverted, "r1\nr2\n").unwrap();
    std::fs::write(&binary, b"\x00\x01\x02\x03").unwrap();
    let big = root.join("big.txt");
    std::fs::write(&big, "line\n".repeat(250_000)).unwrap();
    sh(&["add", "."]);
    sh(&["commit", "-q", "-m", "init"]);

    // 仅工作区修改：+2 -1
    std::fs::write(&modified, "1\n2b\n3\n4\n").unwrap();
    // 部分暂存：暂存 +1 -0，工作区再 +2 -0，净变更 +3 -0
    std::fs::write(&partial, "p1\np2\np3\n").unwrap();
    sh(&["add", "partial.txt"]);
    std::fs::write(&partial, "p1\np2\np3\np4\np5\n").unwrap();
    // 暂存 +1 后工作区撤回：暂存 +1 -0，未暂存 +0 -1，相对 HEAD 净变更为 0（None）
    std::fs::write(&reverted, "r1\nr2\nr3\n").unwrap();
    sh(&["add", "reverted.txt"]);
    std::fs::write(&reverted, "r1\nr2\n").unwrap();
    // 二进制文件不计行数。
    std::fs::write(&binary, b"\x00\x01\x02\x04\x05").unwrap();
    // 大于 1 MB 的文件按二进制处理，不统计行数。
    std::fs::write(&big, "line\n".repeat(250_001)).unwrap();
    // 未跟踪：CRLF、空行和末尾没有换行符的一行都计入；空文件、二进制（含 `-diff` 属性）和
    // 大于 1 MB 的文件不计。
    let untracked = root.join("新 [1].txt");
    std::fs::write(&untracked, "u1\r\n\r\nu3").unwrap();
    std::fs::write(root.join("empty.txt"), "").unwrap();
    std::fs::write(root.join("new.bin"), b"x\0y\n").unwrap();
    std::fs::write(root.join("new.dat"), "one\ntwo\n").unwrap();
    std::fs::write(root.join(".gitattributes"), "new.dat -diff\n").unwrap();
    std::fs::copy(&big, root.join("new-big.txt")).unwrap();

    let status = git.status(&root, &Cancel::default()).unwrap();
    let counts = git.line_counts(
        &root,
        &status,
        &UntrackedLines::default(),
        &Cancel::default(),
    );
    let find = |p: &Path| status.entries.iter().find(|e| e.path == p).unwrap();
    assert_eq!(counts.unstaged_of(find(&modified)), Some((2, 1)));
    assert_eq!(counts.whole_of(find(&modified)), Some((2, 1)));
    assert_eq!(counts.staged_of(find(&partial)), Some((1, 0)));
    assert_eq!(counts.unstaged_of(find(&partial)), Some((2, 0)));
    assert_eq!(counts.whole_of(find(&partial)), Some((3, 0)));
    assert_eq!(counts.staged_of(find(&reverted)), Some((1, 0)));
    assert_eq!(counts.unstaged_of(find(&reverted)), Some((0, 1)));
    assert_eq!(counts.whole_of(find(&reverted)), None);
    assert_eq!(counts.whole_of(find(&binary)), None);
    assert_eq!(counts.whole_of(find(&big)), None);
    assert_eq!(counts.unstaged_of(find(&untracked)), Some((3, 0)));
    assert_eq!(counts.whole_of(find(&untracked)), Some((3, 0)));
    assert_eq!(counts.staged_of(find(&untracked)), None);
    for name in ["empty.txt", "new.bin", "new.dat", "new-big.txt"] {
        assert_eq!(counts.whole_of(find(&root.join(name))), None, "{name}");
    }
    // 统计未跟踪文件不改动暂存区。
    let after = git.status(&root, &Cancel::default()).unwrap();
    assert_eq!(after.entries, status.entries);

    let _ = remove_repo(&dir);
}

/// 有变化的已跟踪文件多于上限时只是它们不统计，未跟踪文件照常统计。
#[test]
fn tracked_files_past_the_limit_leave_untracked_counts_alone() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-line-count-limit");
    let root = winc_config::files::canonicalize(&dir).unwrap();
    init_repo(&root);
    for i in 0..=LINE_COUNT_FILES {
        std::fs::write(root.join(format!("staged-{i}.txt")), "x\n").unwrap();
    }
    let out = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["add", "."])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let new = root.join("new.txt");
    std::fs::write(&new, "a\nb\n").unwrap();

    let status = git.status(&root, &Cancel::default()).unwrap();
    let counts = git.line_counts(
        &root,
        &status,
        &UntrackedLines::default(),
        &Cancel::default(),
    );
    assert!(counts.staged.is_empty(), "{}", counts.staged.len());
    let new = status.entries.iter().find(|e| e.path == new).unwrap();
    assert_eq!(counts.unstaged_of(new), Some((2, 0)));
    let _ = remove_repo(&dir);
}
