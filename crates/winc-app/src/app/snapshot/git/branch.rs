//! 分支菜单与新建分支对话框的测试：新建、切换、推送、删除，以及远程分支与提交并推送。

use super::*;
use crate::app::GitAnchor;

#[test]
fn branch_menu_creates_switches_pushes_and_deletes() {
    use crate::app::git::branch::{BranchOp, branch_ops};
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};

    let Some((mut app, root)) = git_app("git-branches", false) else {
        return;
    };
    // 先把工作区的改动提交，保证切换分支时没有未提交内容。
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    app.git_refresh();
    let index_of = |app: &App, name: &str| {
        app.git
            .branches
            .iter()
            .position(|b| b.name == name)
            .unwrap()
    };
    let head = |app: &App| match app.git.status.as_ref().and_then(|s| s.head.clone()) {
        Some(Head::Branch(name)) => name,
        other => panic!("{other:?}"),
    };

    // 新建分支：对话框里输入名称，回车创建并签出。空格这类字符无法输入。
    app.open_branch_dialog(None, None);
    assert_eq!(app.focus, Focus::Dialog);
    paint(&mut app);
    app.edit_field(|f| f.insert("feature x"));
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert_eq!(dialog.name.text(), "featurex");
    assert_eq!(app.form_plan(dialog).base, "main（当前分支）");
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_none());
    assert!(app.git.branch.running.is_none());
    assert_eq!(head(&app), "featurex");

    // 分支重名时不能创建：原因显示在输入框里，对话框保留；取消「创建后签出」时只创建、不切换。
    app.open_branch_dialog(None, None);
    app.edit_field(|f| f.insert("main"));
    let plan = app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    assert!(!plan.enabled);
    assert_eq!(plan.problem.as_deref(), Some("已存在同名的分支"));
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_some());
    app.edit_field(|f| {
        f.set_text("side");
        true
    });
    app.overlays.form_dialog.as_mut().unwrap().checkout = false;
    app.submit_form_dialog();
    assert_eq!(head(&app), "featurex");
    assert!(app.git.branches.iter().any(|b| b.name == "side"));

    // 菜单里：当前分支只能从它新建分支、重命名、复制名字和推送（没有远程时不显示拉取），别的
    // 分支另外还能检出、比较、推送、合并、变基、删除。没有上游：分支选择器里的拉取灰显。
    assert!(!app.picker_action_enabled(crate::app::PickerPart::Pull));
    let ops = |app: &App, name: &str| {
        branch_ops(
            index_of(app, name),
            &app.git.branches,
            &[],
            &[],
            false,
            !app.git.remotes.is_empty(),
            false,
        )
        .iter()
        .filter(|entry| matches!(entry, MenuEntry::Item(..)))
        .count()
    };
    // 此夹具没有远程：多了推送，没有拉取。
    assert_eq!(ops(&app, "featurex"), 4);
    assert_eq!(ops(&app, "main"), 10);

    // 检出 main，再删除 featurex。
    let main = index_of(&app, "main");
    choose_in_branch_menu(&mut app, MenuCommand::GitBranch(BranchOp::Checkout, main));
    assert_eq!(head(&app), "main");
    let feature = index_of(&app, "featurex");
    choose_in_branch_menu(&mut app, MenuCommand::GitBranch(BranchOp::Delete, feature));
    // 先确认：取消后分支还在，确认后才删除。
    assert!(app.overlays.alert.as_ref().unwrap().buttons[0].destructive);
    press_alert(&mut app, 1);
    assert!(app.git.branches.iter().any(|b| b.name == "featurex"));
    choose_in_branch_menu(&mut app, MenuCommand::GitBranch(BranchOp::Delete, feature));
    press_alert(&mut app, 0);
    assert!(app.git.branches.iter().all(|b| b.name != "featurex"));

    // 菜单打开期间分支列表刷新、下标错位：按弹出菜单时的列表执行，删除的仍是菜单上的分支。
    git_in(&root, &["branch", "aaa"]);
    git_in(&root, &["branch", "doomed"]);
    app.git_refresh();
    let doomed = index_of(&app, "doomed");
    app.open_context_menu(
        crate::app::input::context_menu::MenuTarget::BranchOps(doomed),
        (0.0, 0.0),
    );
    git_in(&root, &["branch", "--delete", "aaa"]);
    app.git_refresh();
    assert_ne!(index_of(&app, "doomed"), doomed);
    app.run_menu_command(MenuCommand::GitBranch(BranchOp::Delete, doomed));
    press_alert(&mut app, 0);
    assert!(app.git.branches.iter().all(|b| b.name != "doomed"));
    assert!(app.git.branches.iter().any(|b| b.name == "side"));

    // 没有远程：推送说明原因。
    app.run_branch_command(MenuCommand::GitPush);
    assert!(
        app.notices
            .text()
            .is_some_and(|n| n.contains("未配置远程仓库")),
        "{:?}",
        app.notices.text()
    );

    // 加一个远程：第一次推送设好上游，之后获取、拉取都能用，远程分支出现在列表里。
    let remote = root.with_extension("remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    git_in(
        root.parent().unwrap(),
        &["init", "-q", "--bare", remote.to_str().unwrap()],
    );
    git_in(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    app.git_refresh();
    // 推送前确认目标远程：取消时不推送，确认后才推送。
    app.run_branch_command(MenuCommand::GitPush);
    press_alert(&mut app, 1);
    app.git_refresh();
    assert!(
        app.git
            .branches
            .iter()
            .all(|b| !b.current || b.upstream.is_none())
    );
    app.run_branch_command(MenuCommand::GitPush);
    press_alert(&mut app, 0);
    app.git_refresh();
    assert!(
        app.git
            .branches
            .iter()
            .any(|b| b.current && b.upstream.is_some())
    );
    app.run_branch_command(MenuCommand::GitFetch);
    app.run_branch_command(MenuCommand::GitPull);
    assert!(
        app.git
            .branches
            .iter()
            .any(|b| b.remote && b.name == "origin/main")
    );

    // 远程分支检出成跟踪该远程分支的本地分支。
    git_in(&root, &["push", "-q", "origin", "main:topic"]);
    app.run_branch_command(MenuCommand::GitFetch);
    let topic = index_of(&app, "origin/topic");
    // 复制远程分支的名字时带着远程名，和列表里显示的一致。
    choose_in_branch_menu(&mut app, MenuCommand::GitBranch(BranchOp::CopyName, topic));
    assert_eq!(app.clipboard_text().as_deref(), Some("origin/topic"));
    assert_eq!(
        app.status.message.as_deref(),
        Some("已复制分支名「origin/topic」")
    );
    choose_in_branch_menu(&mut app, MenuCommand::GitBranch(BranchOp::Checkout, topic));
    assert_eq!(head(&app), "topic");
    paint(&mut app);

    // 提交并推送：提交成功以后继续推送，本地不再领先远程。
    std::fs::write(root.join("src/main.rs"), "fn main() { pushed() }\n").unwrap();
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    app.edit_field(|f| f.insert("提交并推送"));
    app.run_commit_button_command(crate::app::input::context_menu::MenuCommand::CommitPush);
    press_alert(&mut app, 0);
    app.git_refresh();
    let status = app.git.status.as_ref().unwrap();
    assert!(status.entries.is_empty(), "{:?}", status.entries);
    assert_eq!(status.ahead, 0);
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&remote);
    let _ = std::fs::remove_dir_all(&root);
}

/// 分支选择器测试用的仓库：`feature/login`、`feature/search`、`fix/one` 三个分支，当前在 `main`。
fn picker_repo(name: &str, dark: bool) -> Option<(App, PathBuf)> {
    let (mut app, root) = git_app_in(name, false, dark)?;
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "all"]);
    for branch in ["feature/login", "feature/search", "fix/one"] {
        git_in(&root, &["branch", branch]);
    }
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    Some((app, root))
}

fn head_name(app: &App) -> Option<String> {
    let branch = app.git.branches.iter().find(|b| b.current)?;
    Some(branch.name.clone())
}

/// 有未提交的更改时切换分支：面板关掉，用提示框询问带过去还是储藏，取消时什么都不变。
#[test]
fn switching_with_uncommitted_changes_asks_to_bring_or_stash_them() {
    let Some((mut app, root)) = picker_repo("git-picker-dirty", false) else {
        return;
    };
    std::fs::write(root.join("src/main.rs"), "fn changed() {}\n").unwrap();
    app.git_refresh();
    let ask_for = |app: &mut App, query: &str| {
        app.open_branch_picker(GitAnchor::Branch);
        app.overlays.picker.input.set_text(query);
        app.picker_refresh();
        app.picker_accept();
    };

    // 问的时候还没切换，面板已经关了；取消以后还在原来的分支。
    ask_for(&mut app, "feature/login");
    assert!(!app.overlays.picker.open);
    assert_eq!(head_name(&app).as_deref(), Some("main"));
    assert_eq!(app.overlays.alert.as_ref().unwrap().buttons.len(), 3);
    press_alert(&mut app, 2);
    assert!(app.overlays.alert.is_none());
    assert_eq!(head_name(&app).as_deref(), Some("main"));

    // 带过去：更改还在工作区，分支换了。
    ask_for(&mut app, "feature/login");
    press_alert(&mut app, 0);
    assert_eq!(head_name(&app).as_deref(), Some("feature/login"));
    assert!(!app.git.status.as_ref().unwrap().entries.is_empty());

    // 储藏后切换：工作区干净，储藏多一条。
    let stashes = app.git.stashes.len();
    ask_for(&mut app, "feature/search");
    press_alert(&mut app, 1);
    assert_eq!(head_name(&app).as_deref(), Some("feature/search"));
    let tracked = app
        .git
        .status
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .filter(|e| !e.untracked())
        .count();
    assert_eq!(tracked, 0);
    assert_eq!(app.git.stashes.len(), stashes + 1);
    let _ = std::fs::remove_dir_all(&root);
}

/// 未完全合并的分支：确认删除后再问一次，再次确认才强制删除。
#[test]
fn an_unmerged_branch_is_deleted_only_after_a_second_confirmation() {
    use crate::app::git::branch::BranchOp;
    use crate::app::input::context_menu::MenuCommand;

    let Some((mut app, root)) = git_app("git-delete-unmerged", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    git_in(&root, &["switch", "-q", "-c", "side"]);
    git_in(&root, &["commit", "-q", "--allow-empty", "-m", "only here"]);
    git_in(&root, &["switch", "-q", "main"]);
    app.git_refresh();
    let exists = |app: &App| app.git.branches.iter().any(|b| b.name == "side");
    let delete = |app: &mut App| {
        let side = app.git.branches.iter().position(|b| b.name == "side");
        let command = MenuCommand::GitBranch(BranchOp::Delete, side.unwrap());
        choose_in_branch_menu(app, command);
        // 第一次确认：git 拒绝，换成强制删除的询问，分支还在。
        press_alert(app, 0);
        assert!(exists(app));
        assert!(app.overlays.alert.as_ref().unwrap().buttons[0].destructive);
    };

    delete(&mut app);
    press_alert(&mut app, 1);
    assert!(app.overlays.alert.is_none());
    assert!(exists(&app));

    delete(&mut app);
    press_alert(&mut app, 0);
    assert!(app.overlays.alert.is_none());
    assert!(!exists(&app));
    let _ = std::fs::remove_dir_all(&root);
}

/// 迁移更改：文件在两个分支上内容不同时 git 拒绝切换，储藏、切换后把更改应用到新分支。
#[test]
fn carrying_changes_works_when_git_refuses_the_switch() {
    let Some((mut app, root)) = picker_repo("git-carry", false) else {
        return;
    };
    let file = root.join("a.txt");
    // 目标分支改了文件的开头，当前分支未提交的更改在结尾，两者不冲突。
    let lines: String = (1..=9).map(|i| format!("{i}\n")).collect();
    std::fs::write(&file, &lines).unwrap();
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "base"]);
    git_in(&root, &["switch", "-q", "-c", "other"]);
    std::fs::write(&file, lines.replacen("1\n", "one\n", 1)).unwrap();
    git_in(&root, &["commit", "-q", "-am", "other"]);
    git_in(&root, &["switch", "-q", "main"]);
    std::fs::write(&file, format!("{lines}tail\n")).unwrap();
    app.git_refresh();
    let other = (app.git.branches.iter())
        .find(|b| b.name == "other")
        .unwrap()
        .clone();

    app.switch_branch(other.clone(), false);
    app.git_refresh();
    let current = app.git.branches.iter().find(|b| b.current).unwrap();
    assert_eq!(current.name, "other");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.starts_with("one\n") && text.ends_with("tail\n"),
        "{text}"
    );
    assert!(app.git.stashes.is_empty(), "应用后不留储藏");

    // 更改与目标分支冲突：已切换，冲突标在工作区，储藏保留，有提示。
    git_in(&root, &["checkout", "-q", "--", "a.txt"]);
    git_in(&root, &["switch", "-q", "main"]);
    std::fs::write(&file, lines.replacen("1\n", "mine\n", 1)).unwrap();
    app.git_refresh();
    app.notices.clear();
    app.switch_branch(other, false);
    app.git_refresh();
    let current = app.git.branches.iter().find(|b| b.current).unwrap();
    assert_eq!(current.name, "other");
    assert!(std::fs::read_to_string(&file).unwrap().contains("<<<<<<<"));
    assert_eq!(app.git.stashes.len(), 1);
    assert!(app.notices.text().is_some_and(|n| n.contains("other")));
    let _ = std::fs::remove_dir_all(&root);
}

/// 只有未跟踪的文件阻止切换：选分支时不询问，切换后文件内容在储藏里，并提示无法应用。
#[test]
fn an_untracked_file_in_the_way_is_stashed_and_reported() {
    let Some((mut app, root)) = picker_repo("git-carry-untracked", false) else {
        return;
    };
    let file = root.join("new.txt");
    git_in(&root, &["switch", "-q", "-c", "other"]);
    std::fs::write(&file, "theirs\n").unwrap();
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "other"]);
    git_in(&root, &["switch", "-q", "main"]);
    std::fs::write(&file, "mine\n").unwrap();
    app.git_refresh();
    let other = (app.git.branches.iter())
        .find(|b| b.name == "other")
        .unwrap()
        .clone();

    let other = (app.git.branches.iter()).position(|b| b.name == other.name);
    app.pick_branch(other.unwrap());
    app.git_refresh();
    let current = app.git.branches.iter().find(|b| b.current).unwrap();
    assert_eq!(current.name, "other");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "theirs\n");
    assert_eq!(app.git.stashes.len(), 1, "无法恢复的内容保留在储藏里");
    // 工作区没有冲突标记，提示不能说有。
    let conflict = winc_i18n::t!("git-switch-carry-conflict", branch = "other");
    assert_ne!(app.notices.text(), Some(conflict.as_str()));
    assert!(!app.notices.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// 储藏本身失败时（合并未完成）报告的是切换失败的原因。
#[test]
fn a_failed_stash_reports_why_the_switch_failed() {
    let Some((mut app, root)) = picker_repo("git-carry-merging", false) else {
        return;
    };
    let file = root.join("a.txt");
    std::fs::write(&file, "base\n").unwrap();
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "base"]);
    git_in(&root, &["switch", "-q", "-c", "other"]);
    std::fs::write(&file, "theirs\n").unwrap();
    git_in(&root, &["commit", "-q", "-am", "theirs"]);
    git_in(&root, &["switch", "-q", "main"]);
    std::fs::write(&file, "mine\n").unwrap();
    git_in(&root, &["commit", "-q", "-am", "mine"]);
    // 合并产生冲突，停在未完成的状态。
    let _ = std::process::Command::new("git")
        .args(["merge", "-q", "other"])
        .current_dir(&root)
        .output();
    app.git_refresh();
    let other = (app.git.branches.iter())
        .find(|b| b.name == "other")
        .unwrap()
        .clone();
    app.notices.clear();
    app.carry_then_checkout(other);
    let notice = app.notices.text().unwrap();
    assert!(!notice.to_lowercase().contains("stash"), "{notice}");
    assert!(app.git.stashes.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// 迁移更改时没有东西可储藏（例如分支不存在且工作区干净）：只报告原来的错误，不动已有的储藏。
#[test]
fn a_refused_switch_with_nothing_to_stash_keeps_old_stashes() {
    let Some((mut app, root)) = picker_repo("git-carry-clean", false) else {
        return;
    };
    let file = root.join("a.txt");
    std::fs::write(&file, "kept\n").unwrap();
    git_in(&root, &["stash", "push", "-q", "--include-untracked"]);
    app.git_refresh();
    let mut missing = (app.git.branches.iter())
        .find(|b| b.name == "fix/one")
        .unwrap()
        .clone();
    missing.name = "no-such-branch".to_owned();
    app.carry_then_checkout(missing);
    app.git_refresh();
    assert_eq!(app.git.stashes.len(), 1);
    assert!(!app.notices.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// 储藏并签出失败时把更改恢复回来，错误里写明。
#[test]
fn a_failed_switch_restores_the_stashed_changes() {
    let Some((mut app, root)) = picker_repo("git-stash-restore", false) else {
        return;
    };
    let file = root.join("a.txt");
    std::fs::write(&file, "changed\n").unwrap();
    app.git_refresh();
    let changed = app.git.status.as_ref().unwrap().entries.len();
    assert!(changed > 0);
    let mut missing = (app.git.branches.iter())
        .find(|b| b.name == "fix/one")
        .unwrap()
        .clone();
    missing.name = "no-such-branch".to_owned();
    app.stash_then_checkout(missing);
    app.git_refresh();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed\n");
    assert!(app.git.stashes.is_empty());
    assert_eq!(app.git.status.as_ref().unwrap().entries.len(), changed);
    let _ = std::fs::remove_dir_all(&root);
}

/// 储藏并签出时没有可储藏的内容、签出又失败：原有的储藏不动。
#[test]
fn a_failed_switch_with_nothing_to_stash_keeps_old_stashes() {
    let Some((mut app, root)) = picker_repo("git-stash-clean", false) else {
        return;
    };
    let file = root.join("a.txt");
    let committed = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, "kept\n").unwrap();
    git_in(&root, &["stash", "push", "-q", "--include-untracked"]);
    app.git_refresh();
    let mut missing = (app.git.branches.iter())
        .find(|b| b.name == "fix/one")
        .unwrap()
        .clone();
    missing.name = "no-such-branch".to_owned();
    app.stash_then_checkout(missing);
    app.git_refresh();
    assert_eq!(app.git.stashes.len(), 1);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), committed);
    let _ = std::fs::remove_dir_all(&root);
}

/// 拉取能处理分叉的分支，和同步一样；不在分支上时分支选择器里的推送灰显。
#[test]
fn the_status_menu_pulls_diverged_branches_and_needs_a_branch_to_push() {
    use crate::app::input::context_menu::MenuCommand;
    use crate::app::{PickerPart, StatusItem};

    let Some((mut app, root)) = picker_repo("git-pull-diverged", false) else {
        return;
    };
    let remote = root.with_extension("pull-remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    git_in(&root, &["init", "-q", "--bare", remote.to_str().unwrap()]);
    git_in(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_in(&root, &["push", "-q", "-u", "origin", "main"]);
    git_in(&root, &["commit", "-q", "--allow-empty", "-m", "theirs"]);
    git_in(&root, &["push", "-q", "origin", "main"]);
    git_in(&root, &["reset", "-q", "--hard", "HEAD~1"]);
    git_in(&root, &["commit", "-q", "--allow-empty", "-m", "ours"]);
    app.git_refresh();
    assert!(matches!(
        app.git_sync_state(),
        crate::app::SyncState::Both { .. }
    ));
    app.run_branch_command(MenuCommand::GitPull);
    app.git_refresh();
    assert_eq!(app.git.status.as_ref().unwrap().behind, 0);

    git_in(&root, &["checkout", "-q", "--detach"]);
    app.git_refresh();
    app.open_path(&root.join("src/main.rs"));
    paint(&mut app);
    app.open_status_menu(StatusItem::Branch);
    assert!(app.overlays.picker.open);
    assert!(!app.picker_action_enabled(PickerPart::Push));
    assert!(app.picker_action_enabled(PickerPart::Fetch));
    app.close_picker();

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&remote);
}

/// 工作区有未提交的更改时仍然拉取：更改先储藏、拉取后恢复；恢复时冲突则提示冲突已在工作区中
/// 标记、原更改仍在储藏中。
#[test]
fn pulling_keeps_uncommitted_changes_and_reports_a_conflicting_restore() {
    use crate::app::input::context_menu::MenuCommand;

    let Some((mut app, root)) = picker_repo("git-pull-carry", false) else {
        return;
    };
    let remote = root.with_extension("carry-remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    git_in(&root, &["init", "-q", "--bare", remote.to_str().unwrap()]);
    git_in(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_in(&root, &["push", "-q", "-u", "origin", "main"]);
    // 上游改了 `src/main.rs`，本地回到改动之前，再在同一行改出自己的、未提交的版本。
    let file = root.join("src/main.rs");
    std::fs::write(&file, "fn main() { theirs() }\n").unwrap();
    git_in(&root, &["commit", "-q", "-am", "theirs"]);
    git_in(&root, &["push", "-q", "origin", "main"]);
    git_in(&root, &["reset", "-q", "--hard", "HEAD~1"]);
    std::fs::write(&file, "fn main() { mine() }\n").unwrap();
    app.git_refresh();

    app.run_branch_command(MenuCommand::GitPull);
    app.git_refresh();
    assert_eq!(app.git.status.as_ref().unwrap().behind, 0);
    assert!(
        app.notices
            .text()
            .is_some_and(|n| n.contains("拉取完成") && n.contains("保留在储藏中")),
        "{:?}",
        app.notices.text()
    );
    assert!(std::fs::read_to_string(&file).unwrap().contains("mine"));
    assert_eq!(app.git.stashes.len(), 1);

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&remote);
}

/// 发布前的提示框写明目标远程和地址（按名字排在前面的远程不会被选中）；勾选「不再询问」后写入
/// 配置，设置中的开关随之关闭，之后推送不再询问。
#[test]
fn publishing_asks_with_the_target_remote_until_told_not_to() {
    use crate::layout::Setting;

    let Some((mut app, root)) = git_app("git-push-confirm", false) else {
        return;
    };
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "one"]);
    let fork = root.with_extension("fork.git");
    let origin = root.with_extension("origin.git");
    for bare in [&fork, &origin] {
        let _ = std::fs::remove_dir_all(bare);
        git_in(
            root.parent().unwrap(),
            &["init", "-q", "--bare", bare.to_str().unwrap()],
        );
    }
    git_in(
        &root,
        &[
            "remote",
            "add",
            "github-desktop-alice",
            fork.to_str().unwrap(),
        ],
    );
    git_in(
        &root,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    app.git_refresh();
    assert_eq!(app.git.publish_remote.as_deref(), Some("origin"));
    assert!(app.switch_on(Setting::GitConfirmPush));

    app.run_branch_command(MenuCommand::GitPush);
    // 推送对话框：远程先填选出的 `origin`，有两个远程时可以换；目标分支与当前分支同名。
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert_eq!(dialog.base.as_deref(), Some("origin"));
    assert_eq!(dialog.name.text(), "main");
    let plan = app.form_plan(dialog);
    assert!(plan.base_enabled && plan.enabled && plan.confirm == "发布");
    assert!(!dialog.new_window && !dialog.copy);

    // 勾选「不再询问」后确认：推到 `origin`，配置随之写入。测试中没有配置文件路径，不写入用户的
    // 配置。
    app.overlays.form_dialog.as_mut().unwrap().new_window = true;
    press_alert(&mut app, 0);
    app.git_refresh();
    let has = |bare: &Path| {
        Command::new("git")
            .arg("-C")
            .arg(bare)
            .args(["rev-parse", "--verify", "--quiet", "refs/heads/main"])
            .output()
            .is_ok_and(|o| o.status.success())
    };
    assert!(has(&origin) && !has(&fork));
    assert_eq!(app.config.git_confirm_push, Some(false));
    assert!(!app.switch_on(Setting::GitConfirmPush));
    assert!(app.store.config_path.is_none());

    // 之后推送不再询问。
    git_in(&root, &["commit", "-q", "--allow-empty", "-m", "two"]);
    app.git_refresh();
    app.run_branch_command(MenuCommand::GitPush);
    assert!(app.overlays.alert.is_none());
    app.git_refresh();
    assert_eq!(app.git.status.as_ref().unwrap().ahead, 0);

    let _ = std::fs::remove_dir_all(&fork);
    let _ = std::fs::remove_dir_all(&origin);
    let _ = std::fs::remove_dir_all(&root);
}

/// 异步推送预览稍后打开对话框时仍带上选定的本地源分支，不会退回当前分支 / `HEAD`。
/// 分支菜单里推送其他分支：确认框以该分支为源、目标是它的上游，确认后推的是它，不是 `HEAD`；
/// 没有上游的分支发布到同名的分支并设为上游，即使没有新的提交。
#[test]
fn pushing_another_branch_pushes_that_branch() {
    use crate::app::git::branch::BranchOp;
    use crate::app::git::commit::PushIntent;
    use crate::app::git::form::{Direction, FormKind, PushSource};
    use crate::app::input::context_menu::MenuCommand;
    use crate::layout::DialogPart;

    let Some((mut app, root)) = git_app("git-push-other-branch", false) else {
        return;
    };
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "base"]);
    let remote = root.with_extension("remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    git_in(
        root.parent().unwrap(),
        &["init", "-q", "--bare", remote.to_str().unwrap()],
    );
    git_in(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_in(&root, &["push", "-u", "-q", "origin", "HEAD:main"]);
    git_in(&root, &["branch", "fresh"]);
    git_in(&root, &["switch", "-q", "-c", "feature"]);
    git_in(&root, &["push", "-u", "-q", "origin", "HEAD:feature"]);
    git_in(
        &root,
        &["commit", "-q", "--allow-empty", "-m", "feature tip"],
    );
    git_in(&root, &["switch", "-q", "main"]);
    git_in(&root, &["commit", "-q", "--allow-empty", "-m", "on main"]);
    let rev = |dir: &Path, name: &str| {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["rev-parse", "--verify", "-q", name])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    let push = |app: &mut App, name: &str| {
        app.git_refresh();
        let index = (app.git.branches.iter())
            .position(|b| b.name == name && !b.remote)
            .unwrap();
        choose_in_branch_menu(app, MenuCommand::GitBranch(BranchOp::Push, index));
        paint(app);
    };

    push(&mut app, "feature");
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    let FormKind::Transfer(form) = &dialog.kind else {
        panic!("{:?}", dialog.kind);
    };
    assert_eq!(form.source, PushSource::Branch("feature".into()));
    assert_eq!(form.branch, "feature");
    let target = (form.remote.as_str(), form.target.as_str());
    assert_eq!(target, ("origin", "feature"));
    assert_eq!(form.subjects, ["feature tip"]);
    // 与推送当前分支相同，可以勾选「不再询问」。
    let options = app.dialog_layout().options;
    assert!(
        options
            .iter()
            .any(|(part, _)| *part == DialogPart::NewWindow)
    );
    press_alert(&mut app, 0);
    assert_eq!(rev(&remote, "refs/heads/feature"), rev(&root, "feature"));

    push(&mut app, "fresh");
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    let FormKind::Transfer(form) = &dialog.kind else {
        panic!("{:?}", dialog.kind);
    };
    let publish = Direction::Push(PushIntent::Publish("origin".into()));
    assert_eq!(form.direction, publish);
    assert_eq!(form.target, "fresh");
    press_alert(&mut app, 0);
    assert_eq!(rev(&remote, "refs/heads/fresh"), rev(&root, "fresh"));
    assert_eq!(rev(&root, "fresh@{upstream}"), rev(&root, "fresh"));
    let _ = std::fs::remove_dir_all(&remote);
    let _ = std::fs::remove_dir_all(&root);
}

/// 回归（#515）：仓库的钩子未经信任时切换分支被拒绝，关掉询问信任的提示框后无处再信任。失败
/// 提示提供「信任此仓库…」，信任后可以切换。
#[cfg(unix)]
#[test]
fn a_refused_switch_offers_to_trust_the_repository() {
    use crate::app::NoticeAction;
    use crate::app::git::branch::BranchOp;
    use crate::app::input::context_menu::MenuCommand;
    use std::os::unix::fs::PermissionsExt;

    let Some((mut app, root)) = git_app("git-trust-refused", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    git_in(&root, &["branch", "side"]);
    let hook = root.join(".git/hooks/post-checkout");
    std::fs::write(&hook, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    app.git_refresh();
    let side = (app.git.branches.iter()).position(|b| b.name == "side");
    let checkout = MenuCommand::GitBranch(BranchOp::Checkout, side.unwrap());
    choose_in_branch_menu(&mut app, checkout);
    app.poll_branch_ops();
    assert_eq!(head_name(&app).as_deref(), Some("main"));
    let action = Some(NoticeAction::TrustGitRepository(root.clone()));
    assert_eq!(
        app.notices.action().cloned(),
        action,
        "{:?}",
        app.notices.text()
    );

    let git = app.git.tool.get().unwrap();
    let fingerprint = git.known_untrusted(&root).unwrap().fingerprint;
    app.answer_git_trust(&root, fingerprint, true);
    let side = (app.git.branches.iter()).position(|b| b.name == "side");
    choose_in_branch_menu(
        &mut app,
        MenuCommand::GitBranch(BranchOp::Checkout, side.unwrap()),
    );
    app.poll_branch_ops();
    assert_eq!(head_name(&app).as_deref(), Some("side"));
    let _ = std::fs::remove_dir_all(&root);
}

/// 在文件树、标签页与编辑区右键菜单中通过「与分支比较…」选择分支或标签，比较分支内容与当前文件。
#[test]
fn compare_file_with_branch_uses_open_buffer_and_handles_missing_file() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

    let Some((mut app, root)) = git_app("git-compare-branch", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "base"]);
    git_in(&root, &["tag", "v1.0"]);
    git_in(&root, &["switch", "-c", "feature"]);
    let file = root.join("src/main.rs");
    std::fs::write(&file, "fn main() {\n    println!(\"feature\");\n}\n").unwrap();
    let only_feature = root.join("src/only_feature.rs");
    std::fs::write(&only_feature, "pub fn only() {}\n").unwrap();
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "feature changes"]);
    app.git_refresh();

    // 文件树右键菜单列出「与分支比较…」。
    app.reveal_path(&file);
    app.open_context_menu(MenuTarget::Tree(Some(file.clone())), (0.0, 0.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::CompareWithBranch, true)));

    // 打开文件并写入未保存修改，标签页菜单和编辑区比较子菜单都包含该项。
    app.open_path(&file);
    let doc_id = app.editor.active().unwrap().id;
    app.select(0, 0);
    app.run(winc_editor::Command::Insert("// unsaved\n".into()));
    app.open_context_menu(MenuTarget::Tab(doc_id), (0.0, 0.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::CompareWithBranch, true)));
    app.open_context_menu(MenuTarget::Editor(doc_id), (0.0, 0.0));
    let in_compare = app
        .overlays
        .context_menu
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .any(|e| {
            matches!(e, MenuEntry::Submenu(_, items)
                if items.contains(&MenuEntry::Item(MenuCommand::CompareWithBranch, true)))
        });
    assert!(in_compare);

    // 搜索并选择 main 分支：右侧应包含未保存修改，左侧为 main 分支内容。
    app.run_menu_command(MenuCommand::CompareWithBranch);
    assert!(app.picker_compares_branch());
    assert!(!app.picker_has_actions());
    app.edit_field(|f| f.insert("main"));
    app.picker_accept();
    app.poll_compares();
    let diff = app
        .editor
        .active()
        .and_then(|d| d.diff.as_deref())
        .expect("已打开与 main 分支的差异");
    assert_eq!(diff.old.title, "main");
    assert!(diff.new.text.to_string().starts_with("// unsaved\n"));
    assert!(!diff.old.text.to_string().contains("feature"));

    // 未打开的文件也可以与标签比较。
    app.open_context_menu(MenuTarget::Tree(Some(file.clone())), (0.0, 0.0));
    app.run_menu_command(MenuCommand::CompareWithBranch);
    app.edit_field(|f| f.insert("v1.0"));
    app.picker_accept();
    app.poll_compares();
    let diff = app
        .editor
        .active()
        .and_then(|d| d.diff.as_deref())
        .expect("已打开与标签的差异");
    assert_eq!(diff.old.title, "v1.0");

    // 所选分支上不存在该文件时给出明确提示。
    let tabs_before = app.editor.tab_count();
    app.reveal_path(&only_feature);
    app.open_context_menu(MenuTarget::Tree(Some(only_feature)), (0.0, 0.0));
    app.run_menu_command(MenuCommand::CompareWithBranch);
    app.edit_field(|f| f.insert("main"));
    app.picker_accept();
    app.poll_compares();
    assert_eq!(app.editor.tab_count(), tabs_before);
    let flash = app.status.message.as_deref().unwrap_or("");
    assert!(
        flash.contains("only_feature.rs") && flash.contains("main"),
        "{flash}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 远程跟踪分支的右键删除：确认后推送删除；可勾选一并删除本地跟踪分支。
#[test]
fn a_remote_branch_can_be_deleted_from_the_menu() {
    use crate::app::git::branch::BranchOp;
    use crate::app::input::context_menu::MenuCommand;

    let Some((mut app, root)) = git_app("git-delete-remote-branch", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    // 与 main 同一提交，删除时不必强制，避免测试掺进二次确认。
    git_in(&root, &["branch", "feat"]);

    let remote = root.with_extension("remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    git_in(
        root.parent().unwrap(),
        &["init", "-q", "--bare", remote.to_str().unwrap()],
    );
    git_in(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_in(&root, &["push", "-q", "-u", "origin", "main", "feat"]);
    app.git_refresh();

    let remote_feat = app
        .git
        .branches
        .iter()
        .position(|b| b.name == "origin/feat")
        .unwrap();
    // 当前分支是 main：删除 origin/main 没有可删的本地跟踪，只有短说明、没有勾选框。
    let remote_main = app
        .git
        .branches
        .iter()
        .position(|b| b.name == "origin/main")
        .unwrap();
    choose_in_branch_menu(
        &mut app,
        MenuCommand::GitBranch(BranchOp::Delete, remote_main),
    );
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.buttons[0].destructive);
    assert!(alert.suppression.is_none());
    assert!(!alert.detail.is_empty());
    app.overlays.alert = None;

    // feat 不是当前分支：删除 origin/feat 有「同时删除本地」勾选框，不再放说明。
    choose_in_branch_menu(
        &mut app,
        MenuCommand::GitBranch(BranchOp::Delete, remote_feat),
    );
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.buttons[0].destructive);
    assert!(alert.suppression.is_some());
    assert!(alert.detail.is_empty());
    // 不勾选：只删远程，本地 feat 还在。
    press_alert(&mut app, 0);
    assert!(app.git.branches.iter().all(|b| b.name != "origin/feat"));
    assert!(app.git.branches.iter().any(|b| b.name == "feat"));

    // 再推一次远程分支，勾选一并删除本地。
    git_in(&root, &["push", "-q", "origin", "feat"]);
    app.git_refresh();
    let remote_feat = app
        .git
        .branches
        .iter()
        .position(|b| b.name == "origin/feat")
        .unwrap();
    choose_in_branch_menu(
        &mut app,
        MenuCommand::GitBranch(BranchOp::Delete, remote_feat),
    );
    app.overlays.alert.as_mut().unwrap().checked = true;
    press_alert(&mut app, 0);
    assert!(app.git.branches.iter().all(|b| b.name != "origin/feat"));
    assert!(app.git.branches.iter().all(|b| b.name != "feat"));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&remote);
}

/// 删除本地分支时可勾选一并删除上游；未勾选时远程不受影响。
#[test]
fn deleting_a_local_branch_can_also_remove_its_upstream() {
    use crate::app::git::branch::BranchOp;
    use crate::app::input::context_menu::MenuCommand;

    let Some((mut app, root)) = git_app("git-delete-also-remote", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    git_in(&root, &["branch", "feat"]);

    let remote = root.with_extension("remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    git_in(
        root.parent().unwrap(),
        &["init", "-q", "--bare", remote.to_str().unwrap()],
    );
    git_in(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_in(&root, &["push", "-q", "-u", "origin", "feat"]);
    app.git_refresh();

    let feat = app
        .git
        .branches
        .iter()
        .position(|b| b.name == "feat")
        .unwrap();
    choose_in_branch_menu(&mut app, MenuCommand::GitBranch(BranchOp::Delete, feat));
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.suppression.is_some());
    assert!(alert.detail.is_empty());
    // 未勾选：只删本地。
    press_alert(&mut app, 0);
    assert!(app.git.branches.iter().all(|b| b.name != "feat"));
    assert!(app.git.branches.iter().any(|b| b.name == "origin/feat"));

    git_in(&root, &["branch", "feat", "origin/feat"]);
    git_in(&root, &["branch", "--set-upstream-to=origin/feat", "feat"]);
    app.git_refresh();
    let feat = app
        .git
        .branches
        .iter()
        .position(|b| b.name == "feat")
        .unwrap();
    choose_in_branch_menu(&mut app, MenuCommand::GitBranch(BranchOp::Delete, feat));
    app.overlays.alert.as_mut().unwrap().checked = true;
    press_alert(&mut app, 0);
    assert!(app.git.branches.iter().all(|b| b.name != "feat"));
    assert!(app.git.branches.iter().all(|b| b.name != "origin/feat"));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&remote);
}

/// 未合并的二次确认仍带着第一次勾选的「同时删除远程」。
#[test]
fn force_delete_keeps_the_also_remote_choice() {
    use crate::app::git::branch::BranchOp;
    use crate::app::input::context_menu::MenuCommand;

    let Some((mut app, root)) = git_app("git-delete-force-also-remote", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    git_in(&root, &["switch", "-q", "-c", "side"]);
    git_in(&root, &["commit", "-q", "--allow-empty", "-m", "only here"]);
    let remote = root.with_extension("remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    git_in(
        root.parent().unwrap(),
        &["init", "-q", "--bare", remote.to_str().unwrap()],
    );
    git_in(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    // 先设上游，再留一个仅本地提交，这样 `branch -d` 会要求强制删除。
    git_in(&root, &["push", "-q", "-u", "origin", "side"]);
    git_in(
        &root,
        &["commit", "-q", "--allow-empty", "-m", "local only"],
    );
    git_in(&root, &["switch", "-q", "main"]);
    app.git_refresh();

    let side = app
        .git
        .branches
        .iter()
        .position(|b| b.name == "side")
        .unwrap();
    choose_in_branch_menu(&mut app, MenuCommand::GitBranch(BranchOp::Delete, side));
    let alert = app.overlays.alert.as_mut().unwrap();
    assert!(alert.suppression.is_some());
    assert!(!alert.checked);
    alert.checked = true;
    press_alert(&mut app, 0);
    assert!(app.git.branches.iter().any(|b| b.name == "side"));
    assert!(app.overlays.alert.as_ref().unwrap().buttons[0].destructive);
    press_alert(&mut app, 0);
    assert!(app.git.branches.iter().all(|b| b.name != "side"));
    assert!(app.git.branches.iter().all(|b| b.name != "origin/side"));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&remote);
}
