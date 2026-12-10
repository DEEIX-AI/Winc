//! 日志标签数据的测试：重取时保留旧提交、换仓库时清空、同一时刻只有一个请求、批量递增、
//! 详情缓存的上限。

use super::*;
use crate::git::Change;

fn commit(oid: &str, parents: &[&str]) -> Commit {
    Commit {
        oid: oid.to_owned(),
        parents: parents.iter().map(|p| (*p).to_owned()).collect(),
        author: String::new(),
        email: String::new(),
        time: 0,
        local: String::new(),
        refs: Vec::new(),
        subject: oid.to_owned(),
        links: None,
    }
}

/// 取一批并交回 `commits`（返回交回结果 `Arrival`，供断言判断）。
fn load(view: &mut LogView, commits: Vec<Commit>) -> Arrival {
    let request = view.begin().expect("应当发出请求");
    view.finish(request.generation, Ok(commits))
}

#[test]
fn a_reload_keeps_the_old_commits_until_the_first_batch_arrives() {
    let mut view = LogView::new();
    let arrival = load(
        &mut view,
        vec![commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])],
    );
    assert_eq!(arrival, Arrival::Applied { first: true });
    assert!(view.complete, "不满一批：取完了");
    view.selected = Some(1);
    view.details = Some(Details {
        oid: "b".into(),
        files: Some(Vec::new()),
        ..Details::default()
    });
    assert_eq!(view.next_skip(), 3);

    // 重取后旧提交仍保留，选中项和它的详情也在，下一批从头取。
    view.reset();
    assert!(view.stale && !view.complete);
    assert_eq!(view.commits.len(), 3);
    assert_eq!(view.selected, Some(1));
    assert!(view.details.as_ref().is_some_and(|d| d.files.is_some()));
    assert_eq!(view.next_skip(), 0);

    // 第一批到达时整体替换，提交图从头计算。
    let arrival = load(&mut view, vec![commit("d", &["c"]), commit("c", &["b"])]);
    assert_eq!(arrival, Arrival::Applied { first: true });
    assert!(!view.stale);
    assert_eq!(view.commits.len(), 2);
    assert_eq!(view.graph.len(), 2);
    assert_eq!(view.selected, None);
    assert_eq!(view.commits[0].oid, "d");
    assert_eq!(view.next_skip(), 2);

    // 没有任何提交时重取，不保留旧内容。
    let mut empty = LogView::new();
    empty.reset();
    assert!(!empty.stale);
}

#[test]
fn another_repository_starts_over_and_drops_the_running_request() {
    let mut view = LogView::new();
    load(&mut view, vec![commit("b", &["a"]), commit("a", &[])]);
    view.selected = Some(0);
    view.details = Some(Details {
        oid: "b".into(),
        ..Details::default()
    });
    view.query.text = "fix".into();
    view.compare = Some(Compare::default());
    view.reset();
    let running = view.begin().unwrap();
    let request = view.compare_request;

    view.restart(Some("/other".into()), vec!["main".into()]);
    assert!(view.commits.is_empty() && !view.stale);
    assert!(view.selected.is_none() && view.details.is_none() && view.compare.is_none());
    assert_eq!(view.root.as_deref(), Some(std::path::Path::new("/other")));
    assert_eq!(view.query.branches, ["main"]);
    assert!(view.query.text.is_empty());
    assert_ne!(view.compare_request, request);

    // 旧仓库的那一批交回来时作废，按新仓库再取一次。
    assert_eq!(view.begin(), None);
    let late = vec![commit("old", &[])];
    assert_eq!(view.finish(running.generation, Ok(late)), Arrival::Refetch);
    assert!(view.commits.is_empty());
    assert!(view.begin().is_some());
}

#[test]
fn only_one_request_runs_and_a_reload_meanwhile_fetches_again() {
    let mut view = LogView::new();
    let first = view.begin().unwrap();
    assert_eq!((first.skip, first.max), (0, BATCH));
    assert!(view.is_loading());
    // 已经在取：不再发。
    assert_eq!(view.begin(), None);

    // 取的过程中修改筛选条件：先不发请求，正在运行的那一批结果作废，按新条件再取一次。
    view.reset();
    assert!(!view.is_loading());
    assert_eq!(view.begin(), None);
    assert!(view.is_loading(), "排着队等再取");
    let late = vec![commit("x", &[])];
    assert_eq!(view.finish(first.generation, Ok(late)), Arrival::Refetch);
    assert!(view.commits.is_empty());
    let again = view.begin().unwrap();
    assert_ne!(again.generation, first.generation);

    // 取的过程中重取、之后没有再次请求：交回来的结果丢弃。
    view.reset();
    assert_eq!(
        view.finish(again.generation, Ok(Vec::new())),
        Arrival::Dropped
    );
    assert!(!view.is_loading());

    // 失败时记下原因，不再往下取。
    let request = view.begin().unwrap();
    let arrival = view.finish(request.generation, Err("还没有提交".into()));
    assert_eq!(arrival, Arrival::Applied { first: true });
    assert_eq!(view.error.as_deref(), Some("还没有提交"));
    assert!(view.complete);
    assert_eq!(view.begin(), None);
}

/// 回归：日志每帧在全部提交里找 `HEAD` 所在的行；取回来时记下，重取之后重新记。
#[test]
fn the_head_row_is_noted_as_commits_arrive() {
    let with = |oid: &str, parents: &[&str], refs: Vec<Ref>| Commit {
        refs,
        ..commit(oid, parents)
    };
    let mut view = LogView::new();
    assert_eq!(view.head_row(), None);
    load(
        &mut view,
        vec![
            with("c", &["b"], vec![Ref::Branch("x".into())]),
            with("b", &["a"], vec![Ref::Head("main".into())]),
            commit("a", &[]),
        ],
    );
    assert_eq!(view.head_row(), Some(1));
    // 重取后第一批到达才替换旧内容，`HEAD` 随之重新记录。
    view.reset();
    assert_eq!(view.head_row(), Some(1));
    load(&mut view, vec![with("d", &["c"], vec![Ref::Detached])]);
    assert_eq!(view.head_row(), Some(0));
}

/// 提交是否在 `HEAD` 上按父提交判断；列表连不起来时说不准。
#[test]
fn commits_on_head_follow_the_parents() {
    // main: a ← b ← d（HEAD），side: b ← c。
    let mut view = LogView::new();
    let mut head = commit("d", &["b"]);
    head.refs.push(Ref::Head("main".into()));
    view.commits = vec![
        head,
        commit("c", &["b"]),
        commit("b", &["a"]),
        commit("a", &[]),
    ];
    assert_eq!(view.on_head("d"), Some(true));
    assert_eq!(view.on_head("b"), Some(true));
    assert_eq!(view.on_head("a"), Some(true));
    assert_eq!(view.on_head("c"), Some(false));
    assert_eq!(view.on_head("x"), None);
    view.query.authors.push("t".into());
    assert_eq!(view.on_head("c"), None);
    view.query.authors.clear();
    view.commits[0].refs.clear();
    assert_eq!(view.on_head("b"), None);
}

/// 重取时先到的按提交号找到的提交换掉旧提交；其余提交随后接在它后面，仍是第一批。作废的重取
/// 先到的提交丢弃。
#[test]
fn a_pinned_commit_replaces_the_old_rows_before_the_first_batch() {
    let oids = |view: &LogView| {
        view.commits
            .iter()
            .map(|c| c.oid.clone())
            .collect::<Vec<_>>()
    };
    let mut view = LogView::new();
    load(&mut view, vec![commit("c", &["b"]), commit("b", &[])]);
    view.reset();
    let request = view.begin().unwrap();
    assert_eq!(
        view.finish_pinned(request.generation, commit("p", &[])),
        Arrival::Applied { first: true }
    );
    assert!(!view.stale);
    assert_eq!(oids(&view), ["p"]);
    // 同一次重取只有一个按提交号找到的提交。
    let again = view.finish_pinned(request.generation, commit("q", &[]));
    assert_eq!(again, Arrival::Dropped);
    let rest = view.finish(request.generation, Ok(vec![commit("b", &[])]));
    assert_eq!(rest, Arrival::Applied { first: true });
    assert_eq!(oids(&view), ["p", "b"]);

    view.reset();
    let request = view.begin().unwrap();
    view.reset();
    let late = view.finish_pinned(request.generation, commit("p", &[]));
    assert_eq!(late, Arrival::Dropped);
}

/// `⌘` 单击逐个切换选中的提交，只剩的一个不取消；重取之后只留选中的那一个。
#[test]
fn clicking_with_the_command_key_toggles_commits_one_by_one() {
    let mut view = LogView::new();
    view.selected = Some(2);
    assert_eq!(view.toggled_rows(4), [2, 4]);
    assert_eq!(view.toggled_rows(2), [2]);
    view.marked = vec![1, 2, 4];
    assert_eq!(view.toggled_rows(2), [1, 4]);
    assert_eq!(view.toggled_rows(0), [0, 1, 2, 4]);
    assert_eq!(view.selected_rows(), [1, 2, 4]);
    assert!(view.multi_selected());

    // 一段里再点一个，把这一段拆开。
    view.marked.clear();
    (view.selected, view.anchor) = (Some(1), Some(3));
    assert_eq!(view.selected_rows(), [1, 2, 3]);
    assert_eq!(view.toggled_rows(2), [1, 3]);

    view.marked = vec![1, 3];
    view.compare = Some(Compare::merging(vec!["b".into(), "a".into()]));
    view.reset();
    assert!(view.marked.is_empty() && !view.multi_selected());
    assert_eq!(view.compare, None, "合并的改动随选中的提交作废");
}

/// 几个不相连的提交合并成一个文件列表：同一个文件合成一项，沿着改名接上，先加入又删除的不
/// 列出；各提交的改动取齐之前不合并，被几个提交改动的文件重算行数之后才列出。
#[test]
fn picked_commits_merge_into_one_list_of_files() {
    let file = |path: &str, from: Option<&str>, change, lines| CommitFile {
        path: path.into(),
        from: from.map(Into::into),
        change,
        lines,
    };
    let part = |oid: &str, base: &str, files| Part {
        oid: oid.into(),
        base: Some(base.into()),
        files,
    };
    let picked = ["c3", "c2", "c1"].map(String::from).to_vec();
    let mut compare = Compare::merging(picked);
    assert_eq!((compare.from.as_str(), compare.to.as_str()), ("c1", "c3"));
    assert_eq!(compare.commits, Some(3));

    // 各提交的改动到达的先后不影响合并，合并按 `picked` 的顺序；重复的、不是所选的忽略。
    let a = |lines| file("a", None, Change::Modified, lines);
    compare.add_part(part(
        "c3",
        "p3",
        vec![a(Some((2, 1))), file("d", Some("c"), Change::Renamed, None)],
    ));
    compare.add_part(part("c3", "p3", Vec::new()));
    compare.add_part(part("x", "px", vec![a(None)]));
    compare.add_part(part(
        "c1",
        "p1",
        vec![
            a(Some((1, 0))),
            file("b", None, Change::Added, Some((3, 0))),
            file("c", None, Change::Modified, Some((1, 1))),
        ],
    ));
    assert_eq!(compare.files, None, "c2 还没有取回");
    compare.add_part(part(
        "c2",
        "p2",
        vec![
            file("b", None, Change::Deleted, Some((0, 3))),
            file("e", None, Change::Added, Some((5, 0))),
            file("c", Some("c"), Change::Modified, Some((1, 0))),
        ],
    ));

    // 被几个所选提交改动的文件（a、c→d）要重算行数：对照的两个版本相同的归为一组，只交出
    // 一次；重算好之前不列出。
    assert_eq!(compare.files, None);
    let path = std::path::PathBuf::from;
    assert_eq!(
        compare.take_recounts(),
        [Recount {
            old: Some("p1".into()),
            new: "c3".into(),
            paths: vec![path("a"), path("c"), path("d")],
        }]
    );
    assert!(compare.take_recounts().is_empty());

    let counted = vec![file("a", None, Change::Modified, Some((1, 1)))];
    compare.apply_counts(Ok(counted));
    let files = compare.files.as_ref().unwrap();
    let got: Vec<_> = files
        .iter()
        .map(|f| {
            (
                f.path.to_str().unwrap(),
                f.from.as_deref(),
                f.change,
                f.lines,
            )
        })
        .collect();
    // 重算的 a 取真实差异，不是各提交的相加 (3, 1)；c→d 两个版本之间没有改动，不再列出；只被
    // c2 改动的 e 不重算。
    assert_eq!(
        got,
        [
            ("a", None, Change::Modified, Some((1, 1))),
            ("e", None, Change::Added, Some((5, 0))),
        ]
    );
    let spans: Vec<_> = compare
        .spans
        .iter()
        .map(|(old, new)| (old.as_deref(), new.as_str()))
        .collect();
    assert_eq!(spans, [(Some("p1"), "c3"), (Some("p2"), "c2")]);

    let mut failed = Compare::merging(vec!["c2".into(), "c1".into()]);
    failed.fail("超时".into());
    failed.add_part(part("c1", "p1", Vec::new()));
    assert_eq!(failed.files, Some(Vec::new()));
    assert!(failed.parts.is_empty());
}

/// 重算行数时认不出对应的文件就保留相加的行数，不会把文件丢掉或列错：取回失败，或者改名没有
/// 配上（比如只取回了旧路径的删除）。
#[test]
fn recounting_keeps_the_sums_it_cannot_replace() {
    let file = |path: &str, from: Option<&str>, change, lines| CommitFile {
        path: path.into(),
        from: from.map(Into::into),
        change,
        lines: Some(lines),
    };
    let merged = || {
        let mut compare = Compare::merging(vec!["c2".into(), "c1".into()]);
        let part = |oid: &str, base: &str, files| Part {
            oid: oid.into(),
            base: Some(base.into()),
            files,
        };
        let c1 = vec![
            file("a", None, Change::Modified, (1, 0)),
            file("x", None, Change::Modified, (2, 0)),
        ];
        let c2 = vec![
            file("a", None, Change::Modified, (1, 1)),
            file("y", Some("x"), Change::Renamed, (0, 0)),
        ];
        compare.add_part(part("c1", "p1", c1));
        compare.add_part(part("c2", "p2", c2));
        compare
    };
    let lines = |compare: &Compare| {
        let files = compare.files.as_ref().unwrap();
        let shown: Vec<_> = files
            .iter()
            .map(|f| (f.path.to_str().unwrap().to_owned(), f.lines))
            .collect();
        shown
    };
    let kept = [
        ("a".to_owned(), Some((2, 1))),
        ("y".to_owned(), Some((2, 0))),
    ];

    let mut compare = merged();
    assert_eq!(compare.take_recounts().len(), 1);
    compare.apply_counts(Err("超时".into()));
    assert_eq!(lines(&compare), kept);
    assert_eq!(compare.error, None, "只是没能重算，列表照常显示");

    let mut compare = merged();
    let counted = vec![
        file("a", None, Change::Modified, (1, 1)),
        file("x", None, Change::Deleted, (0, 3)),
        file("y", None, Change::Added, (3, 0)),
    ];
    compare.apply_counts(Ok(counted));
    assert_eq!(
        lines(&compare),
        [("a".to_owned(), Some((1, 1))), kept[1].clone()],
        "y 取回的是新文件，与改名对不上"
    );

    // 没有等着重算的合并时忽略。
    compare.apply_counts(Ok(Vec::new()));
    assert_eq!(compare.files.as_ref().map(Vec::len), Some(2));
}
