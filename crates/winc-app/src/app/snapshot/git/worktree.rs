//! 工作树的测试：项目菜单里的一组、分支被其他工作树签出、在当前窗口打开，以及附属工作树的徽章。

use super::*;

/// 在仓库 `root` 旁边用新分支 `feat` 签出一个工作树，返回该目录（解析过符号链接）。
fn add_worktree(root: &Path) -> PathBuf {
    let name = format!("{}-feat", root.file_name().unwrap().to_string_lossy());
    let linked = root.with_file_name(name);
    let _ = std::fs::remove_dir_all(&linked);
    git_in(
        root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat",
            linked.to_str().unwrap(),
        ],
    );
    winc_config::files::canonicalize(linked).unwrap()
}

/// 关闭已打开的对话框，重新打开新建工作树对话框并输入分支名 `name`。
fn fill_dialog(app: &mut App, name: &str) {
    app.close_form_dialog();
    app.open_worktree_dialog();
    // 留在当前目录，随后检查仓库里的变化。
    app.overlays.form_dialog.as_mut().unwrap().new_window = true;
    app.edit_field(|f| f.insert(name));
}

/// 在对话框里输入 `name`，按「创建」。
fn create(app: &mut App, name: &str) {
    fill_dialog(app, name);
    app.submit_form_dialog();
}

/// 返回对话框输入 `name` 后按「创建」会生成的计划。
fn plan(app: &mut App, name: &str) -> crate::app::git::form::FormPlan {
    fill_dialog(app, name);
    let plan = app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    app.close_form_dialog();
    plan
}

#[test]
fn worktrees_are_created_removed_and_pruned() {
    use crate::app::git::branch::BranchOp;
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};

    let Some((mut app, root)) = git_app("git-worktree-life", false) else {
        return;
    };
    app.trash = delete_for_test;
    let trees = root.with_file_name(format!(
        "{}.worktrees",
        root.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_dir_all(&trees);
    // 被忽略的 `.env` 按配置复制到新工作树。
    std::fs::write(root.join(".git").join("info").join("exclude"), ".env\n").unwrap();
    std::fs::write(root.join(".env"), "KEY=1").unwrap();
    app.config.git_worktree_copy = vec![".env".to_owned()];

    // 只有一个工作树：分支菜单中显示创建位置。
    assert_eq!(
        app.worktree_dir_hint("feat/x"),
        format!("{}/feat-x", winc_editor::display_name(&trees))
    );
    create(&mut app, "feat/x");
    assert!(app.overlays.form_dialog.is_none());
    let feat = trees.join("feat-x");
    assert_eq!(std::fs::read_to_string(feat.join(".env")).unwrap(), "KEY=1");
    assert_eq!(app.git.worktrees.len(), 2);
    assert_eq!(app.git.worktrees[1].branch(), Some("feat/x"));

    // 分支菜单：已有的分支签出到新工作树。
    git_in(&root, &["branch", "other"]);
    app.git_refresh();
    let other = app
        .git
        .branches
        .iter()
        .position(|b| b.name == "other")
        .unwrap();
    choose_in_branch_menu(
        &mut app,
        MenuCommand::GitBranch(BranchOp::NewWorktree, other),
    );
    assert_eq!(app.git.worktrees.len(), 3);
    assert!(trees.join("other").join(".git").is_file());

    // 对话框里输入已有的名字：已有分支直接签出，被其他工作树占用时切换过去，当前分支不可用。
    git_in(&root, &["branch", "spare"]);
    app.git_refresh();
    let spare = plan(&mut app, "spare");
    assert!(spare.enabled && !spare.base_enabled);
    assert_eq!((spare.confirm, spare.base.as_str()), ("创建", "现有分支"));
    let held = plan(&mut app, "feat/x");
    assert!(held.enabled && held.confirm == "打开");
    assert_eq!(
        held.dir
            .map(|d| winc_config::files::canonicalize(d).unwrap()),
        Some(winc_config::files::canonicalize(trees.join("feat-x")).unwrap())
    );
    let main = plan(&mut app, "main");
    assert!(!main.enabled);
    assert_eq!(
        main.problem.as_deref(),
        Some("当前分支无法在其他工作树中签出")
    );
    let fresh = plan(&mut app, "brand-new");
    assert!(fresh.enabled && fresh.base_enabled && fresh.problem.is_none());
    assert_eq!(fresh.base, "main（当前分支）");
    let empty = plan(&mut app, "");
    assert!(!empty.enabled && empty.problem.is_none());
    // 「-」开头的名字会被 `git branch` 当成选项：不建。
    let dash = plan(&mut app, "--unset-upstream");
    assert!(!dash.enabled);
    assert_eq!(dash.problem.as_deref(), Some("分支名称不得以「-」开头"));
    create(&mut app, "--unset-upstream");
    assert_eq!(app.git.worktrees.len(), 3);
    // 建不了时对话框保留，原因写在输入框里。
    assert!(app.overlays.form_dialog.is_some());
    create(&mut app, "main");
    assert_eq!(app.git.worktrees.len(), 3);
    create(&mut app, "spare");
    let at = |app: &App, dir: &Path| {
        let dir = winc_config::files::canonicalize(dir).unwrap();
        app.git
            .worktrees
            .iter()
            .position(|w| w.path == dir)
            .unwrap()
    };
    let spare = trees.join("spare");
    assert_eq!(app.git.worktrees[at(&app, &spare)].branch(), Some("spare"));
    // 日志里的提交：游离地签出，目录用短提交号。
    let oid = app.git.status.as_ref().unwrap().oid.clone().unwrap();
    app.new_worktree_at(oid.clone(), None);
    let short = &oid[..7];
    assert!(trees.join(short).join(".git").is_file());
    assert_eq!(app.git.worktrees.len(), 5);
    for dir in [trees.join(short), spare] {
        let i = at(&app, &dir);
        app.remove_worktree(i);
        assert!(!dir.exists());
    }
    assert_eq!(app.git.worktrees.len(), 3);

    // 移除：有改动也能移除（确认框写明），目录被删除，已合并的分支一起删掉。
    std::fs::write(feat.join("scratch.txt"), "x").unwrap();
    let i = at(&app, &feat);
    let target = MenuTarget::Location(feat.clone(), Some(i));
    app.open_context_menu(target, (0.0, 0.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::LocationRemove, true)));
    app.overlays.context_menu = None;
    app.remove_worktree(i);
    assert!(!feat.exists());
    assert_eq!(app.git.worktrees.len(), 2);
    assert!(app.git.branches.iter().all(|b| b.name != "feat/x"));

    // 目录在外部被删除：标记为可清理，清理后只剩一个工作树。
    std::fs::remove_dir_all(trees.join("other")).unwrap();
    app.git_refresh();
    assert!(app.git.worktrees.iter().any(|w| w.prunable));
    // 该分支所在的工作树已被删除，git 仍不允许再次签出：签出项灰显，对话框提示先清理。
    assert_eq!(app.git.stale_branches(), ["other"]);
    assert!(app.git.held_branches().is_empty());
    let stale = plan(&mut app, "other").problem.unwrap_or_default();
    assert!(stale.contains("请先清理"), "{stale}");
    create(&mut app, "other");
    assert_eq!(app.git.worktrees.len(), 2);
    app.prune_worktrees();
    assert!(app.git.worktrees.len() < 2);

    let _ = std::fs::remove_dir_all(&trees);
    let _ = std::fs::remove_dir_all(&root);
}

/// 同一个仓库的工作树之间切换时读过的状态留着，换到别的仓库时不留。
#[test]
fn only_worktrees_of_the_repository_share_its_state() {
    let Some((mut app, root)) = git_app("git-worktree-share", false) else {
        return;
    };
    let linked = add_worktree(&root);
    app.git_refresh();
    assert!(app.git.shares_repository(&linked));
    assert!(app.git.shares_repository(&root));
    assert!(!app.git.shares_repository(Path::new("/elsewhere")));
    let _ = std::fs::remove_dir_all(&linked);
    let _ = std::fs::remove_dir_all(&root);
}

/// 子模块的主工作树是它的目录，不是 `git` 写的 Git 目录：工作树能列出、切换，主分支不算被别的
/// 工作树签出；新工作树放在最外层仓库旁边，不放进主仓库的工作目录里。
#[test]
fn submodule_worktrees_are_listed_and_placed_beside_the_superproject() {
    let base = search_folder("git-submodule-worktrees");
    let (source, main) = (base.join("sub-src"), base.join("main"));
    for repo in [&source, &main] {
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
        if !make_repo(repo) {
            return;
        }
    }
    let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
    git_in(
        &main,
        &[&add[..], &[source.to_str().unwrap(), "s1"]].concat(),
    );
    git_in(&main, &["commit", "-qam", "sub"]);
    let mut app = app_with(&main, false);
    app.config.repository_scan_depth = Some(1);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let main = app.git.repositories[0].clone();
    let sub = (app.git.repositories.iter())
        .position(|r| r.ends_with("s1"))
        .unwrap();
    let s1 = app.git.repositories[sub].clone();
    let trees = main.with_file_name("main.worktrees");
    app.git_switch_repository(sub);
    app.git_refresh();
    assert_eq!(app.worktree_dir_hint("feat"), "main.worktrees/s1-feat");

    create(&mut app, "feat");
    app.git_refresh();
    let paths: Vec<&Path> = app.git.worktrees.iter().map(|w| w.path.as_path()).collect();
    assert_eq!(paths, [s1.as_path(), trees.join("s1-feat").as_path()]);
    assert_eq!(app.git.current_worktree(), Some(0));
    assert_eq!(app.git.held_branches(), ["feat"]);
    assert_eq!(app.new_worktree_dir("next"), Some(trees.join("s1-next")));

    // 工作树选择器列出两个，当前的是子模块的目录；仓库选择器里子模块一行也指向它。
    app.run_action(Action::ShowCommit);
    app.open_places(false);
    let rows = app.overlays.picker.location_rows.clone().unwrap();
    let current: Vec<&Path> = (rows.iter().filter(|r| r.current))
        .map(|r| r.path.as_path())
        .collect();
    assert_eq!((rows.len(), current), (2, vec![s1.as_path()]));
    app.close_picker();
    app.open_places(true);
    let rows = app.overlays.picker.location_rows.clone().unwrap();
    assert!(rows.iter().any(|r| r.current && r.path == s1));
    assert!(
        rows.iter()
            .all(|r| !r.path.components().any(|c| c.as_os_str() == ".git"))
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn commit_worktrees_and_stashes_drawers_can_be_drag_resized() {
    use crate::app::CommitDrawer;

    let Some((mut app, root)) = git_app("git-drawer-resize", false) else {
        return;
    };
    let extra = root.with_file_name("git-drawer-resize-wt");
    let _ = std::fs::remove_dir_all(&extra);
    git_in(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "wt-branch",
            extra.to_str().unwrap(),
        ],
    );
    std::fs::write(root.join("a.txt"), "stashed\n").unwrap();
    git_in(&root, &["stash", "push", "-q", "-m", "s1"]);

    app.run_action(Action::ShowCommit);
    app.git_refresh();
    app.git.commit.worktrees.open = true;
    app.git.commit.stashes.open = true;
    app.track_worktree_height();
    app.track_stash_height();

    let wt_div = app.commit_drawer_divider(CommitDrawer::Worktrees);
    let st_div = app.commit_drawer_divider(CommitDrawer::Stashes);
    assert!(wt_div.h > 0.0 && st_div.h > 0.0);

    // 向上拖动储藏和工作树上沿分隔线后高度增加，且改动列表保留最小可用高度。
    let size = app.commit_parts().stashes.unwrap().h;
    app.drag_commit_drawer(CommitDrawer::Stashes, st_div.y + 3.0, size, st_div.y - 77.0);
    let parts = app.commit_parts();
    assert!(parts.stashes.unwrap().h > size);
    assert!(parts.list.h >= 4.0 * crate::app::COMMIT_ROW - 0.5);

    let size = app.commit_parts().worktrees.unwrap().h;
    app.drag_commit_drawer(
        CommitDrawer::Worktrees,
        wt_div.y + 3.0,
        size,
        wt_div.y - 57.0,
    );
    let parts = app.commit_parts();
    assert!(parts.worktrees.unwrap().h > size);
    assert!(parts.list.h >= 4.0 * crate::app::COMMIT_ROW - 0.5);

    // 双击分隔线重置为自动高度。
    app.reset_commit_drawer_height(CommitDrawer::Worktrees);
    assert_eq!(app.git.commit.worktrees.custom_height, None);

    let _ = std::fs::remove_dir_all(&extra);
    let _ = std::fs::remove_dir_all(&root);
}
