//! Git 模块整体的测试：开关、文件树装饰、上下文栏、视图切换、切换目录与损坏的仓库。

use super::*;

#[test]
fn a_folder_of_repositories_can_switch_between_them() {
    let dir = search_folder("git-repositories");
    let (a, b, deep) = (dir.join("a"), dir.join("b"), dir.join("group/deep"));
    for repo in [&a, &b, &deep] {
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
        if !make_repo(repo) {
            return;
        }
    }
    let mut app = app_with(&dir, false);
    app.config.repository_scan_depth = Some(1);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let dir = app.editor.root().unwrap().to_path_buf();
    let (a, b, deep) = (dir.join("a"), dir.join("b"), dir.join("group/deep"));

    // 查找层数为 1 时只看第一层子目录，按名字排序，默认用第一个。
    assert_eq!(app.git.repositories, [a.clone(), b.clone()]);
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert!(app.git.status.is_some());
    assert_eq!(app.git_repository_name(1), "b");

    // 从项目菜单切换。
    app.git_switch_repository(1);
    assert_eq!(app.git.root.as_ref(), Some(&b));
    assert!(app.git.status.is_some());

    // 打开另一个仓库的文件：跟过去。更深的仓库也加入列表。
    app.open_path(&a.join("src/main.rs"));
    app.git_follow_active();
    assert_eq!(app.git.root.as_ref(), Some(&a));
    app.open_path(&deep.join("src/main.rs"));
    app.git_follow_active();
    assert_eq!(app.git.root.as_ref(), Some(&deep));
    assert!(app.git.repositories.contains(&deep));
    assert_eq!(
        app.git_repository_name(2),
        "group/deep".replace('/', std::path::MAIN_SEPARATOR_STR)
    );

    // 切换仓库时沿用找到的 git，切回去时马上有状态。
    let tool = app.git.tool.get();
    assert!(tool.is_some());
    app.git_switch_repository(1);
    assert!(app.git.tool.get().is_some());
    assert!(app.git.status.is_some());
    assert_eq!(
        app.git.status.as_ref().unwrap().head,
        Some(Head::Branch("main".into()))
    );

    // 重新查找时保留已加入的仓库。
    app.git_discover();
    assert!(app.git.repositories.contains(&deep));

    // 正在看提交视图时不跟随，新仓库只加入列表。
    app.git_switch_repository(0);
    app.panels.sidebar.view = SidebarView::Commit;
    let shallow = dir.join("group/other");
    std::fs::create_dir_all(shallow.join("src")).unwrap();
    std::fs::write(shallow.join("src/main.rs"), "fn main() {}\n").unwrap();
    if !make_repo(&shallow) {
        return;
    }
    app.open_path(&shallow.join("src/main.rs"));
    app.git_follow_active();
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert!(app.git.repositories.contains(&shallow));
    app.panels.sidebar.view = SidebarView::Files;
    app.git_switch_repository(2);

    // 每个位置都能看到分支和改动数：另一个仓库改一个文件，后台读到以后显示。
    std::fs::write(b.join("src/main.rs"), "fn changed() {}\n").unwrap();
    app.git_discover();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline && app.place_state(&b).changes == 0 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let state = app.place_state(&b);
    assert_eq!(state.head.as_deref(), Some("main"));
    assert!(state.changes > 0);
    // 当前仓库用最新的状态。
    let root = app.git.root.clone().unwrap();
    assert_eq!(app.place_state(&root).head.as_deref(), Some("main"));

    // 提交信息写了字时不跟随，文字不会丢。
    let root_before = app.git.root.clone();
    app.git.commit.message.insert("draft");
    app.open_path(&b.join("src/main.rs"));
    app.git_follow_active();
    assert_eq!(app.git.root.as_ref(), root_before.as_ref());
    assert_eq!(app.git.commit.message.text(), "draft");

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 唯一的日志标签（`path` 为真时是文件历史）。
fn log(app: &App, path: bool) -> &winc_editor::git::log::LogView {
    let docs = app.editor.documents.iter();
    let mut views = docs.filter_map(|d| d.log.as_deref());
    views.find(|v| v.query.path.is_some() == path).unwrap()
}

/// 换仓库时日志跟着换、从头读取，筛选清空、选中新仓库的 `HEAD`；文件历史留在它的仓库，
/// 切到它时跟回去。
#[test]
fn the_log_follows_the_repository_and_file_histories_stay() {
    let dir = search_folder("git-log-repositories");
    let (a, b) = (dir.join("a"), dir.join("b"));
    for repo in [&a, &b] {
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
        if !make_repo(repo) {
            return;
        }
    }
    for (repo, subject) in [(&a, "in a"), (&b, "in b")] {
        git_in(repo, &["commit", "-q", "--allow-empty", "-m", subject]);
    }
    let mut app = app_with(&dir, false);
    app.config.repository_scan_depth = Some(1);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let dir = app.editor.root().unwrap().to_path_buf();
    let (a, b) = (dir.join("a"), dir.join("b"));
    assert_eq!(app.git.root.as_ref(), Some(&a));

    let settle = |app: &mut App, done: &dyn Fn(&App) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline && !done(app) {
            paint(app);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    let top = |app: &App, path: bool| log(app, path).commits.first().map(|c| c.subject.clone());

    app.git_file_history(&a.join("src/main.rs"));
    settle(&mut app, &|app| top(app, true).is_some());
    app.run_action(Action::GitShowLog);
    settle(&mut app, &|app| top(app, false).is_some());
    assert_eq!(top(&app, false).as_deref(), Some("in a"));
    app.git.log.filter.set_text("in");
    if let Some(view) = app.editor.active_mut().and_then(|d| d.log.as_deref_mut()) {
        view.query.text = "in".into();
    }

    // 在项目列表里换到 b：日志换成 b 的当前分支，筛选和选中项清空。
    app.git_switch_repository(1);
    settle(&mut app, &|app| top(app, false).as_deref() == Some("in b"));
    let main = log(&app, false);
    assert_eq!(main.root.as_ref(), Some(&b));
    assert_eq!(top(&app, false).as_deref(), Some("in b"));
    assert_eq!(main.query.branches, ["main"]);
    assert!(main.query.text.is_empty());
    // 选中的是 b 的 `HEAD`，不是之前在 a 里选中的。
    let head = main.details.as_ref().map(|d| d.oid.as_str());
    assert_eq!(head, main.commits.first().map(|c| c.oid.as_str()));
    assert_eq!(app.git.log.filter.text(), "");

    // 文件历史仍是 a 的，切到它时当前仓库跟回 a，日志也跟着换回来。
    assert_eq!(log(&app, true).root.as_ref(), Some(&a));
    let mut docs = app.editor.documents.iter();
    let history = docs.position(|d| d.log.as_deref().is_some_and(|v| v.query.path.is_some()));
    app.editor.active = history;
    app.git_follow_active();
    assert_eq!(app.git.root.as_ref(), Some(&a));
    settle(&mut app, &|app| top(app, false).as_deref() == Some("in a"));
    assert_eq!(log(&app, false).root.as_ref(), Some(&a));
    assert_eq!(top(&app, true).as_deref(), Some("first"));

    // 另一个仓库里同名文件的历史占用同一个标签时，换成那个文件的。
    app.git_switch_repository(1);
    app.git_file_history(&b.join("src/main.rs"));
    settle(&mut app, &|app| top(app, true).is_some());
    assert_eq!(log(&app, true).root.as_ref(), Some(&b));
    let count = app
        .editor
        .documents
        .iter()
        .filter(|d| d.log.is_some())
        .count();
    assert_eq!(count, 2);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn git_module_is_off_until_switched_on_and_clears_when_off() {
    let dir = search_folder("git-module");
    if !make_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir, false);
    assert!(!app.git_enabled());
    assert!(app.git.root.is_none() && app.git.status.is_none());

    app.settings_toggle(Setting::GitModule);
    assert!(app.git_enabled());
    // 未安装开发者工具或找不到 git 时，只检查开关本身。
    if git_unusable(&app) {
        return;
    }
    // 只有一个仓库：仓库列表里只有它自己。
    assert_eq!(app.git.repositories.len(), 1);
    assert_eq!(app.git.repositories.first(), app.git.root.as_ref());
    let status = app.git.status.clone().expect("刷新是就地完成的");
    assert_eq!(status.head, Some(Head::Branch("main".into())));
    let main = app.editor.root().unwrap().join("src/main.rs");
    assert_eq!(app.git.change_of(&main), Some(Change::Modified));
    let new = app.editor.root().unwrap().join("src/new.rs");
    assert_eq!(app.git.change_of(&new), Some(Change::Untracked));
    assert_eq!(
        app.git.change_of(&app.editor.root().unwrap().join("src")),
        Some(Change::Modified)
    );

    // 绘制一帧：文件树和状态栏都能正常绘制，不会因为装饰出错。
    paint(&mut app);

    app.settings_toggle(Setting::GitModule);
    assert!(!app.git_enabled());
    assert!(app.git.root.is_none() && app.git.status.is_none());
    assert_eq!(app.git.change_of(&main), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn outside_changes_refresh_the_status_unless_git_ignores_them() {
    let dir = search_folder("git-ignored-tracked");
    if !make_repo(&dir) {
        return;
    }
    std::fs::write(dir.join(".gitignore"), "target/\n*.log\n").unwrap();
    std::fs::write(dir.join("keep.log"), "one\n").unwrap();
    git_in(&dir, &["add", "-f", ".gitignore", "keep.log"]);
    git_in(&dir, &["commit", "-q", "-m", "log"]);
    std::fs::create_dir_all(dir.join("target/debug")).unwrap();
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let root = app.editor.root().unwrap().to_path_buf();
    let changed = |path: PathBuf| winc_editor::Changes {
        paths: vec![path],
        rescan: false,
        git: false,
        repository: false,
    };

    // 被忽略目录中的变化和仓库之外的变化不触发状态刷新。
    let generation = app.git.generation;
    std::fs::write(root.join("target/debug/app"), "x").unwrap();
    app.apply_changes(changed(root.join("target/debug/app")));
    app.apply_changes(changed(PathBuf::from("/elsewhere/file")));
    assert_eq!(app.git.generation, generation);

    // 已跟踪的文件即使匹配忽略规则，被其他程序修改后仍然触发状态刷新。
    let log = root.join("keep.log");
    assert_eq!(app.git.change_of(&log), None);
    std::fs::write(&log, "two\n").unwrap();
    app.apply_changes(changed(log.clone()));
    assert_eq!(app.git.change_of(&log), Some(Change::Modified));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 截图：每个主题各一张，左侧提交视图、右侧带语法高亮的 Rust 差异（三种改动齐全），
/// 光标与选区在右侧。
#[test]
#[ignore]
fn shoot_themes() {
    const BEFORE: &str = "use std::collections::HashMap;\n\n/// 按名字查用户的缓存。\n#[derive(Debug, Default)]\npub struct Cache {\n    users: HashMap<String, u32>,\n    hits: usize,\n}\n\nimpl Cache {\n    pub fn get(&mut self, name: &str) -> Option<u32> {\n        // 先查缓存\n        let id = self.users.get(name).copied();\n        if id.is_some() {\n            self.hits += 1;\n        }\n        id\n    }\n\n    pub fn clear(&mut self) {\n        self.users.clear();\n    }\n}\n";
    let after = BEFORE
        .replace(
            "hits: usize,\n",
            "hits: usize,\n    misses: usize,\n    limit: Option<usize>,\n",
        )
        .replace(
            "            self.hits += 1;\n",
            "            self.hits += 1;\n        } else {\n            self.misses += 1;\n",
        )
        .replace(
            "    pub fn clear(&mut self) {\n        self.users.clear();\n    }\n",
            "",
        );
    let themes = Themes::built_in();
    for dark in [false, true] {
        for theme in themes.list(dark) {
            let name = theme.id.as_ref();
            let dir = search_folder(&format!("theme-{name}"));
            std::fs::write(dir.join("src/main.rs"), BEFORE).unwrap();
            if !make_repo(&dir) {
                return;
            }
            std::fs::write(dir.join("src/main.rs"), &after).unwrap();
            std::fs::write(dir.join("src/new.rs"), "pub fn new() {}\n").unwrap();
            let mut app = app_with(&dir, dark);
            if dark {
                app.config.dark_theme = Some(name.to_owned());
            } else {
                app.config.light_theme = Some(name.to_owned());
            }
            app.set_theme(if dark {
                winit::window::Theme::Dark
            } else {
                winit::window::Theme::Light
            });
            app.settings_toggle(Setting::GitModule);
            app.run_action(Action::ShowCommit);
            app.edit_field(|f| f.insert("缓存记下没命中的次数"));
            let main = app.editor.root().unwrap().join("src/main.rs");
            let index = app
                .git
                .status
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .position(|e| e.path == main);
            paint(&mut app);
            app.press_commit(CommitTarget::File(index.unwrap()));
            // 在右侧双击选中一个词，光标位于右侧。
            paint(&mut app);
            let view = app.editor.active().unwrap().diff.as_deref().unwrap();
            let parts = app.diff_parts(view);
            let lh = app.fonts.line_height;
            let at = (
                parts.panes[RIGHT].text.x
                    + crate::app::diff::DIFF_TEXT_PAD
                    + app.metrics.cell * 13.3,
                parts.body.y + lh * 12.5,
            );
            double_click(&mut app, at);
            shoot(&mut app, &format!("theme-{name}"));
            // 文件视图加编辑区：文件树与代码并排。
            app.set_sidebar_view(crate::layout::SidebarView::Files);
            app.open_path(&dir.join("src/main.rs"));
            app.focus = Focus::Editor;
            shoot(&mut app, &format!("theme-{name}-editor"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// 尚未找到 git 时，由最先用到 git 的后台任务查找，结果留给之后的任务和界面线程，
/// 避免每个任务各查一次并在用完后丢弃。
#[test]
fn the_first_git_job_to_find_git_shares_it() {
    let dir = search_folder("git-shared-tool");
    if !long_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    // 状态刷新找到的 git 保留在缓存中；清除缓存后，打开日志的任务自行查找，结果同样保留。
    assert!(app.git.tool.get().is_some());
    app.git.tool.forget();
    assert!(app.git.tool.get().is_none());
    assert!(app.run_action(Action::GitShowLog));
    assert!(app.git.tool.get().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn broken_repositories_explain_why_instead_of_loading_forever() {
    let Some((mut app, root)) = git_app("git-broken", false) else {
        return;
    };
    std::fs::write(root.join(".git/HEAD"), "garbage\n").unwrap();
    app.git_refresh();
    assert!(app.git.status.is_none());
    assert!(app.git.problem.is_some());
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    app.open_settings();
    paint(&mut app);
    let _ = std::fs::remove_dir_all(&root);
}

/// 切换目录：旧仓库的分支操作与写了一半的提交信息不带入新目录；旧仓库晚到的结果只在状态栏
/// 提示一句，不在当前目录打开差异，也不改动当前状态。
#[test]
fn switching_folders_leaves_the_old_repos_work_behind() {
    let Some((mut app, root)) = git_app("git-switch-away", false) else {
        return;
    };
    app.git.commit.message.set_text("写了一半");
    app.git.commit.amend = true;
    app.git.branch.running = Some("拉取".into());

    let other = search_folder("git-switch-target");
    app.open_path(&other);
    assert_ne!(app.git.root.as_deref(), Some(root.as_path()));
    assert!(app.git.branch.running.is_none());
    assert_eq!(app.git.commit.message.text(), "");
    assert!(!app.git.commit.amend);

    // 旧仓库的拉取完成：在状态栏说明在哪个目录完成；当前目录正在进行的操作不受影响。
    app.git.branch.running = Some("推送".into());
    app.pulled_in(&root);
    assert_eq!(app.git.branch.running.as_deref(), Some("推送"));
    let name = winc_editor::display_name(&root).into_owned();
    assert_eq!(
        app.status.message.as_deref(),
        Some(format!("已在「{name}」中拉取").as_str())
    );
    // 旧仓库的差异晚到了：不开标签，也不提示。
    app.status.message = None;
    let tabs = app.editor.documents.len();
    app.diff_failed_in(&root, &root.join("src/main.rs"));
    assert_eq!(app.editor.documents.len(), tabs);
    assert!(app.status.message.is_none());

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&other);
}

/// 建一个放着多个仓库的目录：`a`、`group/b`、`group/deep/c`，打开它并等后台查找完成。
fn nested_repositories(name: &str) -> Option<(App, PathBuf)> {
    let dir = search_folder(name);
    for repo in ["a", "group/b", "group/deep/c"] {
        let repo = dir.join(repo);
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
        if !make_repo(&repo) {
            return None;
        }
    }
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.git.repositories.len() < 3 && std::time::Instant::now() < deadline {
        app.poll_git();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Some((app, dir))
}

#[test]
fn nested_repositories_are_found_in_the_background_without_moving_earlier_ones() {
    let Some((mut app, dir)) = nested_repositories("git-nested") else {
        return;
    };
    let names: Vec<String> = (0..app.git.repositories.len())
        .map(|i| app.git_repository_name(i))
        .collect();
    assert_eq!(names, ["a", "group/b", "group/deep/c"]);
    assert_eq!(app.git.root.as_ref(), app.git.repositories.first());

    // 配置的层数生效：只找一层时找不到更深的。
    app.config.repository_scan_depth = Some(1);
    app.git_folder_changed();
    std::thread::sleep(std::time::Duration::from_millis(200));
    app.poll_git();
    assert_eq!(app.git.repositories.len(), 1);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn drafts_stay_with_their_location() {
    let Some((mut app, dir)) = nested_repositories("git-location-drafts") else {
        return;
    };
    app.run_action(Action::ShowCommit);
    // 只显示当前仓库时各位置各有一份草稿。
    if app.commit_all_repositories() {
        app.toggle_all_repositories();
    }
    app.git.commit.message.set_text("a 的草稿");
    app.git_switch_repository(1);
    assert_eq!(app.git.commit.message.text(), "");
    app.git.commit.message.set_text("b 的草稿");
    app.git_switch_repository(0);
    assert_eq!(app.git.commit.message.text(), "a 的草稿");
    app.git_switch_repository(1);
    assert_eq!(app.git.commit.message.text(), "b 的草稿");
    // 显示全部仓库时各仓库一起提交，共用一条提交信息：换仓库时仍然留着。
    app.toggle_all_repositories();
    app.git_switch_repository(0);
    assert_eq!(app.git.commit.message.text(), "b 的草稿");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 切换仓库再切换回来时，储藏在后台读取完成之前已经列出，底部各组的展开状态不变。
#[test]
fn switching_back_shows_the_kept_stashes_and_fold_states_at_once() {
    let Some((mut app, dir)) = nested_repositories("git-kept-refs") else {
        return;
    };
    let a = dir.join("a");
    git_in(&a, &["add", "-A"]);
    git_in(&a, &["commit", "-q", "-m", "base"]);
    std::fs::write(a.join("src/main.rs"), "fn changed() {}\n").unwrap();
    git_in(&a, &["stash", "-q"]);
    app.run_action(Action::ShowCommit);
    app.git_refresh();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.git.stashes.is_empty() && std::time::Instant::now() < deadline {
        app.poll_git();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(app.git.stashes.len(), 1);
    app.git.commit.stashes.open = true;
    app.git.commit.worktrees.open = false;
    app.git.commit.quiet_open = Some(true);

    app.git_switch_repository(1);
    assert!(app.git.stashes.is_empty());
    assert!(app.git.commit.stashes.open && !app.git.commit.worktrees.open);
    assert_eq!(app.git.commit.quiet_open, Some(true));

    // 不等后台读取：储藏已经列出。
    app.git_switch_repository(0);
    assert_eq!(app.git.stashes.len(), 1);
    assert!(app.git.commit.stashes.open);

    std::fs::remove_dir_all(&dir).unwrap();
}
