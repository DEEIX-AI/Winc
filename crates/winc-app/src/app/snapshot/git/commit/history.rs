//! 提交视图中提交历史一组的测试。

use super::*;
use crate::app::HistoryTarget;
use winc_editor::git::recent::Side;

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
