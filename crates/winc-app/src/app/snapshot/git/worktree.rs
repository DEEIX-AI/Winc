//! 工作树的测试：项目菜单里的一组、分支被其他工作树签出、在当前窗口打开，以及附属工作树的徽章。

use super::*;
use crate::app::git::branch::picker::BranchRow;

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

/// 返回分支选择器中选中的一行。
fn picked_row(app: &App) -> Option<BranchRow> {
    let rows = app.overlays.picker.branch_rows.as_deref()?;
    rows.get(app.overlays.picker.selected).cloned()
}

/// 分支选择器中选中的一行是分支时返回它的名字。
fn picked_branch(app: &App) -> Option<&str> {
    match picked_row(app)? {
        BranchRow::Branch { index, .. } => Some(app.git.branches[index].name.as_str()),
        _ => None,
    }
}

/// 返回对话框输入 `name` 后按「创建」会生成的计划。
fn plan(app: &mut App, name: &str) -> crate::app::git::form::FormPlan {
    fill_dialog(app, name);
    let plan = app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    app.close_form_dialog();
    plan
}

#[test]
fn worktrees_show_in_the_location_picker_and_the_branch_menu() {
    use crate::app::git::branch::BranchOp;
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};

    let Some((mut app, root)) = git_app("git-worktrees", false) else {
        return;
    };
    // 只有一个工作树：没有位置行。
    assert!(!app.git_has_locations());

    let linked = add_worktree(&root);
    app.git_refresh();
    assert_eq!(app.git.worktrees.len(), 2);
    assert_eq!(app.git.current_worktree(), Some(0));

    // 位置选择器：两个工作树排在仓库下面，当前的选中，另一个显示分支。
    assert!(app.git_has_locations());
    app.run_action(Action::ShowCommit);
    app.open_places(false);
    let rows = app.overlays.picker.location_rows.clone().unwrap();
    let places: Vec<_> = rows.to_vec();
    assert_eq!(places.len(), 2);
    // 只有一个仓库时工作树直接列出，没有分组和缩进。
    assert!(places.iter().all(|place| place.depth == 0));
    assert!(places[0].current);
    assert_eq!(places[1].label, winc_editor::display_name(&linked));
    assert_eq!(places[1].worktree, Some(1));
    // 操作菜单：主工作树和当前的工作树不能移除，附属的可以。
    app.open_context_menu(
        MenuTarget::Location(places[1].path.clone(), Some(1)),
        (0.0, 0.0),
    );
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::LocationNewWindow, true)));
    assert!(commands.contains(&(MenuCommand::LocationRemove, true)));
    app.open_context_menu(
        MenuTarget::Location(places[0].path.clone(), Some(0)),
        (0.0, 0.0),
    );
    assert!(
        !menu_commands(&app)
            .iter()
            .any(|(c, _)| *c == MenuCommand::LocationRemove)
    );
    app.overlays.context_menu = None;
    app.close_picker();

    // 分支菜单：`feat` 已被其他工作树签出，「签出」表示切换过去，且不能删除。
    let feat = app
        .git
        .branches
        .iter()
        .position(|b| b.name == "feat")
        .unwrap();
    app.open_context_menu(MenuTarget::BranchOps(feat), (0.0, 0.0));
    let commands = menu_commands(&app);
    let checkout = MenuCommand::GitBranch(BranchOp::Checkout, feat);
    assert!(commands.contains(&(checkout, true)));
    assert!(commands.contains(&(MenuCommand::GitBranch(BranchOp::Delete, feat), false)));
    assert!(app.menu_label(checkout).title.starts_with("切换到工作树「"));
    // 切换在当前窗口完成，和位置选择器、分支选择器一样。
    app.overlays.context_menu = None;
    choose_in_branch_menu(&mut app, checkout);
    assert_eq!(app.editor.root(), Some(linked.as_path()));
    app.switch_folder(&root);
    assert_eq!(app.editor.root(), Some(root.as_path()));
    app.git_refresh();

    // 新建工作树默认也在当前窗口打开，要新窗口时再勾选。
    app.open_worktree_dialog();
    assert!(!app.overlays.form_dialog.as_ref().unwrap().new_window);
    app.close_form_dialog();

    // 在当前窗口打开：工作区切换到该目录；在该工作树中查看，主工作树是另一项，`main` 被占用。
    app.open_worktree(1, false);
    assert_eq!(app.editor.root(), Some(linked.as_path()));
    app.git_refresh();
    assert_eq!(app.git.current_worktree(), Some(1));
    assert_eq!(
        app.git.main_worktree().map(|w| w.path.clone()),
        Some(root.clone())
    );
    assert_eq!(app.git.held_branches(), ["main"]);
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&linked);
    let _ = std::fs::remove_dir_all(&root);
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

/// 工作树一行显示不在当前分支上的提交数，合并后显示「已合并」；菜单中的合并只在有这样的提交时可用。
#[test]
fn a_worktree_row_tells_unmerged_commits_and_merges_them() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    let Some((mut app, root)) = git_app("git-worktree-merge", false) else {
        return;
    };
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "all"]);
    let linked = add_worktree(&root);
    let read = |app: &mut App| {
        app.git_refresh();
        app.git_read_summaries();
        app.poll_git();
    };
    app.run_action(Action::ShowCommit);
    read(&mut app);
    let place = app.worktree_places()[1].clone();
    assert_eq!(app.worktree_divergence(&linked), Some((0, 0)));
    assert!(app.worktree_merged(&place));

    std::fs::write(linked.join("work.txt"), "x").unwrap();
    read(&mut app);
    assert!(!app.worktree_merged(&place));
    git_in(&linked, &["add", "-A"]);
    git_in(&linked, &["commit", "-q", "-m", "work"]);
    read(&mut app);
    assert_eq!(app.worktree_divergence(&linked), Some((0, 1)));
    assert!(!app.worktree_merged(&place));

    paint(&mut app);
    app.press_commit(CommitTarget::WorktreeMenu(1));
    let merge = MenuEntry::Item(MenuCommand::LocationMerge, true);
    assert!(
        app.overlays
            .context_menu
            .as_ref()
            .unwrap()
            .entries
            .contains(&merge)
    );
    app.run_menu_command(MenuCommand::LocationMerge);
    app.poll_git();
    read(&mut app);
    assert!(root.join("work.txt").exists());
    assert_eq!(app.worktree_divergence(&linked), Some((0, 0)));
    assert!(app.worktree_merged(&place));

    let _ = std::fs::remove_dir_all(&linked);
    let _ = std::fs::remove_dir_all(&root);
}

/// 对话框中的选择全部生效：从选定的起点新建、建在选定的目录下、不复制被忽略的文件、在当前窗口打开。
///
/// 键盘：`Esc` 关闭，回车创建；点击卡片外面也会关闭。
#[test]
fn the_new_worktree_dialog_builds_what_it_shows() {
    use crate::layout::DialogPart;

    let Some((mut app, root)) = git_app("git-worktree-dialog", false) else {
        return;
    };
    std::fs::write(root.join(".git").join("info").join("exclude"), ".env\n").unwrap();
    std::fs::write(root.join(".env"), "KEY=1").unwrap();
    app.config.git_worktree_copy = vec![".env".to_owned()];
    git_in(&root, &["branch", "base"]);
    git_in(
        &root,
        &["commit", "-q", "--allow-empty", "-m", "after base"],
    );
    app.git_refresh();
    let folder = root.with_file_name(format!(
        "{}-picked",
        root.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let folder = winc_config::files::canonicalize(folder).unwrap();

    // 打开时焦点在分支名上；关闭后焦点回到原来的位置。
    let before = app.focus;
    app.open_worktree_dialog();
    assert_eq!(app.focus, Focus::Dialog);
    app.close_form_dialog();
    assert_eq!(app.focus, before);
    assert!(app.overlays.form_dialog.is_none());

    // 点击卡片外面关闭对话框。
    fill_dialog(&mut app, "x");
    let card = app.dialog_layout().card;
    app.pointer.mouse = (card.x - 10.0, card.y - 10.0);
    app.click_form_dialog(card.x - 10.0, card.y - 10.0);
    assert!(app.overlays.form_dialog.is_none());

    fill_dialog(&mut app, "from-base");
    app.overlays.form_dialog.as_mut().unwrap().focus = DialogPart::Base;
    assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", false));
    assert!(app.picker_chooses_form_base());
    assert_eq!(app.focus, Focus::Picker);
    assert!(!app.picker_has_actions() && !app.picker_has_branch_menus());
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    let (caret, new_window) = (dialog.name.caret(), dialog.new_window);
    let base_at = |app: &App| {
        let rect = app.dialog_layout().base;
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    let current = app
        .git
        .branches
        .iter()
        .find(|b| b.current)
        .map(|b| b.name.clone());
    assert_eq!(picked_branch(&app), current.as_deref());
    let rows = app.overlays.picker.branch_rows.as_deref().unwrap();
    assert_eq!(
        app.applied_form_base_row(rows),
        Some(app.overlays.picker.selected)
    );
    let layout = app.dialog_layout();
    let outside = [layout.cancel, layout.close]
        .into_iter()
        .map(|rect| (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
        .find(|&(x, y)| !app.layout.picker.contains(x, y))
        .unwrap();
    click(&mut app, outside);
    assert_eq!(app.focus, Focus::Dialog);
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert_eq!(
        (dialog.name.caret(), dialog.new_window),
        (caret, new_window)
    );
    assert_eq!(dialog.name.text(), "from-base");

    let at = base_at(&app);
    click(&mut app, at);
    app.on_ime(winit::event::Ime::Commit("base".into()));
    assert_eq!(app.overlays.picker.input.text(), "base");
    assert_eq!(picked_branch(&app), Some("base"));
    git_in(&root, &["branch", "a-before-base"]);
    app.git_refresh();
    assert_eq!(picked_branch(&app), Some("base"));
    shoot_if_asked(&mut app, "worktree-base-picker");
    app.picker_accept();
    assert_eq!(app.focus, Focus::Dialog);

    assert!(app.dialog_key(&Key::Named(NamedKey::Space), "", false));
    assert_eq!(picked_branch(&app), Some("base"));
    let rows = app.overlays.picker.branch_rows.as_deref().unwrap();
    assert_eq!(
        app.applied_form_base_row(rows),
        Some(app.overlays.picker.selected)
    );
    app.close_picker();
    app.worktree_folder_picked(folder.clone());
    let dialog = app.overlays.form_dialog.as_mut().unwrap();
    dialog.copy = false;
    dialog.new_window = false;
    let shown = app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    assert_eq!(shown.base, "base");
    assert_eq!(shown.dir, Some(folder.join("from-base")));
    app.submit_form_dialog();

    // 建在选定的目录下，从 `base` 开始，不复制 `.env`，当前窗口切换过去。
    let made = folder.join("from-base");
    assert!(made.join(".git").is_file());
    assert!(!made.join(".env").exists());
    assert_eq!(app.editor.root(), Some(made.as_path()));
    let head = |dir: &Path| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let base_oid = {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["rev-parse", "base"])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(head(&made), base_oid);

    let _ = std::fs::remove_dir_all(&folder);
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
fn the_branch_form_can_reselect_detached_head_from_a_remote_base() {
    use crate::layout::DialogPart;

    let Some((mut app, root)) = git_app("git-branch-form-detached", false) else {
        return;
    };
    let remote = "origin/team/release";
    git_in(
        &root,
        &["update-ref", "refs/remotes/origin/team/release", "HEAD"],
    );
    git_in(&root, &["switch", "--detach", "-q"]);
    app.git_refresh();
    app.open_branch_dialog(Some(remote.into()), None);
    app.overlays.form_dialog.as_mut().unwrap().focus = DialogPart::Base;
    assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", false));
    assert_eq!(picked_branch(&app), Some(remote));
    let old = app.layout.picker;
    app.frame.renderer = Some(offscreen(&app, (520.0, 340.0), SCALE));
    paint(&mut app);
    let rect = app.layout.picker;
    assert_ne!(rect, old);
    assert!(rect.y >= app.layout.window.y && rect.bottom() <= app.layout.window.bottom());
    assert!(rect.w <= app.dialog_layout().base.w);

    let oid = app.git.status.as_ref().unwrap().oid.clone().unwrap();
    app.on_ime(winit::event::Ime::Commit(oid));
    assert!(matches!(picked_row(&app), Some(BranchRow::CurrentHead(_))));
    app.picker_accept();
    assert_eq!(app.focus, Focus::Dialog);
    assert_eq!(app.overlays.form_dialog.as_ref().unwrap().base, None);
}
