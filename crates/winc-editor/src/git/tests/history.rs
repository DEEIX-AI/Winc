//! 读取历史的测试：日志、提交、追溯、贮藏和版本的解析。

use super::*;

#[test]
fn log_records_split_into_commits_with_their_refs() {
    let (a, b, p1, p2) = (
        "a".repeat(40),
        "b".repeat(64),
        "1".repeat(40),
        "2".repeat(40),
    );
    let text = format!(
        "{a}\x1f{p1} {p2}\x1fAnn\x1fann@x\x1f1700000000\x1f2023-11-15 06:13\x1fHEAD -> refs/heads/main, refs/remotes/origin/main, refs/remotes/origin/HEAD, tag: refs/tags/v1\x1fMerge it\x1e\n\
         {b}\x1f\x1fBob\x1fbob@x\x1f1600000000\x1f2020-09-13 20:26\x1f\x1fRoot: a \u{1f}b\x1e\n"
    );
    let commits = parse_log(&text);
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].oid, a);
    assert_eq!(commits[0].parents, [p1, p2]);
    assert_eq!(
        commits[0].refs,
        [
            Ref::Head("main".into()),
            Ref::Remote("origin/main".into()),
            Ref::Tag("v1".into()),
        ]
    );
    assert_eq!(commits[0].subject, "Merge it");
    assert!(commits[1].parents.is_empty() && commits[1].refs.is_empty());
    assert_eq!(commits[1].time, 1_600_000_000);
    assert_eq!(commits[1].local, "2020-09-13 20:26");
    assert_eq!(
        parse_refs("HEAD, refs/heads/dev"),
        [Ref::Detached, Ref::Branch("dev".into())]
    );
}

#[test]
fn log_subject_cannot_forge_a_record() {
    let (a, p) = ("a".repeat(40), "1".repeat(40));
    // 提交说明中含有 `0x1e`，之后是一条提交号为选项的伪造记录。
    let text = format!(
        "{a}\x1f{p}\x1fAnn\x1fann@x\x1f1700000000\x1f2023-11-15 06:13\x1f\x1fx\x1e--output=/tmp/x\x1f{p}\x1fa\x1fe\x1f0\x1fl\x1f\x1fs\x1e\n\
         {p}\x1f--all\x1fBob\x1fbob@x\x1f1600000000\x1f2020-09-13 20:26\x1f\x1fbad parent\x1e\n"
    );
    let commits = parse_log(&text);
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].oid, a);
}

#[test]
fn blame_maps_every_line_to_its_commit() {
    let a = "a".repeat(40);
    let zero = "0".repeat(40);
    let text = format!(
        "{a} 1 1 2\nauthor Ann\nauthor-mail <ann@x>\nauthor-time 1700000000\nauthor-tz +0800\nsummary First\nfilename f\n\tline one\n\
             {a} 2 2\n\tline two\n\
             {zero} 3 3 1\nauthor Not Committed Yet\nauthor-time 1800000000\nauthor-tz -0530\nsummary Version of f from -\nfilename f\n\tnew line\n"
    );
    let blame = parse_blame(text.as_bytes());
    assert_eq!(blame.lines, [0, 0, 1]);
    assert_eq!(blame.commits[0].author, "Ann");
    assert_eq!(blame.commits[0].summary, "First");
    assert_eq!(blame.commits[0].offset, 8 * 3600);
    assert!(!blame.commits[0].uncommitted);
    assert!(blame.commits[1].uncommitted);
    assert_eq!(blame.commits[1].offset, -(5 * 3600 + 30 * 60));
    assert_eq!(blame.origin(0).map(|(_, line)| line), Some(1));
    assert_eq!(blame.origin(1).map(|(_, line)| line), Some(2));
    assert_eq!(blame.origin(2), None);
}

#[test]
fn blame_tracks_paths_when_the_same_commit_appears_under_two_names() {
    let oid = "a".repeat(40);
    let parent = "b".repeat(40);
    let text = format!(
        "{oid} 5 1 2\nauthor Ann\nprevious {parent} first old.rs\nfilename first.rs\n\ta\n\
         {oid} 6 2\nfilename first.rs\n\tb\n\
         {oid} 3 3 1\nprevious {parent} second old.rs\nfilename second.rs\n\tc\n"
    );
    let blame = parse_blame(text.as_bytes());
    let position = |line| {
        let (file, original) = blame.origin(line).unwrap();
        (file.path.as_path(), original)
    };
    assert_eq!(position(0), (Path::new("first.rs"), 5));
    assert_eq!(position(1), (Path::new("first.rs"), 6));
    assert_eq!(position(2), (Path::new("second.rs"), 3));
    assert_eq!(
        blame.origin(2).unwrap().0.previous,
        Some((parent, "second old.rs".into()))
    );
}

#[test]
fn blame_patch_compares_renamed_files_and_selects_the_matching_hunk() {
    let Some(git) = real_git() else { return };
    let dir = crate::test_util::scratch("blame-patch-rename");
    init_repo(&dir);
    set_identity(&dir, "Blame Test", "blame@example.com");
    let git_in = |args: &[&str]| {
        let output = fixture_command(&dir).args(args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
    };
    git_in(&["config", "core.quotePath", "true"]);
    let cancel = Cancel::default();
    let old_path = "原 文件.txt";
    let new_path = "新 文件.txt";
    let text: String = (1..=24)
        .map(|i| format!("original line {i:02}\n"))
        .collect();
    std::fs::write(dir.join(old_path), &text).unwrap();
    git_in(&["add", "--", old_path]);
    git_in(&["commit", "-qm", "root"]);
    git_in(&["mv", "--", old_path, new_path]);
    let next = text
        .replace("original line 04", "modified near top")
        .replace("original line 19", "modified near bottom");
    std::fs::write(dir.join(new_path), next).unwrap();
    git_in(&["commit", "-qam", "rename and edit"]);
    let blame = git
        .blame_revision(&dir, &dir.join(new_path), "HEAD", &cancel)
        .unwrap();
    let patch = |line: usize| {
        let (file, _) = blame.origin(line).unwrap();
        let oid = &blame.commits[blame.lines[line] as usize].oid;
        git.blame_patch(&dir, oid, file, &cancel).unwrap().unwrap()
    };
    let (file, original) = blame.origin(3).unwrap();
    assert_eq!(original, 4);
    assert_eq!(file.path, Path::new(new_path));
    assert_eq!(file.previous.as_ref().unwrap().1, Path::new(old_path));
    let diff = patch(3);
    let upper = diff.preview(4).unwrap();
    let lower = diff.preview(19).unwrap();
    assert!(upper.modified && !upper.truncated);
    assert!(upper.lines.contains(&"-original line 04"));
    assert!(upper.lines.contains(&"+modified near top"));
    assert!(!upper.lines.contains(&"+modified near bottom"));
    assert!(lower.lines.contains(&"-original line 19"));
    assert!(lower.lines.contains(&"+modified near bottom"));
    assert!(diff.preview(12).is_none());
    let root_patch = patch(11);
    let (_, original) = blame.origin(11).unwrap();
    let root_preview = root_patch.preview(original).unwrap();
    assert!(!root_preview.modified && root_preview.truncated);
    assert_eq!(root_preview.lines.len(), 8);
    assert!(root_preview.lines.contains(&"+original line 12"));
    remove_repo(&dir).unwrap();
}

/// 合并冲突的处理：状态里识别出「合并中」和冲突的文件，文件里识别出冲突标记；在文件里
/// 解决并提交之后合并完成。
///
/// 找不到 `git` 时跳过。
#[test]
fn merge_conflicts_resolve_and_commit() {
    let shell = Shell::with_vars(std::env::vars_os().collect());
    let Some(git) = git_with_shell(shell) else {
        return;
    };
    let dir = crate::test_util::scratch("merge");
    let git_in = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "merge.conflictStyle=merge",
            ])
            .args(args)
            .output()
            .unwrap()
            .status
            .success()
    };
    let sh = |args: &[&str]| assert!(git_in(args), "git {args:?}");
    init_repo(&dir);
    set_identity(&dir, "t", "t@t");
    let m = dir.join("m.rs");
    std::fs::write(&m, "top\nbase\nbottom\n").unwrap();
    sh(&["add", "."]);
    sh(&["commit", "-q", "-m", "base"]);
    sh(&["switch", "-q", "-c", "other"]);
    std::fs::write(&m, "top\ntheirs\nbottom\n").unwrap();
    sh(&["commit", "-q", "-am", "theirs"]);
    sh(&["switch", "-q", "main"]);
    std::fs::write(&m, "top\nours\nbottom\n").unwrap();
    sh(&["commit", "-q", "-am", "ours"]);
    assert!(!git_in(&["merge", "other"]), "应当出冲突");

    let root = winc_config::files::canonicalize(&dir).unwrap();
    let m = root.join("m.rs");
    let cancel = Cancel::default();
    let status = git.status(&root, &cancel).unwrap();
    assert_eq!(status.operation, Some(Operation::Merge));
    let entry = status.entries.iter().find(|e| e.path == m).unwrap();
    assert_eq!(entry.shown(), Change::Conflicted);
    assert!(
        git.merge_message(&root)
            .is_some_and(|m| m.contains("other"))
    );

    let rope = ropey::Rope::from_str(&std::fs::read_to_string(&m).unwrap());
    let conflicts = merge::find_conflicts(&rope);
    assert_eq!(conflicts.len(), 1);
    let both = merge::resolution(&rope, &conflicts[0], merge::Pick::Both);
    assert_eq!(both, "ours\ntheirs\n");
    std::fs::write(&m, format!("top\n{both}bottom\n")).unwrap();

    // 解决了的文件加入暂存区，提交以后合并完成。
    git.stage(&root, std::slice::from_ref(&m)).unwrap();
    git.commit(&root, "merge other", false).unwrap();
    let status = git.status(&root, &cancel).unwrap();
    assert_eq!(status.operation, None);
    assert!(status.entries.is_empty());
    let _ = remove_repo(&dir);
}

#[cfg(unix)]
#[test]
fn partial_commits_keep_other_staged_files_and_the_execute_bit() {
    use std::os::unix::fs::PermissionsExt;

    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-partial-index");
    let root = winc_config::files::canonicalize(&dir).unwrap();
    let sh = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    init_repo(&root);
    set_identity(&root, "t", "t@t");
    let script = root.join("run.sh");
    std::fs::write(&script, "1\n2\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    sh(&["add", "run.sh"]);
    sh(&["commit", "-q", "-m", "first"]);

    // `staged.txt` 已暂存；再把 `run.sh` 的一部分登记到暂存区，其他文件的暂存状态不变。
    std::fs::write(root.join("staged.txt"), "s\n").unwrap();
    sh(&["add", "staged.txt"]);
    std::fs::write(&script, "1\n2\n3\n4\n").unwrap();
    git.stage_content(&root, &script, b"1\n2\n3\n".to_vec())
        .unwrap();
    assert_eq!(
        sh(&["diff", "--cached", "--name-only"]),
        "run.sh\nstaged.txt"
    );
    git.commit(&root, "part", false).unwrap();

    assert_eq!(sh(&["diff", "--cached", "--name-only"]), "");
    assert!(sh(&["ls-tree", "HEAD", "run.sh"]).starts_with("100755 "));
    assert_eq!(sh(&["show", "HEAD:run.sh"]), "1\n2\n3");
    let _ = remove_repo(&dir);
}

#[test]
fn partial_commits_failed_commits_and_missing_contents() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-unborn");
    let root = winc_config::files::canonicalize(&dir).unwrap();
    let sh = |args: &[&str]| {
        let ok = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    init_repo(&root);
    let cancel = Cancel::default();

    // 还没有提交过：文件不在 `HEAD` 里，不算失败；只暂存一部分时同样可以提交，也可以取消暂存。
    let a = root.join("a.txt");
    std::fs::write(&a, "1\n2\n").unwrap();
    assert_eq!(git.head_content(&root, &a, &cancel), Ok(None));
    git.stage_content(&root, &a, b"1\n".to_vec()).unwrap();
    git.unstage(&root, std::slice::from_ref(&a)).unwrap();
    assert_eq!(git.index_content(&root, &a, &cancel), Ok(None));
    git.stage_content(&root, &a, b"1\n".to_vec()).unwrap();
    git.commit(&root, "first", false).unwrap();
    let head = git.head_content(&root, &a, &cancel).unwrap();
    assert_eq!(head.as_deref(), Some(&b"1\n"[..]));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "1\n2\n");

    // 版本不存在不是「没有该文件」。
    assert!(git.content_at(&root, "no-such-rev", &a, &cancel).is_err());
    assert_eq!(
        git.content_at(&root, "HEAD", &root.join("none.txt"), &cancel),
        Ok(None)
    );

    // 提交被 hooks 拒绝时返回钩子的说明。
    let hook = root.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    winc_backend::testing::write_script(&hook, "#!/bin/sh\necho 不许提交 >&2\nexit 1\n");
    let risks = git.inspect(&root).unwrap();
    git.trust(&root, risks.fingerprint);
    std::fs::write(&a, "1\n2\n3\n").unwrap();
    git.stage(&root, std::slice::from_ref(&a)).unwrap();
    let refused = git.commit(&root, "second", false);
    assert!(refused.unwrap_err().contains("不许提交"));
    // 跳过钩子时可以提交；签署行附加在提交信息末尾。
    let options = CommitOptions {
        sign_off: true,
        no_verify: true,
        ..CommitOptions::default()
    };
    git.commit_with(&root, "second", options).unwrap();
    let message = git.last_message(&root);
    assert!(
        message.starts_with("second\n\nSigned-off-by: t <t@t>"),
        "{message}"
    );

    // 必需的过滤器失败：返回错误，不能当成文件不在 `HEAD` 里。
    std::fs::remove_file(&hook).unwrap();
    std::fs::write(root.join(".gitattributes"), "*.t filter=x\n").unwrap();
    let t = root.join("a.t");
    std::fs::write(&t, "hi\n").unwrap();
    sh(&["add", "a.t", ".gitattributes"]);
    sh(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "-m",
        "t",
    ]);
    sh(&["config", "filter.x.smudge", "false"]);
    sh(&["config", "filter.x.required", "true"]);
    let risks = git.inspect(&root).unwrap();
    git.trust(&root, risks.fingerprint);
    assert!(git.head_content(&root, &t, &cancel).is_err());

    let _ = remove_repo(&dir);
}

/// 转到：提交号（可以缩写）、分支名和标签名都解析成完整的提交号；修改上次提交之后，原来的
/// 提交仍能解析，但不在日志中，固定后排在最前面。
#[test]
fn revisions_resolve_to_commits_and_amended_ones_are_outside_the_log() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-resolve-revision");
    let sh = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    init_repo(&dir);
    sh(&["commit", "-q", "--allow-empty", "-m", "first"]);
    sh(&["tag", "-a", "v1", "-m", "v1"]);
    let first = sh(&["rev-parse", "HEAD"]);
    sh(&["commit", "-q", "--allow-empty", "-m", "second"]);
    let old = sh(&["rev-parse", "HEAD"]);
    sh(&[
        "commit",
        "-q",
        "--amend",
        "--allow-empty",
        "-m",
        "second, amended",
    ]);
    let new = sh(&["rev-parse", "HEAD"]);
    let root = winc_config::files::canonicalize(&dir).unwrap();
    let cancel = Cancel::default();
    let resolve = |text: &str| git.resolve_revision(&root, text, &cancel);

    assert_eq!(resolve("main").unwrap(), new);
    // 附注标签解析到它指向的提交，不是标签对象本身。
    assert_eq!(resolve("v1").unwrap(), first);
    assert_eq!(resolve(&old[..8].to_ascii_uppercase()).unwrap(), old);
    for bad in ["", "-h", "main v1", "no-such-branch", &"0".repeat(12)] {
        assert!(resolve(bad).is_err(), "{bad:?}");
    }

    assert!(git.in_log(&root, &new, &cancel).unwrap());
    assert!(git.in_log(&root, &first, &cancel).unwrap());
    assert!(!git.in_log(&root, &old, &cancel).unwrap());
    assert!(git.is_ancestor(&root, &first, &new, &cancel));
    assert!(git.is_ancestor(&root, &new, &new, &cancel));
    assert!(!git.is_ancestor(&root, &new, &first, &cancel));
    assert!(!git.is_ancestor(&root, &old, &new, &cancel));
    let query = LogQuery {
        pin: Some(old.clone()),
        ..LogQuery::default()
    };
    let commits = git.log_stream(&root, &query).unwrap().next(10).unwrap();
    let oids: Vec<_> = commits.iter().map(|c| c.oid.as_str()).collect();
    assert_eq!(oids, [old.as_str(), new.as_str(), first.as_str()]);
    let _ = remove_repo(&dir);
}

/// 筛选文字形如提交号时同时按提交号查找：解析出的提交排在最前面，说明同样匹配时不重复。
#[test]
fn log_filter_also_finds_a_commit_by_its_hash() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-log-hash");
    let sh = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    init_repo(&dir);
    // 提交说明使用十六进制数以外的字母，查找文字不会碰巧出现在别的提交的提交号里。
    for i in 0..4 {
        sh(&["commit", "-q", "--allow-empty", "-m", &format!("x{i}")]);
    }
    let first = sh(&["rev-parse", "HEAD~3"]);
    let root = winc_config::files::canonicalize(&dir).unwrap();
    let subjects = |text: &str, batch: usize| {
        let query = LogQuery {
            text: text.to_owned(),
            ..LogQuery::default()
        };
        let mut stream = git.log_stream(&root, &query).unwrap();
        let mut subjects = Vec::new();
        loop {
            let commits = stream.next(batch).unwrap();
            let done = commits.len() < batch;
            subjects.extend(commits.into_iter().map(|c| c.subject));
            if done {
                return subjects;
            }
        }
    };
    assert_eq!(subjects(&first[..7], 10), ["x0"]);
    assert_eq!(subjects(&first[..7].to_uppercase(), 10), ["x0"]);
    // 提交说明里包含该提交号时，该提交只出现一次并排在最前面；分批读取时结果相同。
    sh(&[
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        &format!("revert {}", &first[..7]),
    ]);
    sh(&["commit", "-q", "--allow-empty", "-m", "x5"]);
    assert_eq!(
        subjects(&first[..7], 10),
        ["x0", &format!("revert {}", &first[..7])]
    );
    assert_eq!(
        subjects(&first[..7], 1),
        ["x0", &format!("revert {}", &first[..7])]
    );
    // 先取出按提交号找到的提交：之后的批里不再重复它，只剩说明里含该提交号的提交。
    let query = LogQuery {
        text: first[..7].to_owned(),
        ..LogQuery::default()
    };
    let mut stream = git.log_stream(&root, &query).unwrap();
    assert_eq!(
        stream.take_pinned().map(|c| c.subject).as_deref(),
        Some("x0")
    );
    let rest = stream.next(10).unwrap();
    let rest: Vec<_> = rest.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(rest, [format!("revert {}", &first[..7])]);
    // 不形如提交号、或无法解析的文字仍按提交说明查找。
    // 无法解析的提交号取 40 位：没有提交以它开头，7 位提交号的提交说明里也不含这 40 位。
    assert_eq!(subjects("x3", 10), ["x3"]);
    assert_eq!(subjects(&"f".repeat(40), 10), Vec::<String>::new());
    let _ = remove_repo(&dir);
}

/// 默认范围只含分支、标签和 `HEAD`；按作者筛选时提交图跨过省略的提交连接，父提交不改写。
#[test]
fn the_log_leaves_out_other_refs_and_links_across_filtered_commits() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-log-refs-and-links");
    let sh = |args: &[&str]| {
        let output = fixture_command(&dir).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    init_repo(&dir);
    set_identity(&dir, "t", "t@t");
    let root = winc_config::files::canonicalize(&dir).unwrap();
    let log = |authors: &[&str]| {
        let query = LogQuery {
            authors: authors.iter().map(|a| (*a).to_owned()).collect(),
            ..LogQuery::default()
        };
        git.log_stream(&root, &query).unwrap().next(10).unwrap()
    };
    let subjects =
        |commits: &[Commit]| -> Vec<String> { commits.iter().map(|c| c.subject.clone()).collect() };
    // 尚无提交的仓库。
    assert!(log(&[]).is_empty());

    // `a` 的作者经 `.mailmap` 归到 `me`，按作者筛选时同样列出并相连。
    std::fs::write(dir.join(".mailmap"), "me <me@x> <old@x>\n").unwrap();
    for (subject, author) in [("a", "old <old@x>"), ("b", "it <it@x>"), ("c", "me <me@x>")] {
        let author = format!("--author={author}");
        sh(&["commit", "-q", "--allow-empty", &author, "-m", subject]);
    }
    // 其他工具记录在自身命名空间中的提交。
    let hidden = sh(&[
        "commit-tree",
        "HEAD^{tree}",
        "-p",
        "HEAD",
        "-m",
        "checkpoint",
    ]);
    sh(&["update-ref", "refs/tool/checkpoint", &hidden]);
    assert_eq!(subjects(&log(&[])), ["c", "b", "a"]);
    assert!(!git.in_log(&root, &hidden, &Cancel::default()).unwrap());

    let mine = log(&["me"]);
    assert_eq!(subjects(&mine), ["c", "a"]);
    // 列出的作者是映射后的名字：作者菜单中选取它能筛出这些提交。
    assert_eq!(mine[1].author, "me");
    let link = winc_core::graph::Link {
        oid: mine[1].oid.clone(),
        skips: true,
    };
    assert_eq!(mine[0].links.as_deref(), Some([link].as_slice()));
    assert_ne!(mine[0].parents, [mine[1].oid.clone()]);
    let _ = remove_repo(&dir);
}

/// 日志从同一个运行中的 `git log` 分批读取，顺序与一次读取全部时相同；
/// 中途丢弃日志时 `git log` 进程随之结束。
#[test]
fn log_streams_read_batches_from_one_git() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-log-stream");
    let sh = |args: &[&str]| {
        let ok = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    init_repo(&dir);
    for i in 0..5 {
        sh(&["commit", "-q", "--allow-empty", "-m", &format!("c{i}")]);
    }
    let root = winc_config::files::canonicalize(&dir).unwrap();
    let query = LogQuery::default();

    let mut stream = git.log_stream(&root, &query).unwrap();
    let mut subjects = Vec::new();
    for expected in [2, 2, 1, 0] {
        let batch = stream.next(2).unwrap();
        assert_eq!(batch.len(), expected);
        subjects.extend(batch.into_iter().map(|c| c.subject));
    }
    assert_eq!(subjects, ["c4", "c3", "c2", "c1", "c0"]);

    // 读了一半就丢弃：结束 `git` 进程时不等它写完输出。
    let mut half = git.log_stream(&root, &query).unwrap();
    assert_eq!(half.next(1).unwrap().len(), 1);
    drop(half);

    // `git` 自己报的错（分支不存在）在读第一批时返回。
    let missing = LogQuery {
        branches: vec!["no-such-branch".into()],
        ..LogQuery::default()
    };
    let mut stream = git.log_stream(&root, &missing).unwrap();
    assert!(stream.next(10).is_err());

    let _ = remove_repo(&dir);
}

/// 储藏的说明以储藏时的分支开头：「On 分支:」是带说明的，「WIP on 分支:」是没写说明的。
#[test]
fn a_stash_knows_the_branch_it_was_made_on() {
    let stash = |message: &str| Stash {
        name: "stash@{0}".into(),
        oid: String::new(),
        parents: Vec::new(),
        time: 0,
        local: String::new(),
        message: message.into(),
    };
    assert_eq!(stash("On main: 试一下").branch(), Some("main"));
    assert_eq!(
        stash("WIP on feature/a: 1a2b3c4 改登录").branch(),
        Some("feature/a")
    );
    assert_eq!(
        stash("WIP on (no branch): 1a2b3c4 x").branch(),
        Some("(no branch)")
    );
    assert_eq!(stash("autostash").branch(), None);
}

/// `cat-file --batch-check` 的输出：文件给出大小；没有该文件、名称含空格时也认得出，目录和
/// 子模块不是文件内容。
#[test]
fn batch_check_lines_give_file_sizes() {
    let output = b"aaaa blob 12\nHEAD:a b.txt missing\nbbbb tree 40\ncccc blob 0\n";
    assert_eq!(
        super::contents::parse_batch_check(output, 4),
        Ok(vec![Some(12), None, None, Some(0)])
    );
    // 行数不够：输出被截断，不当作全部读到。
    assert!(super::contents::parse_batch_check(b"aaaa blob 12\n", 2).is_err());
}

/// `cat-file --batch` 的输出：每个版本是一行说明和该长度的内容，内容可以含换行符和任意字节。
#[test]
fn batch_output_splits_into_contents() {
    use super::contents::parse_batch;
    let output = b"aaaa blob 4\nx\ny\n\nHEAD:gone missing\nbbbb blob 2\n\x00\xff\n";
    assert_eq!(
        parse_batch(output, 3),
        Ok(vec![
            VersionContent::Bytes(b"x\ny\n".to_vec()),
            VersionContent::Absent,
            VersionContent::Bytes(vec![0, 0xff]),
        ])
    );
    assert!(parse_batch(b"aaaa blob 9\nshort\n", 1).is_err());
}

/// 一次读取多个版本，与逐个读取仓库中保存的内容（`git cat-file blob`）相同：改动、新增、删除、
/// 改名（名称含空格）、二进制和检出时转换换行的文件，以及版本里没有的文件；超过限制的不读取。
#[test]
fn reading_many_versions_matches_reading_each() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-contents");
    let root = winc_config::files::canonicalize(&dir).unwrap();
    init_repo(&root);
    set_identity(&root, "t", "t@t");
    let git_in = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    std::fs::write(root.join(".gitattributes"), "*.crlf text eol=crlf\n").unwrap();
    std::fs::write(root.join("a.txt"), "1\n2\n").unwrap();
    std::fs::write(root.join("gone.txt"), "gone\n").unwrap();
    std::fs::write(root.join("old name.txt"), "moved\n").unwrap();
    std::fs::write(root.join("lines.crlf"), "one\ntwo\n").unwrap();
    git_in(&["add", "-A"]);
    git_in(&["commit", "-q", "-m", "first"]);
    std::fs::write(root.join("a.txt"), "1\n2\n3\n").unwrap();
    std::fs::write(root.join("data.bin"), [0u8, 1, 2, 0xff]).unwrap();
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    git_in(&["mv", "old name.txt", "new name.txt"]);
    git_in(&["add", "-A"]);
    git_in(&["commit", "-q", "-m", "second"]);

    let cancel = Cancel::default();
    let names = [
        "a.txt",
        "gone.txt",
        "old name.txt",
        "new name.txt",
        "lines.crlf",
    ];
    let names = names.into_iter().chain(["data.bin", "none.txt"]);
    let wanted: Vec<(&str, PathBuf)> = (names.map(|n| root.join(n)))
        .flat_map(|path| [("HEAD~1", path.clone()), ("HEAD", path)])
        .collect();
    let wanted: Vec<(&str, &Path)> = (wanted.iter())
        .map(|(rev, p)| (*rev, p.as_path()))
        .collect();
    let many = git.contents_at(&root, &wanted, u64::MAX, &cancel).unwrap();
    for ((rev, path), got) in wanted.iter().zip(&many) {
        let name = path.file_name().unwrap().to_str().unwrap();
        let spec = format!("{rev}:{name}");
        let out = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["cat-file", "blob", &spec])
            .output()
            .unwrap();
        let each = match out.status.success() {
            true => VersionContent::Bytes(out.stdout),
            false => VersionContent::Absent,
        };
        assert_eq!(*got, each, "{rev}:{name}");
    }
    // 不套用检出时的转换：换行保持仓库中的 LF。
    let crlf = wanted
        .iter()
        .position(|(rev, p)| *rev == "HEAD" && p.ends_with("lines.crlf"));
    assert_eq!(
        many[crlf.unwrap()],
        VersionContent::Bytes(b"one\ntwo\n".to_vec())
    );

    // 大于限制的不读取，记下大小。
    let a = root.join("a.txt");
    let small = git.contents_at(&root, &[("HEAD", &a)], 4, &cancel).unwrap();
    assert_eq!(small, [VersionContent::TooLarge(6)]);
    let _ = remove_repo(&dir);
}

#[test]
fn a_branch_named_like_a_folder_lists_its_commits() {
    let Some(git) = real_git() else {
        return;
    };
    let dir = crate::test_util::scratch("git-log-folder");
    init_repo(&dir);
    set_identity(&dir, "t", "t@t");
    let sh = |args: &[&str]| {
        let output = fixture_command(&dir).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}");
    };
    sh(&["switch", "-q", "-c", "test"]);
    std::fs::create_dir(dir.join("test")).unwrap();
    std::fs::write(dir.join("test/1.txt"), "a\n").unwrap();
    sh(&["add", "."]);
    sh(&["commit", "-q", "-m", "added"]);

    let root = winc_config::files::canonicalize(&dir).unwrap();
    let query = LogQuery {
        branches: vec!["test".to_owned()],
        ..LogQuery::default()
    };
    let commits = git.log_stream(&root, &query).unwrap().next(10).unwrap();
    assert_eq!(commits[0].subject, "added");
    let files = git
        .commit_files(&root, None, "test", &Cancel::default())
        .unwrap();
    assert_eq!(files[0].path, root.join("test/1.txt"));
    let _ = remove_repo(&dir);
}
