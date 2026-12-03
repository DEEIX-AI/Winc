//! 提交视图中提交历史一组的测试。

use super::*;
use crate::app::{CardState, HistoryTarget};
use winc_editor::git::recent::Side;

/// 先建立带上游引用的提交历史，再打开 Git 模块。
fn commit_history_app(name: &str, dark: bool) -> Option<(App, PathBuf)> {
    let dir = search_folder(name);
    let made = use_template(&dir, Template::CommitHistory, |dir| {
        if !build_repo(dir) {
            return false;
        }
        build_commit_history(dir);
        true
    });
    if !made {
        skip_without_git("无法用 git 建测试仓库");
        return None;
    }
    open_git_app(&dir, dark)
}

/// 建立一段含合并和标签的历史。两个本地提交尚未推送，另有一个提交只在上游。
fn build_commit_history(root: &Path) {
    git_in(root, &["add", "-A"]);
    git_in(root, &["commit", "-q", "-m", "Add entry point"]);
    git_in(root, &["switch", "-q", "-c", "feature"]);
    std::fs::write(root.join("src/new.rs"), "pub fn parse() {}\n").unwrap();
    git_in(root, &["commit", "-q", "-am", "Parse the config file"]);
    git_in(root, &["switch", "-q", "main"]);
    std::fs::write(root.join("README.md"), "# Demo\n").unwrap();
    git_in(root, &["add", "-A"]);
    git_in(root, &["commit", "-q", "-m", "Write the readme"]);
    git_in(
        root,
        &[
            "merge",
            "-q",
            "--no-ff",
            "feature",
            "-m",
            "Merge branch 'feature'",
        ],
    );
    git_in(root, &["branch", "-q", "-D", "feature"]);
    git_in(root, &["tag", "v0.1"]);
    // 上游：在合并提交之上多一个提交。
    git_in(root, &["switch", "-q", "-c", "upstream"]);
    git_in(
        root,
        &["commit", "-q", "--allow-empty", "-m", "Fix a typo upstream"],
    );
    git_in(
        root,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/demo.git",
        ],
    );
    git_in(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git_in(root, &["switch", "-q", "main"]);
    git_in(root, &["branch", "-q", "-D", "upstream"]);
    git_in(root, &["branch", "-q", "--set-upstream-to=origin/main"]);
    std::fs::write(root.join("src/main.rs"), "fn main() { run(); }\n").unwrap();
    git_in(root, &["commit", "-q", "-am", "Run the app on start"]);
    std::fs::write(root.join("src/main.rs"), "fn main() { run(); log(); }\n").unwrap();
    git_in(root, &["commit", "-q", "-am", "Log startup"]);
}

/// 检查不排出各行的行数与排出的各行一致。
fn check_line_count(app: &App) {
    assert_eq!(app.history_line_count(), app.history_lines().len());
}

/// 返回提交历史中说明为 `subject` 的提交的下标和位置。
fn find(app: &App, subject: &str) -> (usize, Side) {
    let recent = app.git.commit.history.recent.as_ref().unwrap();
    let i = (recent.commits.iter()).position(|c| c.subject == subject);
    let i = i.unwrap_or_else(|| panic!("{subject}"));
    (i, recent.sides[i])
}

/// 提交历史在改动列表下面，默认展开；列出当前分支和上游的提交，尚未推送、尚未拉取的各有
/// 区分。点击一个提交在预览标签中依次显示该提交的全部更改，双击在日志中选中该提交；悬停时读取详情
/// 卡片的内容；右键点在提交上弹出提交菜单。
#[test]
fn history_lists_the_branch_and_its_upstream_below_the_changes() {
    let Some((mut app, root)) = commit_history_app("git-commit-history", false) else {
        return;
    };
    app.config.git_commit_history = Some(true);
    std::fs::write(root.join("notes.txt"), "draft\n").unwrap();
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    paint(&mut app);

    assert_eq!(find(&app, "Log startup").1, Side::Outgoing);
    assert_eq!(find(&app, "Run the app on start").1, Side::Outgoing);
    assert_eq!(find(&app, "Fix a typo upstream").1, Side::Incoming);
    assert_eq!(find(&app, "Merge branch 'feature'").1, Side::Both);
    assert_eq!(find(&app, "first").1, Side::Both);
    let parts = app.commit_parts();
    let history = parts.history.unwrap();
    assert_eq!(parts.list.bottom(), history.y);
    assert!(history.bottom() <= parts.card.unwrap().y);
    let (i, _) = find(&app, "Write the readme");
    let target = CommitTarget::History(HistoryTarget::Commit(i));
    let (row, _) = *(app.hits.commit.iter())
        .find(|(_, t)| *t == target)
        .unwrap();
    let menu = app.history_context_target(row.x + 40.0, row.y + row.h / 2.0);
    assert_eq!(
        menu.as_deref(),
        Some(app.git.commit.history.commit(i).unwrap().0.oid.as_str())
    );

    // 单击：预览标签中依次显示该提交的全部更改，只读；该行铺选中的底色，各行不变。
    let oid = app.git.commit.history.commit(i).unwrap().0.oid.clone();
    let count = app.history_lines().len();
    app.pointer.last_click = None;
    app.press_commit(target);
    app.poll_combined();
    paint(&mut app);
    assert_eq!(
        app.combined_commit().map(|c| c.oid.as_str()),
        Some(oid.as_str())
    );
    assert!(app.combined_active());
    let title = app.editor.active().unwrap().title.clone().unwrap();
    assert_eq!(title, format!("{} - Write the readme", &oid[..7]));
    let tab = app.combined_tab().unwrap();
    let paths: Vec<_> = tab.sections.iter().map(|s| s.path.clone()).collect();
    assert_eq!(paths, [root.join("README.md")]);
    assert!(matches!(
        tab.sections[0].body,
        crate::app::git::combined::Body::Ready(_)
    ));
    assert_eq!(app.history_lines().len(), count);
    check_line_count(&app);

    // 打开「未提交的更改」：同一个预览标签换回未提交的更改。
    app.open_combined(None);
    assert!(app.combined_commit().is_none() && app.combined_active());
    let tab = app.combined_tab().unwrap();
    assert!(
        tab.sections
            .iter()
            .any(|s| s.path == root.join("notes.txt"))
    );

    // 后台重新读取到新的结果、还没重新绘制时，绘制时记下的下标已对不上：点击和右键不处理。
    app.git.commit.history.outdate();
    app.track_history();
    app.pointer.last_click = None;
    app.press_commit(target);
    assert!(app.combined_commit().is_none());
    assert!(
        app.history_context_target(row.x + 40.0, row.y + row.h / 2.0)
            .is_none()
    );
    paint(&mut app);

    // 双击：在日志标签中选中该提交。
    app.pointer.last_click = None;
    app.on_mouse_move(row.x + 40.0, row.y + row.h / 2.0);
    app.press_commit(target);
    // 第一次按下可能就地读取 Git，耗时超过连击的间隔：第二次按下紧接着第一次（见
    // `double_click`）。
    if let Some(last) = &mut app.pointer.last_click {
        last.at = std::time::Instant::now();
    }
    app.press_commit(target);
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(oid.as_str()));
    app.run_action(Action::ShowCommit);
    paint(&mut app);

    // 悬停提交：在后台读取完整的说明和改动的统计，按提交号记下，显示为详情卡片。
    app.on_mouse_move(row.x + 40.0, row.y + row.h / 2.0);
    paint(&mut app);
    app.poll_commit();
    let Some(CardState::Ready(card)) = app.history_card(i) else {
        panic!("{:?}", app.history_card(i));
    };
    assert_eq!(card.message, "Write the readme");
    assert_eq!((card.files, card.added, card.removed), (1, 1, 0));
    assert!(Hover::Commit(target).has_tooltip());

    // 读取失败：记为失败，鼠标仍停在这一行时不反复读取。
    let oid = app.git.commit.history.commit(i).unwrap().0.oid.clone();
    app.history_card_arrived(oid, Err("failed".into()));
    paint(&mut app);
    assert_eq!(app.history_card(i), Some(&CardState::Failed));

    // 悬停标题时右端是「在日志中显示」。
    let title = CommitTarget::History(HistoryTarget::Title);
    let (head, _) = *(app.hits.commit.iter()).find(|(_, t)| *t == title).unwrap();
    app.on_mouse_move(head.x + 20.0, head.y + head.h / 2.0);
    paint(&mut app);
    let log = CommitTarget::History(HistoryTarget::Log);
    assert!((app.hits.commit.iter()).any(|(_, t)| *t == log));
    app.press_commit(log);
    assert!(app.editor.active().unwrap().log.is_some());
    app.run_action(Action::ShowCommit);
    paint(&mut app);

    // 收起整组：只剩标题一行。
    app.press_commit(CommitTarget::History(HistoryTarget::Title));
    app.settle_animations();
    paint(&mut app);
    let closed = app.commit_parts().history.unwrap();
    assert_eq!(closed.h, crate::app::git::commit::DRAWER_CLOSED);
    assert!(!(app.hits.commit.iter()).any(|(_, t)| *t == target));
    let _ = std::fs::remove_dir_all(&root);
}

/// 右键点在提交历史的提交上弹出提交菜单：第一项是「在日志中显示」，没有依赖日志标签的比较和
/// 转到；尚未拉取的提交不能改写。命令作用于提交视图所在的仓库。
#[test]
fn history_commits_offer_the_commit_menu() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

    let Some((mut app, root)) = commit_history_app("git-commit-history-menu", false) else {
        return;
    };
    app.config.git_commit_history = Some(true);
    git_in(
        &root,
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "Tidy up\n\nWith a body.",
        ],
    );
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    paint(&mut app);
    let right_click_on = |app: &mut App, subject: &str| {
        let (i, _) = find(app, subject);
        let target = CommitTarget::History(HistoryTarget::Commit(i));
        let (row, _) = *(app.hits.commit.iter())
            .find(|(_, t)| *t == target)
            .unwrap();
        right_click(app, (row.x + 60.0, row.y + row.h / 2.0));
        app.git.commit.history.commit(i).unwrap().0.oid.clone()
    };

    let oid = right_click_on(&mut app, "Run the app on start");
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::HistoryCommit(oid.clone()));
    assert_eq!(
        menu.entries[0],
        MenuEntry::Item(MenuCommand::LogShowInLog, true)
    );
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::LogReword, true)));
    assert!(commands.contains(&(MenuCommand::LogPushUpTo, true)));
    for absent in [MenuCommand::LogGoTo, MenuCommand::LogCompareRevision] {
        assert!(!commands.iter().any(|(c, _)| *c == absent), "{absent:?}");
    }
    app.run_menu_command(MenuCommand::LogCopyShortOid);
    assert_eq!(app.clipboard.copied.as_deref(), Some(&oid[..7]));

    // 完整的说明在后台读取后复制。
    right_click_on(&mut app, "Tidy up");
    app.run_menu_command(MenuCommand::LogCopyMessage);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("Tidy up\n\nWith a body.")
    );

    // 尚未拉取的提交不在当前分支上：不能改写。
    right_click_on(&mut app, "Fix a typo upstream");
    assert!(menu_commands(&app).contains(&(MenuCommand::LogReword, false)));

    // 「在日志中显示」：打开日志标签并选中该提交。
    right_click_on(&mut app, "Run the app on start");
    app.run_menu_command(MenuCommand::LogShowInLog);
    paint(&mut app);
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(view.selected_oid(), Some(oid.as_str()));
    let _ = std::fs::remove_dir_all(&root);
}

/// 新的提交和移动的引用使提交历史重新读取；换了仓库或仓库还没有提交时不显示这一组。
#[test]
fn history_follows_new_commits_and_hides_without_any() {
    let Some((mut app, root)) = git_app("git-commit-history-follow", false) else {
        return;
    };
    app.config.git_commit_history = Some(true);
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let count = |app: &App| (app.git.commit.history.recent.as_ref()).map_or(0, |r| r.commits.len());
    assert_eq!(count(&app), 1);
    assert!(
        app.git
            .commit
            .history
            .recent
            .as_ref()
            .unwrap()
            .sides
            .iter()
            .all(|s| *s == Side::Both)
    );

    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "second"]);
    app.git_refresh();
    paint(&mut app);
    assert_eq!(count(&app), 2);
    // 只移动标签也重新读取：提交上的徽章随之更新。
    git_in(&root, &["tag", "v1"]);
    app.git_refresh();
    paint(&mut app);
    let recent = app.git.commit.history.recent.as_ref().unwrap();
    assert!(
        recent.commits[0]
            .refs
            .contains(&winc_editor::git::Ref::Tag("v1".into()))
    );

    let empty = search_folder("git-commit-history-empty");
    git_in(&empty, &["init", "-q", "-b", "main"]);
    // 换到另一个仓库：此前仓库的提交立即不再显示，收起的状态保留。
    app.press_commit(CommitTarget::History(HistoryTarget::Title));
    app.git_set_root(Some(empty.clone()));
    app.track_history();
    assert!(app.git.commit.history.recent.is_none());
    assert!(!app.git.commit.history.drawer.open);
    let mut app = app_with(&empty, false);
    app.settings_toggle(Setting::GitModule);
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    assert!(app.git.status.is_some());
    assert!(app.git.commit.history.recent.is_none());
    assert!(app.commit_parts().history.is_none());
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&empty);
}
