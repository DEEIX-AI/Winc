//! 「显示全部仓库」的测试：其他仓库的更改列在当前仓库之后，点击即切换过去。

use super::*;
use crate::app::OtherRow;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};

/// 建一个放着两个仓库 `a`、`b` 的目录并打开，各有一个改过的文件和一个未跟踪的文件。
pub(super) fn two_repositories(name: &str, dark: bool) -> Option<(App, PathBuf, PathBuf)> {
    let dir = search_folder(name);
    for repo in ["a", "b"] {
        let repo = dir.join(repo);
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/main.rs"), "fn main() { }\n").unwrap();
        if !make_repo(&repo) {
            return None;
        }
    }
    let mut app = app_with(&dir, dark);
    app.config.repository_scan_depth = Some(1);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return None;
    }
    let dir = app.editor.root().unwrap().to_path_buf();
    Some((app, dir.join("a"), dir.join("b")))
}

/// 在列表里换仓库只换当前仓库，不换要提交的内容：各文件的勾选和提交信息仍然留着。修改上一次
/// 提交时不一并提交其他仓库，它们的勾选留着；提交按钮只算列表里看得到的勾选。
#[test]
fn switching_repositories_keeps_checks_and_the_message() {
    let Some((mut app, a, b)) = two_repositories("git-commit-switch-keeps", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    // 当前仓库 `a`：改过的文件默认勾上，未跟踪的不勾；`b` 的文件默认都不勾，这里只勾一个。
    app.git.commit.message.set_text("一起提交");
    app.press_commit(CommitTarget::OtherCheck(1, 0));
    let a_state = app.current_check_state();
    assert_eq!(a_state, Some(false));

    // 点 `b` 的标题行：换到 `b`，勾选和提交信息不变。
    app.press_commit(CommitTarget::OtherRepository(1));
    assert_eq!(app.git.root.as_ref(), Some(&b));
    assert_eq!(app.git.commit.message.text(), "一起提交");
    assert_eq!(app.current_check_state(), Some(false));
    assert_eq!(app.other_group_state(0, None), a_state);
    assert_eq!(app.other_checked_count(), 1);

    // 换回 `a`：仍然。
    app.press_commit(CommitTarget::OtherRepository(0));
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert_eq!(app.current_check_state(), a_state);
    assert_eq!(app.other_group_state(1, None), Some(false));
    assert_eq!(app.git.commit.message.text(), "一起提交");

    // 关掉「显示全部仓库」、当前仓库一个都不勾：只剩看不到的勾选时提交按钮不可用。
    // 部分勾选时先全部勾上，再点一次全部取消。
    app.press_commit(CommitTarget::CurrentCheck);
    app.press_commit(CommitTarget::CurrentCheck);
    assert_eq!(app.current_check_state(), None);
    let status = app.git.status.clone().unwrap();
    assert!(app.commit_blocker(&status).is_none());
    app.run_commit_more_command(MenuCommand::CommitAllRepositories);
    assert!(app.commit_blocker(&status).is_some());
    app.run_commit_more_command(MenuCommand::CommitAllRepositories);

    // 修改上一次提交：只改当前仓库，`b` 勾上的文件不提交，勾选留着。
    app.press_commit(CommitTarget::CurrentCheck);
    app.git.commit.amend = true;
    app.git.commit.message.set_text("改过的说明");
    app.git_commit();
    assert_eq!(app.other_checked_count(), 1);
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}

/// 勾选式下其他仓库的文件有勾选框，默认不勾；勾上的文件随当前仓库的一起提交，各自提交到所在
/// 的仓库，用同一条提交信息。点勾选框不切换仓库。
#[test]
fn checked_files_of_other_repositories_are_committed_alongside() {
    let Some((mut app, a, b)) = two_repositories("git-commit-other-repositories", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    assert_eq!(app.other_group_state(1, None), None);
    assert_eq!(app.other_checked_count(), 0);
    let subject = |repo: &Path| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["log", "-1", "--format=%s"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    let before = subject(&b);

    // 勾上另一个仓库改过的文件：仓库的勾选框成为部分勾选，当前仓库不变，按钮的文件数加一。
    let hit = |app: &App, t: CommitTarget| app.hits.commit.iter().find(|(_, h)| *h == t).unwrap().0;
    let own = app.commit_scope();
    let check = hit(&app, CommitTarget::OtherCheck(1, 0));
    click(&mut app, (check.x + 8.0, check.y + 8.0));
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert_eq!(app.other_group_state(1, None), Some(false));
    assert_eq!(app.other_checked_count(), 1);
    assert_ne!(app.commit_scope(), own);
    // 「提交并推送」的确认框写明另外推送哪个仓库。
    assert_eq!(app.other_commit_names(), ["b"]);

    // 仓库标题行的勾选框：全部勾上，再点一次全部取消。
    paint(&mut app);
    let group = hit(&app, CommitTarget::OtherGroupCheck(1));
    click(&mut app, (group.x + 8.0, group.y + 8.0));
    assert_eq!(app.other_group_state(1, None), Some(true));
    click(&mut app, (group.x + 8.0, group.y + 8.0));
    assert_eq!(app.other_group_state(1, None), None);
    app.press_commit(CommitTarget::OtherCheck(1, 0));

    app.git.commit.message.set_text("两个仓库一起提交");
    app.git_commit();
    assert_eq!(subject(&a), "两个仓库一起提交");
    assert_eq!(subject(&b), "两个仓库一起提交");
    assert_ne!(before, subject(&b));
    assert_eq!(app.other_checked_count(), 0);

    // 没勾的文件留在另一个仓库里，没有被提交。
    assert!(b.join("src/new.rs").exists());
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(&b)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "?? src/new.rs");
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}

/// 暂存区视图中其他仓库的文件分为已暂存、未暂存两组，行尾的按钮暂存或取消暂存，不切换仓库；
/// 已暂存的内容随当前仓库一起提交，此时当前仓库没有暂存的更改不会被一并提交。
#[test]
fn staged_files_of_other_repositories_are_committed_alongside() {
    let Some((mut app, a, b)) = two_repositories("git-stage-other-repositories", false) else {
        return;
    };
    app.settings_toggle(Setting::GitStagingArea);
    app.run_action(Action::ShowCommit);
    app.run_commit_more_command(MenuCommand::CommitAllRepositories);
    app.poll_git();
    paint(&mut app);
    let git = |repo: &Path, args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim_end().to_owned()
    };
    use crate::app::OtherGroup::{Changes, Staged};
    let unstaged = [
        OtherRow::Current,
        OtherRow::Repository(1),
        OtherRow::Group(1, Changes),
        OtherRow::File(1, 0),
        OtherRow::File(1, 1),
    ];
    assert_eq!(app.commit_other_rows(), unstaged);
    assert_eq!(app.other_staged_count(), 0);

    // 暂存另一个仓库改过的文件：写入那个仓库的暂存区，当前仓库不变，按钮写明提交 1 个文件。
    let hit = |app: &App, t: CommitTarget| app.hits.commit.iter().find(|(_, h)| *h == t).unwrap().0;
    // 行尾的按钮悬停时才出现，取代状态字母。
    let has = |app: &App, t: CommitTarget| app.hits.commit.iter().any(|(_, h)| *h == t);
    assert!(!has(&app, CommitTarget::OtherStage(1, 0, true)));
    let row = hit(&app, CommitTarget::OtherFile(1, 0));
    app.on_mouse_move(row.x + 60.0, row.y + 4.0);
    paint(&mut app);
    let plus = hit(&app, CommitTarget::OtherStage(1, 0, true));
    click(&mut app, (plus.x + 8.0, plus.y + 8.0));
    app.poll_commit();
    app.poll_git();
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert_eq!(
        git(&b, &["status", "--porcelain"]),
        "M  src/main.rs\n?? src/new.rs"
    );
    let staged = [
        OtherRow::Current,
        OtherRow::Repository(1),
        OtherRow::Group(1, Staged),
        OtherRow::Staged(1, 0),
        OtherRow::Group(1, Changes),
        OtherRow::File(1, 1),
    ];
    assert_eq!(app.commit_other_rows(), staged);
    assert_eq!(app.commit_scope(), Some(CommitScope::Staged(1)));

    // 分组行的按钮作用于整组：全部取消暂存，再全部暂存，然后把未跟踪的文件移出。
    app.press_commit(CommitTarget::OtherGroupStage(1, false));
    app.poll_commit();
    app.poll_git();
    assert_eq!(app.commit_other_rows(), unstaged);
    app.press_commit(CommitTarget::OtherGroupStage(1, true));
    app.poll_commit();
    app.poll_git();
    assert_eq!(app.other_staged_count(), 2);
    app.press_commit(CommitTarget::OtherStage(1, 1, false));
    app.poll_commit();
    app.poll_git();
    assert_eq!(app.commit_other_rows(), staged);

    // 提交：只有另一个仓库暂存的文件进入提交，当前仓库未暂存的更改原样保留。
    let status = app.git.status.clone().unwrap();
    assert!(app.commit_blocker(&status).is_some());
    app.git.commit.message.set_text("提交另一个仓库暂存的内容");
    assert_eq!(app.commit_blocker(&status), None);
    app.git_commit();
    app.poll_commit();
    assert_eq!(
        git(&b, &["log", "-1", "--format=%s"]),
        "提交另一个仓库暂存的内容"
    );
    assert_eq!(git(&b, &["status", "--porcelain"]), "?? src/new.rs");
    assert_eq!(git(&a, &["log", "-1", "--format=%s"]), "first");
    assert_eq!(
        git(&a, &["status", "--porcelain"]),
        " M src/main.rs\n?? src/new.rs"
    );
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}

/// 当前仓库没有更改而另一个仓库有更改时提交卡片仍然显示，勾上另一个仓库的文件即可提交。
#[test]
fn a_clean_current_repository_commits_the_checked_files_of_others() {
    let Some((mut app, a, b)) = two_repositories("git-clean-current-commit", false) else {
        return;
    };
    git_in(&a, &["add", "-A"]);
    git_in(&a, &["commit", "-q", "-m", "clean"]);
    app.run_action(Action::ShowCommit);
    app.git_refresh();
    app.git_read_summaries();
    app.poll_git();
    paint(&mut app);
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert!(app.git.status.as_ref().unwrap().entries.is_empty());
    assert!(app.commit_compose_shown() && app.commit_parts().card.is_some());
    app.press_commit(CommitTarget::OtherCheck(1, 0));
    app.git.commit.message.set_text("only the other repository");
    let status = app.git.status.clone().unwrap();
    assert_eq!(app.commit_blocker(&status), None);
    app.git_commit();
    app.poll_commit();
    let subject = |repo: &Path| {
        let log = std::process::Command::new("git")
            .current_dir(repo)
            .args(["log", "-1", "--format=%s"])
            .output()
            .unwrap();
        String::from_utf8(log.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(subject(&b), "only the other repository");
    assert_eq!(subject(&a), "clean");
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}

/// 打开另一个仓库里的文件（提交视图开着时当前仓库不跟着换）：当前行追溯按文件所在的仓库跑；
/// 未跟踪的文件不跑，也不提示失败。
#[test]
fn inline_blame_follows_the_repository_of_the_file() {
    let Some((mut app, a, b)) = two_repositories("git-blame-other-repository", false) else {
        return;
    };
    // `b` 的 main.rs 恢复成提交里的样子：各行都有提交可以点。
    git_in(&b, &["checkout", "-q", "--", "src/main.rs"]);
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    app.git_read_summaries();
    app.poll_git();
    let blamed = |app: &mut App, path: &Path| {
        app.open_path(path);
        let id = app.editor.active().unwrap().id;
        app.update_blame(id);
        app.poll_blame();
        app.blame_of(id).is_some_and(|b| !b.lines.is_empty())
    };
    assert!(blamed(&mut app, &b.join("src/main.rs")));
    assert_eq!(app.git.root.as_ref(), Some(&a));

    // 点追溯的一行：切换到文件所在的仓库，在它的日志里选中那个提交。
    let id = app.editor.active().unwrap().id;
    let blame = app.blame_of(id).unwrap();
    let line = (blame.lines.iter())
        .position(|&c| !blame.commits[c as usize].uncommitted)
        .unwrap();
    let oid = blame.commits[blame.lines[line] as usize].oid.clone();
    app.click_blame(line);
    assert_eq!(app.git.root.as_ref(), Some(&b));
    let log = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(
        log.details.as_ref().map(|d| d.oid.as_str()),
        Some(oid.as_str())
    );
    app.git_switch_repository(0);
    assert!(!blamed(&mut app, &b.join("src/new.rs")));
    assert!(app.status.message.is_none());
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}

/// 右键「提交」面板里的仓库行：菜单同文件树中目录的四项，都作用于点中的那个仓库的根目录，不切换
/// 当前仓库；当前仓库、有更改的其他仓库和「没有更改的仓库」下的各行都有这个菜单。仓库就是打开的
/// 目录时没有相对路径，同文件树的根目录。
#[test]
fn repository_rows_offer_the_folder_menu_for_their_own_root() {
    use crate::app::input::context_menu::repository_menu;

    let Some((mut app, a, b)) = two_repositories("git-repository-menu", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    assert_eq!(app.git.root.as_ref(), Some(&a));
    let hit = |app: &App, t: CommitTarget| app.hits.commit.iter().find(|(_, h)| *h == t).unwrap().0;
    let all = vec![
        (MenuCommand::Reveal, true),
        (MenuCommand::OpenInTerminal, true),
        (MenuCommand::CopyPath, true),
        (MenuCommand::CopyRelativePath, true),
    ];

    let current = hit(&app, CommitTarget::CurrentRepository);
    right_click(&mut app, (current.x + 60.0, current.y + 4.0));
    assert_eq!(menu_commands(&app), all);
    app.run_menu_command(MenuCommand::CopyRelativePath);
    assert_eq!(app.clipboard.copied.as_deref(), Some("a"));

    // 另一个仓库：终端从它的根目录打开，当前仓库不变。
    let header = hit(&app, CommitTarget::OtherRepository(1));
    right_click(&mut app, (header.x + 60.0, header.y + 4.0));
    assert_eq!(menu_commands(&app), all);
    app.run_menu_command(MenuCommand::OpenInTerminal);
    assert_eq!(app.opened_terminal.as_deref(), Some(b.as_path()));
    assert_eq!(app.git.root.as_ref(), Some(&a));

    // 没有更改的仓库收在「没有更改的仓库」一组里，展开后右键其中的一行。
    git_in(&b, &["checkout", "-q", "--", "."]);
    std::fs::remove_file(b.join("src/new.rs")).unwrap();
    app.git_refresh();
    app.poll_git();
    app.git_read_summaries();
    app.poll_git();
    app.press_commit(CommitTarget::QuietRepositories);
    app.git.commit.fold_motion = None;
    assert_eq!(app.commit_other_rows().last(), Some(&OtherRow::Quiet(1)));
    paint(&mut app);
    let quiet = hit(&app, CommitTarget::OtherRepository(1));
    right_click(&mut app, (quiet.x + 60.0, quiet.y + 4.0));
    assert_eq!(menu_commands(&app), all);
    app.run_menu_command(MenuCommand::CopyPath);
    assert_eq!(app.clipboard.copied.as_deref(), b.to_str());
    assert_eq!(app.git.root.as_ref(), Some(&a));

    let root = repository_menu(false);
    assert!(!root.contains(&MenuEntry::Item(MenuCommand::CopyRelativePath, true)));
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}
