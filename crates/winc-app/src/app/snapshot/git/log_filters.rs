//! Git 日志的日期、路径筛选，详情里的所在分支、按目录分组的文件，以及左侧的分支面板。

use super::*;
use crate::app::git::log::{BranchRow, LogTarget};
use crate::app::input::context_menu::{MenuCommand, MenuTarget};

/// 在仓库 `root` 里数 `git log --all` 加上 `args` 列出的提交。
fn count(root: &Path, args: &[&str]) -> usize {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["log", "--all", "--exclude=refs/stash", "--oneline"])
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).lines().count()
}

#[test]
fn log_filters_by_date_and_path_and_lists_the_containing_branches() {
    let Some((mut app, root)) = history_app("git-log-more-filters", 10, false) else {
        return;
    };
    show_all_log(&mut app);
    paint(&mut app);
    let listed = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .log
            .as_deref()
            .unwrap()
            .commits
            .len()
    };
    let all = listed(&app);
    assert_eq!(all, count(&root, &[]));

    // 日期：最近 7 天，与 `git log --since` 一致；改回全部日期。测试仓库每天一个提交，正好有
    // 一个在「7 天前」的分界上，筛选前后各数一次，和其中之一相同即可。
    let before = count(&root, &["--since=7.days.ago"]);
    app.press_log(LogTarget::Date);
    app.run_menu_command(MenuCommand::LogSince(7));
    let after = count(&root, &["--since=7.days.ago"]);
    assert!(after > 0 && before < all);
    assert!([before, after].contains(&listed(&app)));
    app.open_context_menu(MenuTarget::LogDate, (0.0, 0.0));
    app.run_menu_command(MenuCommand::LogSince(0));
    assert_eq!(listed(&app), all);

    // 路径：菜单里列出仓库根目录下的目录；输入的路径也算上，再选一次去掉。
    paint(&mut app);
    app.press_log(LogTarget::Path);
    assert!(app.git.log.paths.iter().any(|p| p == "src"));
    app.overlays.context_menu = None;
    app.toggle_log_path("src/login.rs".into());
    assert_eq!(listed(&app), count(&root, &["--", "src/login.rs"]));
    assert!(listed(&app) < all);
    app.toggle_log_path("src/login.rs".into());
    assert_eq!(listed(&app), all);

    // 所在分支：选中 `HEAD` 以后停一会儿才查（连续移动时不查），查到的含当前分支 `main`。
    let head = app
        .editor
        .active()
        .unwrap()
        .log
        .as_deref()
        .unwrap()
        .head_row();
    app.select_log_row(head.unwrap());
    let branches = |app: &App| {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        view.details.as_ref().and_then(|d| d.branches.clone())
    };
    assert!(branches(&app).is_none());
    app.log_tick(std::time::Instant::now() + std::time::Duration::from_secs(1));
    app.poll_log();
    assert!(branches(&app).is_some_and(|b| b.iter().any(|n| n == "main")));
}

#[test]
fn a_path_filtered_log_keeps_its_graph_and_real_parents() {
    let Some((mut app, root)) = history_app("git-log-path-graph", 10, false) else {
        return;
    };
    show_all_log(&mut app);
    app.toggle_log_path("src/login.rs".into());
    paint(&mut app);
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    // 按路径筛选仍然画提交图：父提交改写成往下最近一个也改过这个文件的提交，都在列表里。
    assert!(!view.query.graphless());
    let oids: Vec<String> = view.commits.iter().map(|c| c.oid.clone()).collect();
    let newest = view.commits[0].clone();
    assert!(newest.parents.iter().all(|p| oids.contains(p)));

    // 详情里的文件和真正的第一个父提交比，只是这个提交自己的改动。
    app.select_log_row(0);
    let out = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", &format!("{}^1", newest.oid)])
        .output()
        .unwrap();
    let real = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    let details = view.details.as_ref().unwrap();
    assert_eq!(details.base.as_deref(), Some(real.as_str()));
    let files = details.files.as_ref().unwrap();
    assert!(files.iter().any(|f| f.path.ends_with("src/login.rs")));
}

/// 日志的分支筛选支持全部分支、仅本地分支与仅远程分支三种模式，分支面板与标题栏分支选择器同步生效。
#[test]
fn log_branch_filter_supports_local_remote_and_all_modes() {
    use winc_editor::git::BranchScope;

    let Some((mut app, root)) = git_app("git-log-branch-scope", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "shared base"]);
    git_in(&root, &["switch", "-c", "local-only"]);
    git_in(
        &root,
        &["commit", "-q", "--allow-empty", "-m", "local commit"],
    );
    git_in(&root, &["switch", "main"]);
    git_in(&root, &["checkout", "--detach", "-q", "main"]);
    git_in(
        &root,
        &["commit", "-q", "--allow-empty", "-m", "remote commit"],
    );
    git_in(
        &root,
        &["update-ref", "refs/remotes/origin/remote-only", "HEAD"],
    );
    git_in(&root, &["switch", "main"]);
    app.git_refresh();
    show_all_log(&mut app);
    paint(&mut app);

    let subjects = |app: &App| -> Vec<String> {
        app.log_view()
            .unwrap()
            .commits
            .iter()
            .map(|c| c.subject.clone())
            .collect()
    };

    // 全部分支包含本地与远程的提交。
    let all = subjects(&app);
    assert!(all.iter().any(|s| s == "local commit"), "{all:?}");
    assert!(all.iter().any(|s| s == "remote commit"), "{all:?}");
    assert_eq!(app.log_branch_scope(), Some(BranchScope::All));

    // 通过分支面板选择「本地分支」。
    let local_row = app
        .log_branch_rows()
        .iter()
        .position(|r| *r == BranchRow::LocalAll)
        .unwrap();
    app.press_log(LogTarget::BranchRow(local_row));
    let locals = subjects(&app);
    assert_eq!(app.log_branch_scope(), Some(BranchScope::Local));
    assert!(locals.iter().any(|s| s == "local commit"), "{locals:?}");
    assert!(!locals.iter().any(|s| s == "remote commit"), "{locals:?}");

    // 通过分支选择器切换到「远程分支」。
    app.press_log(LogTarget::Branch);
    assert_eq!(
        app.overlays.picker.branch_rows.as_ref().unwrap()[app.overlays.picker.selected],
        BranchRow::LocalAll
    );
    let remote_row = app
        .overlays
        .picker
        .branch_rows
        .as_ref()
        .unwrap()
        .iter()
        .position(|r| *r == BranchRow::RemoteAll)
        .unwrap();
    app.overlays.picker.selected = remote_row;
    app.picker_accept();
    let remotes = subjects(&app);
    assert_eq!(app.log_branch_scope(), Some(BranchScope::Remote));
    assert!(!remotes.iter().any(|s| s == "local commit"), "{remotes:?}");
    assert!(remotes.iter().any(|s| s == "remote commit"), "{remotes:?}");

    // 清除筛选后恢复全部分支。
    app.press_log(LogTarget::ClearFilters);
    assert_eq!(app.log_branch_scope(), Some(BranchScope::All));
    let all = subjects(&app);
    assert!(all.iter().any(|s| s == "local commit"), "{all:?}");
    assert!(all.iter().any(|s| s == "remote commit"), "{all:?}");
    let _ = std::fs::remove_dir_all(&root);
}
