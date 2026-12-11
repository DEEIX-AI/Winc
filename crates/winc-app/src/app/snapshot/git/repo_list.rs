//! 仓库列表的测试：嵌套的仓库、手动添加、从列表中移除，以及附加目录中的仓库。

use std::time::{Duration, Instant};

use crate::app::input::context_menu::{MenuCommand, MenuTarget};

use super::*;

/// 在 `dir` 下建一个只有 `src/main.rs` 的仓库，返回它经过符号链接解析后的路径。
fn repo_at(dir: &Path) -> Option<PathBuf> {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    make_repo(dir).then(|| winc_config::files::canonicalize(dir).unwrap())
}

/// 打开 `dir` 并开启 Git，只查找一层子目录；git 不可用时返回 `None`。
fn open_shallow(dir: &Path) -> Option<App> {
    let mut app = app_with(dir, false);
    app.config.repository_scan_depth = Some(1);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return None;
    }
    settle(&mut app, |app| !app.git_scanning());
    Some(app)
}

/// 收取后台结果，直到 `done` 成立或超时。
fn settle(app: &mut App, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.poll_git();
        if done(app) || Instant::now() > deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 在「添加仓库」对话框中输入 `text` 并提交，收下查找的结果。
fn add_by_hand(app: &mut App, text: &str) {
    app.open_add_repository_dialog();
    let form = app
        .overlays
        .form_dialog
        .as_mut()
        .expect("打开了添加仓库对话框");
    assert_eq!(form.kind, FormKind::AddRepository);
    form.name.set_text(text);
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_none());
    app.poll_git();
}

#[test]
fn nested_repositories_join_the_list_and_are_not_the_parent_s_changes() {
    let dir = search_folder("git-repo-list-nested");
    let Some(outer) = repo_at(&dir) else {
        return;
    };
    // 外层仓库提交以后才建的内层仓库：外层只把它看作一个未跟踪的目录。
    let Some(inner) = repo_at(&dir.join("libs/inner")) else {
        return;
    };
    let Some(mut app) = open_shallow(&outer) else {
        return;
    };
    // 只查找一层时找不到 `libs/inner`：它由读外层仓库的状态时发现。
    settle(&mut app, |app| app.git.repositories.contains(&inner));
    assert_eq!(app.git.repositories, [outer.clone(), inner.clone()]);
    assert_eq!(app.git.root.as_ref(), Some(&outer));
    let status = app.git.status.as_ref().unwrap();
    assert_eq!(status.nested, std::slice::from_ref(&inner));
    let entries = status.entries.iter();
    assert!(entries.clone().all(|e| !e.path.starts_with(&inner)));
    assert!(entries.clone().any(|e| e.path.ends_with("src/new.rs")));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_repository_removed_from_the_list_stays_out_until_added_again() {
    let dir = search_folder("git-repo-list-forget");
    let (Some(a), Some(b)) = (repo_at(&dir.join("a")), repo_at(&dir.join("b"))) else {
        return;
    };
    let Some(mut app) = open_shallow(&dir) else {
        return;
    };
    settle(&mut app, |app| app.git.repositories.len() == 2);
    app.git_set_root(Some(b.clone()));

    // 仓库选择器中每个仓库的菜单里有「从列表中移除」；移除当前仓库时换到第一个。
    app.open_places(true);
    app.open_context_menu(MenuTarget::Location(b.clone(), None), (0.0, 0.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::LocationForget, true)));
    app.run_menu_command(MenuCommand::LocationForget);
    assert!(!app.overlays.picker.open);
    assert_eq!(app.git.repositories, std::slice::from_ref(&a));
    assert_eq!(app.git.root.as_ref(), Some(&a));
    let removed = |app: &App| app.current_session().unwrap().repositories.removed.clone();
    assert_eq!(removed(&app), std::slice::from_ref(&b));

    // 只剩一个仓库时不能再移除。
    app.open_places(true);
    app.open_context_menu(MenuTarget::Location(a.clone(), None), (0.0, 0.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::LocationForget, false)));
    app.overlays.context_menu = None;
    app.close_picker();

    // 再次查找、打开其中的文件都不会让它回到列表。
    app.git_folder_changed();
    settle(&mut app, |app| !app.git_scanning());
    assert_eq!(app.git.repositories, std::slice::from_ref(&a));
    app.open_path(&b.join("src/main.rs"));
    app.git_follow_active();
    assert_eq!(app.git.repositories, std::slice::from_ref(&a));

    // 手动添加后恢复，不再记为移除。
    add_by_hand(&mut app, "b");
    assert_eq!(app.git.repositories, [a.clone(), b.clone()]);
    assert!(removed(&app).is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 回归：在窗口里切到另一个目录（如另一个工作树），恢复的附加目录里的仓库也在列表中。
#[test]
fn restored_extra_folders_bring_their_repositories_back() {
    let dir = search_folder("git-repo-list-restored");
    let (Some(other), Some(main), Some(extra)) = (
        repo_at(&dir.join("other")),
        repo_at(&dir.join("main")),
        repo_at(&dir.join("extra")),
    ) else {
        return;
    };
    let Some(mut app) = open_shallow(&other) else {
        return;
    };
    app.state.set_session(winc_config::Session {
        folder: main.clone(),
        folders: vec![extra.clone()],
        ..winc_config::Session::default()
    });
    app.open_folder_now(&main);
    settle(&mut app, |app| !app.git_scanning());
    assert_eq!(app.git.repositories, [main.clone(), extra]);
    assert_eq!(app.git.root.as_ref(), Some(&main));

    std::fs::remove_dir_all(&dir).unwrap();
}
