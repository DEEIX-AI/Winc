//! 快速打开的文件索引的测试：排序与按路径定位、模糊匹配的打分与对齐、并行打分与单线程一致、
//! 按层收录与增量更新遵守忽略规则。

use super::*;

/// 按变化的路径更新文件表，返回新表；表不需要变化时返回 `None`。
fn updated(root: &Path, base: &Files, paths: &[PathBuf], cancel: &AtomicBool) -> Option<Files> {
    patch(root, base, paths, cancel)
        .expect("本机的目录总能查看")
        .files
}

/// 按给定顺序放进文件表（不排序）。
fn index(paths: &[&str]) -> FileIndex {
    let mut files = Files::default();
    for path in paths {
        files.push(path);
    }
    FileIndex {
        root: Some(PathBuf::from("/tmp/winc-test")),
        files: Arc::new(files),
        ..FileIndex::default()
    }
}

fn paths(idx: &FileIndex) -> Vec<&str> {
    (0..idx.len()).map(|i| idx.file(i).unwrap().path).collect()
}

/// 只在给定的文件中查找：没有查询时按给定的先后列出，有查询时按快速打开的打分排列、同分时保持
/// 给定的先后；工作区外的路径不列出，文件表中没有的（被忽略的文件）照样列出。
#[test]
fn searching_among_given_files_keeps_their_order_on_ties() {
    let mut idx = index(&["a/main.rs", "b/main.rs", "notes.md", "src/m_a_i_n.rs"]);
    let root = PathBuf::from("/tmp/winc-test");
    let given: Vec<PathBuf> = [
        "src/m_a_i_n.rs",
        "notes.md",
        "b/main.rs",
        "a/main.rs",
        "debug.log",
    ]
    .iter()
    .map(|path| root.join(path))
    .chain([PathBuf::from("/elsewhere/main.rs")])
    .collect();
    for (query, expected) in [
        (
            "",
            &[
                "src/m_a_i_n.rs",
                "notes.md",
                "b/main.rs",
                "a/main.rs",
                "debug.log",
            ][..],
        ),
        ("main", &["b/main.rs", "a/main.rs", "src/m_a_i_n.rs"]),
    ] {
        let hits = idx.search_among(query, given.iter().map(PathBuf::as_path));
        let found: Vec<&str> = hits.iter().map(|&i| idx.file(i).unwrap().path).collect();
        assert_eq!(found, expected, "查询 {query:?}");
    }
}

#[test]
fn chinese_file_names_match() {
    let mut idx = index(&["文档/设计稿说明.md", "src/main.rs"]);
    let hits = idx.search("设计");
    assert_eq!(hits.len(), 1);
    assert_eq!(idx.file(hits[0]).unwrap().path, "文档/设计稿说明.md");
}

/// 构造一张足够大的表（超过 [`PARALLEL_MIN`]，会分到多个线程打分），路径形式多样。
fn big_index() -> FileIndex {
    let words = [
        "src",
        "App",
        "main",
        "lib_utils",
        "V29__backfill",
        "设计稿",
        "test-data",
        "İx",
    ];
    let paths: Vec<String> = (0..PARALLEL_MIN * 2 + 7)
        .map(|i| {
            let a = words[i % words.len()];
            let b = words[(i / 7) % words.len()];
            format!("{a}/{b}{}/{}_{i}.rs", i % 13, words[(i / 3) % words.len()])
        })
        .collect();
    FileIndex {
        root: Some(PathBuf::from("/tmp/winc-test")),
        files: Arc::new(Files::sorted(
            &paths.iter().map(String::as_str).collect(),
            usize::MAX,
        )),
        ..FileIndex::default()
    }
}

#[test]
fn typing_on_narrows_to_the_same_results_as_a_fresh_search() {
    let mut typing = big_index();
    // 逐个字符追加查询，中间删去一个字符，再更换开头。
    for query in [
        "v", "v2", "v29", "v29_", "v29__b", "v29_", "v29_x", "s", "sm", "smai", "设", "设计",
    ] {
        let narrowed = typing.search(query);
        let mut fresh = FileIndex {
            root: typing.root.clone(),
            files: Arc::clone(&typing.files),
            ..FileIndex::default()
        };
        assert_eq!(narrowed, fresh.search(query), "{query}");
    }
}

#[test]
fn scoring_on_several_threads_matches_one_thread() {
    let idx = big_index();
    for query in ["a", "src", "v29b", "设计", "ix", "zzz"] {
        let needle: Vec<char> = normalize(query).chars().collect();
        let mut scratch = Scratch::default();
        let one: Vec<(u32, u32)> = (0..idx.len())
            .filter_map(|i| {
                let file = idx.files.get(i).unwrap();
                score(&needle, file, &mut scratch).map(|s| (s, i as u32))
            })
            .collect();
        assert_eq!(score_all(&idx.files, &needle, None), one, "{query}");
    }
}

/// 回归：版本库根目录之外的 `.gitignore` 曾把版本库里的文件也隐藏掉。
#[test]
fn ignore_rules_above_a_repository_do_not_apply_inside_it() {
    let outer = crate::test_util::scratch("index-repo-boundary");
    std::fs::write(outer.join(".gitignore"), "dist/\n").unwrap();
    write(&outer, "repo/.git/HEAD");
    write(&outer, "repo/.gitignore");
    write(&outer, "repo/dist/core/a.d.ts");
    write(&outer, "repo/target/out.o");
    std::fs::write(outer.join("repo/.gitignore"), "target/\n").unwrap();

    let repo = outer.join("repo");
    let index = FileIndex::collect_now(&repo);
    let listed = paths(&index);
    assert!(listed.contains(&"dist/core/a.d.ts"), "{listed:?}");
    // 版本库自己的规则仍然生效。
    assert!(!listed.contains(&"target/out.o"), "{listed:?}");
    // 按目录的变化更新文件表时，用的是同一套规则。
    let cancel = AtomicBool::new(false);
    let dist = repo.join("dist");
    assert!(updated(&repo, &index.files, std::slice::from_ref(&dist), &cancel).is_none());

    // 打开版本库里的子目录：版本库根目录的规则仍然生效。
    write(&outer, "repo/sub/target/b.o");
    write(&outer, "repo/sub/c.rs");
    let index = FileIndex::collect_now(&repo.join("sub"));
    assert_eq!(paths(&index), ["c.rs"]);

    let _ = std::fs::remove_dir_all(&outer);
}

/// 被上级版本库整个忽略的子目录本身是版本库时，按自身的规则收录；被忽略的普通目录仍不收录。
/// 其中的变化同样按自身的规则更新文件表。
#[test]
fn an_ignored_nested_repository_is_indexed_by_its_own_rules() {
    let root = crate::test_util::scratch("index-nested-repo");
    write(&root, ".git/HEAD");
    std::fs::write(
        root.join(".gitignore"),
        "/*\n!/.gitignore\n!/docs/\n/docs/lib/\n",
    )
    .unwrap();
    write(&root, "docs/a.md");
    write(&root, "docs/lib/.git/HEAD");
    write(&root, "sub/.git/HEAD");
    write(&root, "sub/pom.xml");
    write(&root, "sub/target/out.class");
    std::fs::write(root.join("sub/.gitignore"), "target/\n").unwrap();
    write(&root, "other/x.txt");

    let index = FileIndex::collect_now(&root);
    let listed = paths(&index);
    assert!(listed.contains(&"docs/a.md"), "{listed:?}");
    assert!(listed.contains(&"sub/pom.xml"), "{listed:?}");
    assert!(!listed.contains(&"sub/target/out.class"), "{listed:?}");
    assert!(!listed.contains(&"other/x.txt"), "{listed:?}");

    write(&root, "sub/src/Main.java");
    let cancel = AtomicBool::new(false);
    let changed = [root.join("sub/src")];
    let mut files = updated(&root, &index.files, &changed, &cancel).expect("新目录收录进来");
    assert!(files.paths.iter().any(|p| p == "sub/src/Main.java"));

    // 变化通知落在子仓库本身，或包含它的目录上：结果都与重新遍历相同。
    for (changed, file) in [("sub", "sub/A.java"), ("docs", "docs/lib/B.java")] {
        write(&root, file);
        let changed = [root.join(changed)];
        files = updated(&root, &files, &changed, &cancel).expect("收录新文件");
        let fresh = FileIndex::collect_now(&root);
        assert_eq!(files.paths.iter().collect::<Vec<_>>(), paths(&fresh));
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn walking_layer_by_layer_follows_the_same_ignore_rules_as_the_walker() {
    let root = crate::test_util::scratch("index-rules");
    for path in [
        "a.rs",
        "build/out.o",
        "build/keep.txt",
        "logs/x.log",
        "logs/important.log",
        "src/main.rs",
        "src/gen/big.rs",
        "src/gen/small.rs",
        "web/node_modules/pkg/index.js",
        "web/app.ts",
        "web/dist/app.js",
        "notes/.hidden/secret.md",
        "notes/today.md",
        "repo/.git/HEAD",
        "repo/excluded.txt",
        "repo/kept.txt",
        "__pycache__/x.pyc",
        "deep/a/b/c/d/e/f.txt",
    ] {
        write(&root, path);
    }
    // 覆盖的规则：取反、只管目录的规则、子目录自己的规则、`.ignore`、版本库的 exclude。
    std::fs::write(
        root.join(".gitignore"),
        "build/\n!build/keep.txt\n*.log\n!important.log\nnode_modules/\n",
    )
    .unwrap();
    std::fs::write(root.join("src/.gitignore"), "gen/*\n!gen/small.rs\n").unwrap();
    std::fs::write(root.join("web/.ignore"), "dist\n").unwrap();
    std::fs::write(root.join("repo/.git/info_exclude_dummy"), "").unwrap();
    std::fs::create_dir_all(root.join("repo/.git/info")).unwrap();
    std::fs::write(root.join("repo/.git/info/exclude"), "excluded.txt\n").unwrap();

    let cancel = AtomicBool::new(false);
    let table = collect(&root, MAX_FILES, &cancel);
    let mut walked: Vec<String> = walker(&root)
        .filter_entry(|e| {
            let dir = e.file_type().is_some_and(|t| t.is_dir());
            e.depth() == 0 || !winc_search::excluded(e.path(), dir)
        })
        .build()
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| is_listed_file(t, e.path())))
        .filter_map(|e| {
            e.path()
                .strip_prefix(&root)
                .ok()
                .and_then(winc_search::slashed)
        })
        .collect();
    walked.sort_by(|a, b| path_order(a, b));
    assert_eq!(contents(&table).0, walked);
    assert!(
        walked.contains(&"build/keep.txt".to_owned())
            || !walked.contains(&"build/out.o".to_owned())
    );
    assert!(walked.contains(&"src/gen/small.rs".to_owned()));
    assert!(!walked.contains(&"src/gen/big.rs".to_owned()));
    assert!(!walked.contains(&"repo/excluded.txt".to_owned()));
    assert!(walked.contains(&"deep/a/b/c/d/e/f.txt".to_owned()));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn too_many_files_keeps_whole_shallow_layers() {
    let dir = crate::test_util::scratch("index-layers");
    // 第 1 层 2 个，第 2 层 4 个，第 3 层 8 个，第 4 层 16 个。
    for (depth, count) in [(1, 2), (2, 4), (3, 8), (4, 16)] {
        for i in 0..count {
            let folder: PathBuf = (1..depth).map(|d| format!("d{}", (i + d) % 2)).collect();
            std::fs::create_dir_all(dir.join(&folder)).unwrap();
            std::fs::write(dir.join(folder).join(format!("f{depth}_{i}.txt")), "").unwrap();
        }
    }
    let depth = |path: &str| path.matches('/').count() + 1;
    let cancel = AtomicBool::new(false);

    // 放得下全部文件：不分层。
    let all = collect(&dir, 100, &cancel);
    assert_eq!((all.len(), all.layers), (30, None));

    // 前三层（14 个）放得下，四层（30 个）放不下：只收录三层。
    let some = collect(&dir, 20, &cancel);
    assert_eq!((some.len(), some.layers), (14, Some(3)));
    let paths: Vec<&str> = (0..some.len()).map(|i| some.get(i).unwrap().path).collect();
    assert!(paths.iter().all(|p| depth(p) <= 3), "{paths:?}");

    // 遍历过的目录只到第 2 层（第 3 层的文件在它们里面），第 3 层的目录没有遍历过。
    assert_eq!(contents(&some).1, ["d0", "d0/d1", "d1", "d1/d0"]);

    // 重新遍历，结果相同。
    let again = collect(&dir, 20, &cancel);
    assert_eq!(contents(&again), contents(&some));

    // 第 1 层自己就放不下：按路径顺序收录前面的。
    let first = collect(&dir, 1, &cancel);
    assert_eq!((first.len(), first.layers), (1, Some(1)));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回表中的文件和遍历过的目录，均已排序。
fn contents(files: &Files) -> (Vec<&str>, Vec<&str>) {
    let dirs: Vec<&str> = files.dirs.iter().collect();
    (
        (0..files.len())
            .map(|i| files.get(i).unwrap().path)
            .collect(),
        dirs,
    )
}

fn write(root: &Path, path: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "x").unwrap();
}

#[test]
fn patching_with_the_changed_paths_matches_walking_again() {
    let root = crate::test_util::scratch("index-patch");
    for path in [
        "src/a.rs",
        "src/deep/b.rs",
        "docs/x.md",
        "target/junk.rs",
        "x",
        "sub/keep.rs",
        "sub/drop.tmp",
    ] {
        write(&root, path);
    }
    std::fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
    let cancel = AtomicBool::new(false);
    let base = collect(&root, MAX_FILES, &cancel);

    // 只修改了内容：文件表不需要变。
    std::fs::write(root.join("src/a.rs"), "changed").unwrap();
    assert!(updated(&root, &base, &[root.join("src/a.rs")], &cancel).is_none());
    // 被忽略的目录里的变化与文件表无关。
    write(&root, "target/new.rs");
    write(&root, "notes.log");
    let ignored = [root.join("target/new.rs"), root.join("notes.log")];
    assert!(updated(&root, &base, &ignored, &cancel).is_none());

    // 依次覆盖：新建、删除、目录改名、新建多层目录、文件换成同名目录、子目录里新增忽略规则。
    write(&root, "src/b.rs");
    std::fs::remove_file(root.join("docs/x.md")).unwrap();
    std::fs::rename(root.join("src"), root.join("source")).unwrap();
    write(&root, "lib/nested/c.rs");
    std::fs::remove_file(root.join("x")).unwrap();
    write(&root, "x/inside.rs");
    std::fs::write(root.join("sub/.gitignore"), "*.tmp\n").unwrap();
    // 通知送来的路径：改名对应新旧两个路径，新建的目录和里面的文件各一个路径。
    let changed: Vec<PathBuf> = [
        "src/b.rs",
        "docs/x.md",
        "src",
        "source",
        "lib",
        "lib/nested",
        "lib/nested/c.rs",
        "x",
        "x/inside.rs",
        "sub/.gitignore",
        "target/new.rs",
    ]
    .iter()
    .map(|p| root.join(p))
    .collect();

    let patched = updated(&root, &base, &changed, &cancel).unwrap();
    let walked = collect(&root, MAX_FILES, &cancel);
    assert_eq!(contents(&patched), contents(&walked));
    assert!(contents(&patched).0.contains(&"source/b.rs"));
    assert!(!contents(&patched).0.contains(&"sub/drop.tmp"));

    // 通知中路径的顺序不同、同一路径出现两次，结果相同。
    let mut shuffled: Vec<PathBuf> = changed.iter().rev().cloned().collect();
    shuffled.extend(changed.iter().take(3).cloned());
    let again = updated(&root, &base, &shuffled, &cancel).unwrap();
    assert_eq!(contents(&again), contents(&walked));

    // 修改根目录的忽略规则：整个重新遍历。
    std::fs::write(root.join(".gitignore"), "target/\n*.log\nlib/\n").unwrap();
    let rules = updated(&root, &walked, &[root.join(".gitignore")], &cancel).unwrap();
    assert!(!contents(&rules).0.iter().any(|p| p.starts_with("lib/")));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn changes_wait_for_the_running_job_and_are_applied_after_it() {
    let root = crate::test_util::scratch("index-apply");
    write(&root, "a.rs");

    let (sender, woken) = mpsc::channel();
    let mut index = FileIndex::spawn(&root, move || {
        let _ = sender.send(());
    });
    // 第一次建表的结果还没送回时收到变化：先暂存，建好之后再处理。
    write(&root, "b.rs");
    index.apply(Changes {
        paths: vec![root.join("b.rs")],
        rescan: false,
        git: false,
        repository: false,
    });
    // 建表时可能已经看到了 `b.rs`，暂存的变化仍会被处理。
    let mut paths = Vec::new();
    while paths != ["a.rs", "b.rs"] || !index.is_ready() {
        woken
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("后台没做完");
        index.poll();
        paths = (0..index.len())
            .map(|i| index.file(i).unwrap().path.to_owned())
            .collect();
    }

    // 只修改了内容：后台检查后文件表不变。
    index.apply(Changes {
        paths: vec![root.join("a.rs")],
        rescan: false,
        git: false,
        repository: false,
    });
    woken
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    assert!(!index.poll());
    assert!(index.is_ready());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn too_many_changes_while_busy_become_one_walk() {
    let root = crate::test_util::scratch("index-rewalk");
    write(&root, "a.rs");

    let (sender, woken) = mpsc::channel();
    let mut index = FileIndex::spawn(&root, move || {
        let _ = sender.send(());
    });
    // 第一次建表的结果还没取走时收到大量变化：不逐个暂存，取走结果后整个重新遍历。
    write(&root, "b.rs");
    let many = (0..MAX_QUEUED)
        .map(|i| root.join(format!("gone{i}.rs")))
        .chain([root.join("b.rs")])
        .collect();
    index.apply(Changes {
        paths: many,
        rescan: false,
        git: false,
        repository: false,
    });
    assert!(index.queued.is_empty() && index.rewalk);
    // 已经确定要重新遍历，之后收到的变化不必再记录。
    index.apply(Changes {
        paths: vec![root.join("a.rs")],
        rescan: false,
        git: false,
        repository: false,
    });
    assert!(index.queued.is_empty());
    // 后台还在遍历时系统要求重新扫描（编译时持续写入）：不打断它，同样记为完成后重新遍历。
    let cancel = index.cancel.clone().unwrap();
    index.apply(Changes {
        paths: Vec::new(),
        rescan: true,
        git: false,
        repository: false,
    });
    assert!(index.rewalk && !cancel.load(Ordering::Relaxed));

    let mut paths = Vec::new();
    while paths != ["a.rs", "b.rs"] || !index.is_ready() {
        woken
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("后台没做完");
        index.poll();
        paths = (0..index.len())
            .map(|i| index.file(i).unwrap().path.to_owned())
            .collect();
    }
    assert!(!index.rewalk);

    let _ = std::fs::remove_dir_all(&root);
}

/// 远端主机上的目录：文件表由远端的服务进程按与本机相同的规则列出，一次往返；是仓库时遵守其
/// 忽略规则，不是仓库时只跳过文件树中不显示的名字。
#[cfg(unix)]
#[test]
fn files_on_a_remote_host_are_listed_by_one_command_there() {
    use std::os::unix::ffi::OsStrExt;

    let local = crate::test_util::scratch("index-remote");
    for file in [
        "src/main.rs",
        "src/deep/lib.rs",
        "target/out.o",
        "README.md",
        ".git-keep",
    ] {
        let path = local.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    std::fs::create_dir_all(local.join("node_modules/pkg")).unwrap();
    std::fs::write(local.join("node_modules/pkg/index.js"), "").unwrap();
    let target = crate::test_util::loopback("index-remote");
    let root = winc_backend::virtual_path(&target, local.as_os_str().as_bytes());
    let listed = |index: &FileIndex| -> Vec<String> {
        (0..index.len())
            .map(|i| index.file(i).unwrap().path.to_owned())
            .collect()
    };

    // 不是仓库：全部文件，一次往返。
    let before = winc_backend::remote::requests(&target);
    let index = FileIndex::collect_now(&root);
    assert_eq!(winc_backend::remote::requests(&target) - before, 1);
    let mut all = listed(&index);
    all.sort();
    assert_eq!(
        all,
        [
            ".git-keep",
            "README.md",
            "node_modules/pkg/index.js",
            "src/deep/lib.rs",
            "src/main.rs",
            "target/out.o"
        ]
    );
    assert_eq!(
        index.absolute(index.position_of(&root.join("src/main.rs")).unwrap()),
        Some(root.join("src/main.rs"))
    );

    // 是仓库：被忽略的文件不收录，未跟踪的仍然收录。
    std::fs::write(local.join(".gitignore"), "target/\nnode_modules/\n").unwrap();
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&local)
        .status();
    if git.is_ok_and(|status| status.success()) {
        let before = winc_backend::remote::requests(&target);
        let index = FileIndex::collect_now(&root);
        assert_eq!(winc_backend::remote::requests(&target) - before, 1);
        let mut kept = listed(&index);
        kept.sort();
        assert_eq!(
            kept,
            [
                ".git-keep",
                ".gitignore",
                "README.md",
                "src/deep/lib.rs",
                "src/main.rs"
            ]
        );
    }
    winc_backend::remote::disconnect(&target);
}

/// 远端目录中的变化：新建、修改、删除和被忽略的文件都由远端一次查看，与本机的更新相同；确认
/// 删除的路径单独报告，调用方据此清理最近打开的文件。
#[cfg(unix)]
#[test]
fn changes_on_a_remote_host_are_patched_in_one_trip() {
    use std::os::unix::ffi::OsStrExt;

    let local =
        winc_config::files::canonicalize(crate::test_util::scratch("patch-remote")).unwrap();
    for file in ["src/main.rs", "src/old.rs", "empty/.keep", "README.md"] {
        let path = local.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    std::fs::write(local.join(".gitignore"), "*.log\n").unwrap();
    let target = crate::test_util::loopback("patch-remote");
    let root = winc_backend::virtual_path(&target, local.as_os_str().as_bytes());
    let base = FileIndex::collect_now(&root).files;
    let cancel = AtomicBool::new(false);

    std::fs::write(local.join("src/new.rs"), "").unwrap();
    std::fs::write(local.join("empty/added.rs"), "").unwrap();
    std::fs::write(local.join("src/main.rs"), "changed").unwrap();
    std::fs::write(local.join("src/trace.log"), "").unwrap();
    std::fs::remove_file(local.join("src/old.rs")).unwrap();
    let changed: Vec<PathBuf> = [
        "src/new.rs",
        "empty/added.rs",
        "src/main.rs",
        "src/trace.log",
    ]
    .iter()
    .chain(&["src/old.rs"])
    .map(|rel| winc_backend::join(&root, rel))
    .collect();
    let before = winc_backend::remote::requests(&target);
    let patched = patch(&root, &base, &changed, &cancel).unwrap();
    assert_eq!(winc_backend::remote::requests(&target) - before, 1);
    let table = patched.files.unwrap();
    assert_eq!(
        contents(&table).0,
        [
            ".gitignore",
            "empty/.keep",
            "empty/added.rs",
            "README.md",
            "src/main.rs",
            "src/new.rs"
        ]
    );
    assert_eq!(patched.missing, ["src/old.rs"]);
    // 只是内容变了：文件表不变。
    let unchanged = patch(&root, &base, &changed[2..3], &cancel).unwrap();
    assert!(unchanged.files.is_none() && unchanged.missing.is_empty());
    winc_backend::remote::disconnect(&target);
    let _ = std::fs::remove_dir_all(&local);
}
