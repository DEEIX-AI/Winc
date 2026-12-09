//! 提交视图的测试：改动列表、勾选、提交、菜单、提交信息、滚动与固定行、折叠、长文件名。

use super::*;

use crate::app::SyncState;

mod actions;
mod checks;
mod compose;
mod generate;
mod history;
mod names;
mod others;
mod staging;
mod stash;
mod sync;

/// 创建含大量深层新文件（已暂存）的仓库：`assets/pets/a`、`assets/pets/b` 下各 12 张图，
/// 另加 3 个散文件。
fn deep_changes_repo(name: &str) -> Option<PathBuf> {
    let dir = search_folder(name);
    if !make_repo(&dir) {
        return None;
    }
    git_in(&dir, &["add", "-A"]);
    git_in(&dir, &["commit", "-q", "-m", "all"]);
    for sub in ["a", "b"] {
        let folder = dir.join("assets/pets").join(sub);
        std::fs::create_dir_all(&folder).unwrap();
        for i in 0..12 {
            std::fs::write(folder.join(format!("{i}.png")), "x").unwrap();
        }
    }
    for f in ["arm_L.png", "arm_R.png", "bg.png"] {
        std::fs::write(dir.join("assets/pets").join(f), "x").unwrap();
    }
    git_in(&dir, &["add", "-A"]);
    Some(dir)
}

#[test]
fn right_clicking_a_changed_file_offers_diff_open_and_rollback() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};

    let Some((mut app, root)) = git_app("git-commit-menu", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    // `make_repo` 修改过 `src/main.rs`：右键该文件所在的行。
    let main = root.join("src/main.rs");
    let index = app
        .git
        .status
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .position(|e| e.path == main)
        .unwrap();
    let row = app
        .hits
        .commit
        .iter()
        .find(|(_, t)| *t == CommitTarget::File(index))
        .unwrap()
        .0;
    right_click(&mut app, (row.x + 120.0, row.y + row.h / 2.0));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| m.target.clone()),
        Some(MenuTarget::CommitFile(main.clone()))
    );
    assert_eq!(app.git.commit.selected.as_deref(), Some(main.as_path()));
    let commands: Vec<MenuCommand> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert_eq!(
        commands,
        [
            MenuCommand::GitShowDiff,
            MenuCommand::GitOpenFile,
            MenuCommand::GitRollbackFile,
            MenuCommand::GitStashFiles,
            MenuCommand::RevealInTree,
            MenuCommand::Reveal,
            MenuCommand::CopyPath,
            MenuCommand::CopyRelativePath,
            MenuCommand::CopyFileName,
        ]
    );
    app.run_menu_command(MenuCommand::CopyFileName);
    assert_eq!(app.clipboard.copied.as_deref(), Some("main.rs"));

    // 「回滚」只作用于该文件（没有窗口时不弹确认框）。
    let before = std::fs::read_to_string(&main).unwrap();
    right_click(&mut app, (row.x + 120.0, row.y + row.h / 2.0));
    app.run_menu_command(MenuCommand::GitRollbackFile);
    for _ in 0..200 {
        app.poll_commit();
        if std::fs::read_to_string(&main).unwrap() != before {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_ne!(std::fs::read_to_string(&main).unwrap(), before);
    let _ = std::fs::remove_dir_all(&root);
}

/// 截图：提交视图，深浅两套配色。
#[test]
#[ignore]
fn shoot_commit_view() {
    for dark in [false, true] {
        let dir = search_folder(if dark { "commit-dark" } else { "commit-light" });
        if !long_repo(&dir) {
            return;
        }
        std::fs::write(dir.join("src/config.rs"), "pub struct Config;\n").unwrap();
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("docs/notes.md"), "# notes\n").unwrap();
        std::fs::create_dir_all(dir.join("src/core/model")).unwrap();
        std::fs::write(dir.join("src/core/model/user.rs"), "pub struct User;\n").unwrap();
        std::fs::write(dir.join("src/core/model/order.rs"), "pub struct Order;\n").unwrap();
        let mut app = app_with(&dir, dark);
        app.settings_toggle(Setting::GitModule);
        app.run_action(Action::ShowCommit);
        app.edit_field(|f| f.insert("修复配置读取\n\n启动时配置文件不存在不再错误，改用默认值。"));
        // 选中 `src/main.rs`：列表中高亮，右侧预览该文件的差异。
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
        app.focus = Focus::CommitMessage;
        // 鼠标停在标题行的「Git 日志」按钮上，提示已显示。
        let log = app.commit_parts().tools[0].0;
        app.on_mouse_move(log.x + 4.0, log.y + 4.0);
        app.overlays.tooltip.since = Some(
            std::time::Instant::now()
                - crate::theme::TOOLTIP_DELAY
                - crate::app::animation::TOOLTIP_FADE,
        );
        shoot(&mut app, if dark { "commit-dark" } else { "commit-light" });
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn clicks_on_rows_drawn_before_a_refresh_are_ignored() {
    let Some((mut app, root)) = git_app("git-stale-click", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let before = app
        .git
        .commit
        .checked(&app.git.status.as_ref().unwrap().entries[0]);
    // 状态在绘制以后刷新过：按上一帧记下的行号点，不处理。
    git_in(&root, &["add", "src/new.rs"]);
    app.git_refresh();
    app.press_commit(CommitTarget::Check(0));
    assert_eq!(
        app.git
            .commit
            .checked(&app.git.status.as_ref().unwrap().entries[0]),
        before
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 所有视图共用一个侧栏宽度：切换不变，用真实的鼠标事件拖动分隔条，新窗口、下次启动也沿用。
#[test]
fn the_sidebar_keeps_one_width_across_views() {
    use crate::theme::DEFAULT_PANEL_WIDTH;

    let Some((mut app, root)) = git_app("git-commit-width", false) else {
        return;
    };
    paint(&mut app);
    assert_eq!(app.panels.sidebar.width, DEFAULT_PANEL_WIDTH);
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    assert_eq!(app.panels.sidebar.width, DEFAULT_PANEL_WIDTH);

    // 提交视图里按住分隔条拖动：列表、提交信息框旁边都能拖。
    let drag = |app: &mut App, y: f32, by: f32| {
        let x = app.layout.splitter.x + 1.0;
        app.on_mouse_move(x, y);
        assert_eq!(app.pointer.hover, Hover::Splitter);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(x + by, y);
        app.on_mouse_up(MouseButton::Left);
        paint(app);
    };
    let message = app.commit_parts().message;
    drag(&mut app, message.y + 4.0, 40.0);
    let dragged = DEFAULT_PANEL_WIDTH + 40.0;
    assert_eq!(app.panels.sidebar.width, dragged);
    assert_eq!(app.state.panel_width, Some(dragged));

    // 切到文件树、搜索还是这个宽度。
    app.show_files();
    assert_eq!(app.panels.sidebar.width, dragged);
    app.set_sidebar_view(SidebarView::Search);
    assert_eq!(app.panels.sidebar.width, dragged);

    // 文件树里拖动，切回提交视图也是拖过的宽度。
    app.show_files();
    paint(&mut app);
    drag(&mut app, 400.0, -20.0);
    let dragged = dragged - 20.0;
    assert_eq!(app.state.panel_width, Some(dragged));
    app.run_action(Action::ShowCommit);
    assert_eq!(app.panels.sidebar.width, dragged);

    // 记下的宽度比这个窗口放得下的大：从看到的宽度开始拖，一动就有反应。
    app.panels.sidebar.width = 5000.0;
    paint(&mut app);
    let shown = app.layout.window.w - 320.0;
    drag(&mut app, 400.0, -20.0);
    assert_eq!(app.panels.sidebar.width, shown - 20.0);

    // 新窗口、下次启动从状态恢复，太窄的值抬到最小宽度。
    app.state.panel_width = Some(10.0);
    app.restore_panel_width();
    assert_eq!(app.panels.sidebar.width, crate::theme::MIN_PANEL_WIDTH);

    let _ = std::fs::remove_dir_all(&root);
}

/// 回归：滚动到长列表下方后提交，剩下的改动比滚动位置少，列表不能一片空白。
#[test]
fn a_shorter_list_is_visible_after_scrolling_far_down() {
    let Some(dir) = deep_changes_repo("git-commit-shrink") else {
        return;
    };
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.show_commit();
    paint(&mut app);
    let max = app.commit_max_scroll();
    assert!(max > 0.0, "样本需要超出列表高度");
    app.git.commit.scroll = max;
    paint(&mut app);

    // 只留下一个改动：其余的全部提交到仓库。
    let keep = dir.join("kept-change.txt");
    git_in(&dir, &["add", "--all"]);
    git_in(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "all",
        ],
    );
    std::fs::write(&keep, "x").unwrap();
    app.git_refresh();
    paint(&mut app);

    assert!(app.git.commit.scroll <= app.commit_max_scroll());
    assert_eq!(app.git.commit.scroll, 0.0);
    assert!(
        (app.hits.commit.iter()).any(|(_, target)| matches!(target, CommitTarget::File(_))),
        "列表应当画出剩下的改动"
    );
}

/// 名字放不下的行写全名时，行尾的按钮移到名字之后，照样能点。
#[test]
fn row_buttons_follow_a_full_file_name() {
    let Some((mut app, root)) = git_app("git-commit-long-name", false) else {
        return;
    };
    std::fs::write(
        root.join("src/a_very_long_module_name_that_never_fits_the_sidebar.rs"),
        "x",
    )
    .unwrap();
    app.run_action(Action::ShowCommit);
    app.git_refresh();
    paint(&mut app);
    let list = app.commit_parts().list;
    let long = (app.git.status.as_ref().unwrap().entries.iter())
        .position(|e| e.path.to_string_lossy().contains("never_fits"))
        .unwrap();
    let find = |app: &App, wanted: CommitTarget| {
        let hits = app.hits.commit.iter();
        hits.filter(|(_, t)| *t == wanted).map(|&(r, _)| r).next()
    };
    let row = find(&app, CommitTarget::File(long)).unwrap();
    app.on_mouse_move(row.x + 80.0, row.y + row.h / 2.0);
    paint(&mut app);
    paint(&mut app);
    shoot_if_asked(&mut app, "commit-long-name");
    let revert = find(&app, CommitTarget::RevertFile(long)).expect("按钮仍在");
    assert!(revert.x > list.right(), "{revert:?} {list:?}");
    app.on_mouse_move(revert.x + 4.0, revert.y + 4.0);
    paint(&mut app);
    assert_eq!(
        app.pointer.hover,
        Hover::Commit(CommitTarget::RevertFile(long))
    );

    // 改用提示框时不展开：按钮留在行尾，完整路径记为提示。
    app.config.ui_expand_long_names = Some(false);
    app.on_mouse_move(row.x + 80.0, row.y + row.h / 2.0);
    paint(&mut app);
    paint(&mut app);
    let revert = find(&app, CommitTarget::RevertFile(long)).expect("按钮仍在");
    assert!(revert.right() <= list.right(), "{revert:?} {list:?}");
    let tip = app.hits.name_tip.as_ref().map(|(_, text)| text.as_str());
    assert_eq!(
        tip,
        Some("src/a_very_long_module_name_that_never_fits_the_sidebar.rs")
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 组展开、收起的动画中后台刷新使改动变少：动画记录的行作废，按新的列表绘制，不越界（#1346）。
#[test]
fn a_refresh_during_a_fold_drops_the_outdated_rows() {
    use crate::app::animation::{Clock, TREE_ANIMATION};
    use crate::app::git::commit::CommitMotion;

    let Some((mut app, root)) = git_app("git-commit-fold-refresh", false) else {
        return;
    };
    let extra = ["f1.txt", "f2.txt", "f3.txt"].map(|name| root.join(name));
    for path in &extra {
        std::fs::write(path, "x\n").unwrap();
    }
    app.set_sidebar_view(SidebarView::Commit);
    app.git_refresh();
    paint(&mut app);
    // 测试中没有窗口，动画的时钟直接构造。
    let rows = app.commit_rows();
    app.git.commit.motion = Some(CommitMotion {
        version: app.commit_rows_version(),
        parent: 0,
        count: rows.len() - 1,
        expanding: true,
        clock: Clock::stopped(TREE_ANIMATION, TREE_ANIMATION / 2),
        rows,
    });
    for path in &extra {
        std::fs::remove_file(path).unwrap();
    }
    app.git_refresh();
    paint(&mut app);
    assert!(app.git.commit.motion.is_none());
}

/// 提交信息模板填入空的信息框而不算作已填写，模板的注释行不进提交，合并信息优先于模板。
#[test]
fn the_commit_template_fills_the_message_without_counting_as_one() {
    let Some((mut app, root)) = git_app("git-commit-template", false) else {
        return;
    };
    std::fs::write(root.join(".git/template"), "# 说明改动原因\ntype: \n").unwrap();
    git_in(&root, &["config", "commit.template", ".git/template"]);
    app.git_refresh();
    git_wait(&mut app, |app| !app.git.commit.message.text().is_empty());
    assert!(app.git.commit.message_unwritten());
    app.git.commit.message.set_text("# 说明改动原因\n#42 fix\n");
    assert_eq!(app.git.commit.commit_message(), "#42 fix");

    app.git.commit.message.set_text("# 说明改动原因\ntype: \n");
    let head = std::process::Command::new(git_program())
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    std::fs::write(root.join(".git/MERGE_HEAD"), head.stdout).unwrap();
    std::fs::write(root.join(".git/MERGE_MSG"), "Merge branch 'x'\n").unwrap();
    app.git_refresh();
    git_wait(&mut app, |app| {
        app.git.commit.message.text().starts_with("Merge")
    });
    let _ = std::fs::remove_dir_all(&root);
}
