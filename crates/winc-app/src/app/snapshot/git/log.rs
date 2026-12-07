//! Git 日志标签的测试：提交图、长说明的悬停、筛选、提交菜单、比较、标签与点选提交图。

use super::*;

mod menu;

/// 在列表中无法完整显示的长说明，用于检查截短与悬停提示。
const LONG_SUBJECT: &str = "重构：把登录、注册、找回密码三处各写一遍的表单校验收拢到一个模块里，错误提示统一走本地化表，顺带删掉早就不用的旧接口和它们的测试";

/// 在 `history_repo` 上追加一次使用 [`LONG_SUBJECT`] 的提交，返回打开日志后该提交所在的行。
fn long_subject_row(app: &mut App, root: &Path) -> usize {
    git_in(
        root,
        &[
            "-c",
            "user.name=张伟",
            "-c",
            "user.email=zhang@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            LONG_SUBJECT,
        ],
    );
    app.git_refresh();
    app.run_action(Action::GitShowLog);
    paint(app);
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    view.commits
        .iter()
        .position(|c| c.subject == LONG_SUBJECT)
        .unwrap()
}

/// 将鼠标移到日志列表第 `row` 行的说明上，并重新绘制一帧。
fn hover_log_row(app: &mut App, row: usize) {
    let (rect, _) = *app
        .hits
        .log
        .iter()
        .find(|(_, t)| *t == crate::app::git::log::LogTarget::Row(row))
        .unwrap();
    app.on_mouse_move(rect.x + 200.0, rect.y + rect.h / 2.0);
    paint(app);
}

#[test]
fn log_lists_commits_with_their_graph_and_opens_a_files_diff() {
    use crate::app::git::log::LogTarget;
    use crate::app::git::log::tests::LOG_TITLE;

    let Some((mut app, root)) = history_app("git-log", 10, false) else {
        return;
    };
    assert!(show_all_log(&mut app));
    paint(&mut app);
    let view = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .log
            .as_deref()
            .map(|v| (v.commits.len(), v.graph.len(), v.selected, v.complete))
    };
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.title.as_deref(), Some(LOG_TITLE));
    // `history_repo` 的 7 次提交、1 次合并，加上创建仓库时的第一次提交，共 9 次。
    let (count, graph, selected, complete) = view(&app).unwrap();
    assert_eq!((count, graph), (9, 9));
    assert!(complete);
    // 打开时选中 `HEAD`（`main` 上最新的一次：「启动日志写到文件里」），`dev` 在其后。
    let log = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(log.commits[selected.unwrap()].subject, "启动日志写到文件里");
    assert_eq!(log.commits[0].subject, "配置：加入调试开关");
    // 合并提交绘制在两条车道上方。
    let merge = log
        .commits
        .iter()
        .position(|c| c.parents.len() == 2)
        .unwrap();
    assert!(log.graph[merge].down.len() >= 2);
    let files = log.details.as_ref().and_then(|d| d.files.clone()).unwrap();
    assert_eq!(files.len(), 1);
    assert!(files[0].path.ends_with("src/main.rs"));

    // ↓ 选中下一个提交；点击文件打开该提交的差异。
    app.log_key(&Key::Named(NamedKey::ArrowDown));
    assert_eq!(view(&app).unwrap().2, Some(selected.unwrap() + 1));
    app.log_key(&Key::Named(NamedKey::ArrowUp));

    // Vim 模式下 `j` `k` `G` `gg` 在日志中移动。
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    app.focus = crate::app::Focus::Editor;
    let vim = |app: &mut App, typed: &str| app.vim_list_key(&Key::Character(typed.into()), typed);
    assert!(vim(&mut app, "j"));
    assert_eq!(view(&app).unwrap().2, Some(selected.unwrap() + 1));
    assert!(vim(&mut app, "G"));
    assert_eq!(view(&app).unwrap().2, Some(count - 1));
    assert!(vim(&mut app, "g") && vim(&mut app, "g"));
    assert_eq!(view(&app).unwrap().2, Some(0));
    app.config.vim_enabled = Some(false);
    app.vim_apply_config();
    app.log_key(&Key::Named(NamedKey::Home));
    for _ in 0..selected.unwrap() {
        app.log_key(&Key::Named(NamedKey::ArrowDown));
    }
    paint(&mut app);
    app.press_log(LogTarget::File(0));
    let doc = app.editor.active().unwrap();
    assert!(doc.title.as_deref().unwrap().starts_with("main.rs · "));
    assert!(doc.diff.is_some());
    let diff_index = app.editor.active.unwrap();
    let title = doc.name().into_owned();

    // ⌘9 回到日志标签，不新开。
    let tabs = app.editor.documents.len();
    assert!(app.run_action(Action::GitShowLog));
    assert_eq!(app.editor.documents.len(), tabs);
    assert!(app.log_active());

    // 差异标签不在前台时，提示仍按差异记录的文件路径显示完整名称（含提交号）和所在目录；
    // 鼠标移出标签后提示消失。
    paint(&mut app);
    let hit = app
        .hits
        .tabs
        .iter()
        .find(|hit| hit.index == diff_index)
        .unwrap()
        .tab;
    app.on_mouse_move(hit.x + 20.0, hit.y + hit.h / 2.0);
    let folder = winc_editor::display_path(&root.join("src"), None);
    assert_eq!(
        crate::view::tests::tooltip(&app),
        Some((hit, format!("{title}\n{folder}")))
    );
    app.on_mouse_move(
        app.layout.editor.x + 20.0,
        app.layout.editor.bottom() - 10.0,
    );
    assert_eq!(crate::view::tests::tooltip(&app), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn stepping_past_the_last_change_opens_the_commits_next_file() {
    use crate::app::git::log::LogTarget;

    let Some((mut app, root)) = history_app("git-log-step", 3, false) else {
        return;
    };
    std::fs::write(root.join("a.txt"), "one\n").unwrap();
    std::fs::write(root.join("b.txt"), "two\n").unwrap();
    git_in(&root, &["add", "a.txt", "b.txt"]);
    git_in(&root, &["commit", "-q", "-m", "两个文件"]);
    app.git_refresh();
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    app.press_log(LogTarget::File(0));
    let title = |app: &App| app.editor.active().unwrap().title.clone().unwrap();
    assert!(title(&app).starts_with("a.txt · "));
    // 每个文件只有一处改动：按 `F7` 跳到该处，再按提示「再按一次」，第三次切换到下一个文件，仍在
    // 同一标签中；在第一个文件中向前跳转时没有上一个文件。
    let tabs = app.editor.documents.len();
    app.run_action(Action::NextDifference);
    app.run_action(Action::NextDifference);
    assert!(title(&app).starts_with("a.txt · "));
    app.run_action(Action::NextDifference);
    assert!(title(&app).starts_with("b.txt · "));
    assert_eq!(app.editor.documents.len(), tabs);
    app.run_action(Action::NextDifference);
    app.run_action(Action::NextDifference);
    assert!(title(&app).starts_with("b.txt · "));
    assert_eq!(app.status.message.as_deref(), Some("已是最后一处更改"));
    app.run_action(Action::PreviousDifference);
    app.run_action(Action::PreviousDifference);
    assert!(title(&app).starts_with("a.txt · "));
    let _ = std::fs::remove_dir_all(&root);
}

/// 回车打开提交时跳过排在前面的二进制文件，打开第一个有差异的文件；全是二进制文件时仍打开排在
/// 最前的那个，提示不显示差异。
#[test]
fn opening_a_commit_skips_binary_files_to_the_first_diff() {
    let Some((mut app, root)) = history_app("git-log-first-diff", 3, false) else {
        return;
    };
    std::fs::write(root.join("a.bin"), [0u8, 1, 2, 3]).unwrap();
    git_in(&root, &["add", "a.bin"]);
    git_in(&root, &["commit", "-q", "-m", "二进制文件"]);
    std::fs::write(root.join("a.bin"), [0u8, 4, 5, 6]).unwrap();
    std::fs::write(root.join("b.txt"), "text\n").unwrap();
    git_in(&root, &["add", "a.bin", "b.txt"]);
    git_in(&root, &["commit", "-q", "-m", "两个文件"]);
    app.git_refresh();
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    let enter = Key::Named(NamedKey::Enter);
    app.log_key(&enter);
    let title = |app: &App| app.editor.active().unwrap().title.clone().unwrap();
    assert!(title(&app).starts_with("b.txt · "));

    app.run_action(Action::GitShowLog);
    app.log_key(&Key::Named(NamedKey::ArrowDown));
    app.log_key(&enter);
    assert!(app.log_active());
    assert!(
        app.status
            .message
            .as_deref()
            .is_some_and(|m| m.contains("a.bin"))
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 点击当前差异中 `target` 的位置（按上一帧画出的位置找）。
fn click_diff(app: &mut App, target: crate::app::DiffTarget) {
    paint(app);
    let rect = (app.hits.diff.iter())
        .find(|(_, t)| *t == target)
        .unwrap()
        .0;
    click(app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    app.poll_log();
    paint(app);
}

/// 从日志打开的差异：侧栏仍是工作区的改动；差异上方写明提交，左侧文件栏只列出这个提交改动的
/// 文件，点击在同一个标签里切换；日志改选其他提交后仍对应原提交；「返回日志」和 Esc 回到日志，
/// 关掉差异标签后文件列表作废。日志详情标出差异标签正在显示的文件，随之切换，关掉标签后不再标出。
#[test]
fn a_history_diff_lists_its_files_beside_the_diff_and_keeps_the_sidebar() {
    use crate::app::DiffTarget;
    use crate::app::git::log::LogTarget;
    use crate::layout::SidebarView;

    let Some((mut app, root)) = git_app("git-log-file-panel", false) else {
        return;
    };
    std::fs::create_dir_all(root.join("src/nested")).unwrap();
    std::fs::write(root.join("src/nested/one.txt"), "first\n").unwrap();
    std::fs::write(root.join("src/two.txt"), "second\n").unwrap();
    git_in(&root, &["add", "src/nested/one.txt", "src/two.txt"]);
    git_in(&root, &["commit", "-q", "-m", "Add nested files"]);
    std::fs::write(root.join("untracked.txt"), "working tree only\n").unwrap();
    app.git_refresh();
    show_all_log(&mut app);
    let log_index = app.editor.active.unwrap();
    let row = app.log_view().unwrap().selected.unwrap();
    let shown = |app: &App| {
        let log = app.editor.documents[log_index].log.as_deref();
        app.log_details_shown_file(log.unwrap())
    };
    app.set_sidebar_view(SidebarView::Commit);
    app.press_log(LogTarget::File(0));
    app.poll_log();
    paint(&mut app);

    // 侧栏没换：仍是提交视图里工作区的改动（未跟踪的文件在其中）。
    assert_eq!(app.panels.sidebar.view, SidebarView::Commit);
    assert!(app.commit_shown());
    let entries = app.git.status.as_ref().unwrap().entries.iter();
    assert!(
        entries
            .map(|e| &e.path)
            .any(|p| p.ends_with("untracked.txt"))
    );
    // 差异上方写明提交；两个文件，文件栏默认展开。
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    let banner = view.banner.as_ref().unwrap();
    assert_eq!(banner.subject, "Add nested files");
    assert!(view.panel > 0.0);
    let title = |app: &App| app.editor.active().unwrap().title.clone().unwrap();
    assert!(title(&app).starts_with("one.txt · "));

    let (diff_index, doc, tabs) = (
        app.editor.active.unwrap(),
        app.editor.active().unwrap().id,
        app.editor.documents.len(),
    );
    assert_eq!(shown(&app), Some(0));
    click_diff(&mut app, DiffTarget::File(1));
    assert!(title(&app).starts_with("two.txt · "));
    assert_eq!(app.editor.active().unwrap().id, doc);
    assert_eq!(app.editor.documents.len(), tabs);
    assert_eq!(shown(&app), Some(1));

    // 日志标签改选另一个提交后，差异的文件栏仍是原提交的文件。
    app.activate_tab(log_index);
    app.select_log_row(1);
    assert_eq!(shown(&app), None);
    app.activate_tab(diff_index);
    click_diff(&mut app, DiffTarget::File(0));
    assert!(title(&app).starts_with("one.txt · "));

    // 「返回日志」和 Esc 都回到日志。
    click_diff(&mut app, DiffTarget::BannerBack);
    assert!(app.log_active());
    app.activate_tab(diff_index);
    app.diff_key(&Key::Named(NamedKey::Escape), false);
    assert!(app.log_active());

    // 关掉差异标签后文件列表作废，日志详情也不再标出。
    app.activate_tab(log_index);
    app.select_log_row(row);
    assert_eq!(shown(&app), Some(0));
    app.close_tab(diff_index);
    assert!(app.next_log_file(true).is_none() && app.next_log_file(false).is_none());
    assert_eq!(shown(&app), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// 截图：日志标签，浅色、深色各一张（`log-light`、`log-dark`）。
#[test]
#[ignore]
fn shoot_git_log() {
    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let Some((mut app, root)) = history_app(&format!("git-log-shot-{theme}"), 40, dark) else {
            return;
        };
        app.run_action(Action::GitShowLog);
        paint(&mut app);
        // 选中带说明正文的提交。
        let row = app
            .editor
            .active()
            .unwrap()
            .log
            .as_deref()
            .unwrap()
            .commits
            .iter()
            .position(|c| c.subject.starts_with("登录：失败"))
            .unwrap();
        app.select_log_row(row);
        shoot(&mut app, &format!("log-{theme}"));

        // 在详情中选中正文的一段（可以选中并复制）。
        paint(&mut app);
        let body = app.git.log.runs[1].clone();
        let point = |ch| crate::app::git::log::TextPoint { run: 1, ch };
        app.git.log.text_sel = Some((point(2), point(body.edges.len() - 3)));
        shoot(&mut app, &format!("log-select-{theme}"));
        app.git.log.text_sel = None;

        // ⌘ 点击另一个提交：比较两者。
        let newer = app
            .editor
            .active()
            .unwrap()
            .log
            .as_deref()
            .unwrap()
            .commits
            .iter()
            .position(|c| c.subject == "启动日志写到文件里")
            .unwrap();
        app.pointer.modifiers = command_modifiers();
        app.press_log(crate::app::git::log::LogTarget::Row(newer));
        app.pointer.modifiers = ModifiersState::empty();
        shoot(&mut app, &format!("log-compare-{theme}"));
        app.clear_log_compare();

        // 按说明筛选「登录」，再按作者筛选：不绘制提交图，下拉框使用淡强调色背景，
        // 末尾是「清除筛选」。
        app.press_log(crate::app::git::log::LogTarget::Search);
        app.edit_field(|f| f.insert("登录"));
        app.change_log_query(|q| q.authors = vec!["Alice Chen".into()]);
        app.select_log_row(0);
        shoot(&mut app, &format!("log-filter-{theme}"));

        // 筛选结果为空：不绘制详情一栏，提示在整个标签中居中。
        app.change_log_query(|q| q.text = "没有这样的说明".into());
        shoot(&mut app, &format!("log-empty-{theme}"));
        app.change_log_query(|q| q.text = "登录".into());

        // 工作区有改动时，最上方增加一行「未提交的更改」，并在 `HEAD` 的车道上绘制空心圆。
        app.git.log.filter.set_text("");
        app.change_log_query(|q| {
            q.text.clear();
            q.authors.clear();
        });
        std::fs::write(root.join("README.md"), "changed\n").unwrap();
        app.git_refresh();
        shoot(&mut app, &format!("log-uncommitted-{theme}"));

        // 文件历史。
        app.focus = Focus::Editor;
        app.git_file_history(&root.join("src/main.rs"));
        paint(&mut app);
        shoot(&mut app, &format!("log-history-{theme}"));
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// 截图：提交图、悬停时展开的长说明、拖宽的详情（`log-graph-light`、`log-graph-dark`）。
#[test]
#[ignore]
fn shoot_log_graph() {
    use crate::app::git::log::LogTarget;

    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let Some((mut app, root)) = history_app(&format!("git-log-graph-{theme}"), 40, dark) else {
            return;
        };
        let long = long_subject_row(&mut app, &root);
        hover_log_row(&mut app, long);
        app.overlays.tooltip.since = Some(
            std::time::Instant::now()
                - crate::theme::TOOLTIP_DELAY
                - crate::app::animation::TOOLTIP_FADE,
        );
        shoot(&mut app, &format!("log-graph-{theme}"));
        app.overlays.tooltip.since = None;

        // 指针位于合并提交分出的那段线上：这条线高亮并显示手形指针，提示点击后跳转到的提交。
        let (merge, line) = {
            let v = app.editor.active().unwrap().log.as_deref().unwrap();
            let merge = v.commits.iter().position(|c| c.parents.len() == 2).unwrap();
            let tip = v
                .commits
                .iter()
                .position(|c| c.subject == "登录：失败三次后锁定")
                .unwrap();
            (merge, v.graph[tip].line)
        };
        let (rect, _) = *app
            .hits
            .log
            .iter()
            .find(|(_, t)| *t == LogTarget::Line(merge, line))
            .unwrap();
        app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        paint(&mut app);
        app.overlays.tooltip.since = Some(
            std::time::Instant::now()
                - crate::theme::TOOLTIP_DELAY
                - crate::app::animation::TOOLTIP_FADE,
        );
        shoot(&mut app, &format!("log-line-{theme}"));
        app.overlays.tooltip.since = None;
        app.set_hover(Hover::Log(LogTarget::Divider));
        app.git.log.details_w = Some(460.0);
        shoot(&mut app, &format!("log-divider-{theme}"));
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn log_filters_by_text_branch_and_author_and_shows_a_files_history() {
    use crate::app::git::branch::picker::BranchRow;
    use crate::app::git::log::LogTarget;
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};

    let Some((mut app, root)) = history_app("git-log-filter", 10, false) else {
        return;
    };
    git_in(
        &root,
        &[
            "update-ref",
            "refs/remotes/origin/feature/login",
            "feature/login",
        ],
    );
    app.git_refresh();
    show_all_log(&mut app);
    paint(&mut app);
    let subjects = |app: &App| -> Vec<String> {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        view.commits.iter().map(|c| c.subject.clone()).collect()
    };
    assert_eq!(subjects(&app).len(), 9);

    // ⌘F 到筛选输入框（不打开编辑区的查找条）。
    assert!(app.run_action(Action::Find));
    assert_eq!(app.focus, Focus::LogFilter);
    assert_eq!(app.layout.search.h, 0.0);

    // 按说明筛选：只剩两次「登录」，不绘制提交图。
    app.press_log(LogTarget::Search);
    assert_eq!(app.focus, Focus::LogFilter);
    app.edit_field(|f| f.insert("登录"));
    assert_eq!(
        subjects(&app),
        ["登录：失败三次后锁定", "登录：账号密码表单"]
    );
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    assert!(view.query.graphless());
    app.edit_field(|f| {
        f.set_text("");
        true
    });
    assert_eq!(subjects(&app).len(), 9);

    // 按分支名搜索本地和远程分支。选择后只修改日志，工作树留在 main。
    paint(&mut app);
    let (button, _) = *app
        .hits
        .log
        .iter()
        .find(|(_, target)| *target == LogTarget::Branch)
        .unwrap();
    click(&mut app, (button.x + 5.0, button.y + button.h / 2.0));
    assert_eq!(app.focus, Focus::Picker);
    app.edit_field(|f| f.insert("no-such-branch"));
    assert!(app.overlays.picker.hits.is_empty());
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert_eq!(app.log_branch_filter(), None);
    app.edit_field(|f| {
        f.set_text("LOGIN");
        true
    });
    // 与分支选择器同样分组：本地、远程各一组，搜索时目录都展开；筛选不新建分支。
    let rows = app.overlays.picker.branch_rows.clone().unwrap();
    let at = |name: &str| {
        rows.iter().position(|r| {
            matches!(r, BranchRow::Branch { index, .. } if app.git.branches[*index].name == name)
        })
    };
    assert!(at("feature/login").is_some());
    assert!(matches!(rows[0], BranchRow::Locals { recent: false, .. }));
    assert!(
        rows.iter()
            .any(|r| matches!(r, BranchRow::Remotes { open: true, .. }))
    );
    assert!(!rows.iter().any(|r| matches!(r, BranchRow::Create(_))));
    app.overlays.picker.selected = at("origin/feature/login").unwrap();
    paint(&mut app);
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(app.log_branch_filter(), Some("origin/feature/login"));
    assert!(
        app.git
            .branches
            .iter()
            .any(|b| b.current && b.name == "main")
    );

    // 点击搜索结果也能选回本地分支；分支筛选后仍然绘制提交图。
    paint(&mut app);
    app.press_log(LogTarget::Branch);
    app.edit_field(|f| f.insert("feature/login"));
    paint(&mut app);
    let parts = crate::app::workspace::picker::picker_parts(&app, app.layout.picker);
    let row = parts.row(app.overlays.picker.selected, app.overlays.picker.scroll);
    click(&mut app, (row.x + 40.0, row.y + row.h / 2.0));
    assert_eq!(app.log_branch_filter(), Some("feature/login"));
    assert_eq!(subjects(&app).len(), 5);
    assert!(
        !app.editor
            .active()
            .unwrap()
            .log
            .as_deref()
            .unwrap()
            .query
            .graphless()
    );

    // 再按作者筛选（经作者菜单）：feature/login 上 Alice 的提交。
    paint(&mut app);
    app.press_log(LogTarget::Author);
    let alice = app
        .git
        .log
        .authors
        .iter()
        .position(|a| a == "Alice Chen")
        .unwrap();
    app.open_context_menu(MenuTarget::LogAuthor, (0.0, 0.0));
    app.run_menu_command(MenuCommand::LogAuthor(alice + 1));
    assert_eq!(subjects(&app), ["登录：失败三次后锁定", "启动时先加载配置"]);

    // 清除筛选：回到全部。
    app.press_log(LogTarget::ClearFilters);
    assert_eq!(subjects(&app).len(), 9);

    // 文件历史：只列出修改过 `src/login.rs` 的提交，该文件排在详情文件列表的最前面，
    // 回车打开其差异。
    app.git_file_history(&root.join("src/login.rs"));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.title.as_deref(), Some("login.rs · 历史"));
    assert_eq!(
        subjects(&app),
        ["登录：失败三次后锁定", "登录：账号密码表单"]
    );
    app.log_key(&Key::Named(NamedKey::Enter));
    let doc = app.editor.active().unwrap();
    assert!(doc.title.as_deref().unwrap().starts_with("login.rs · "));
    assert!(doc.diff.is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_tag_can_be_created_on_a_commit_from_the_log() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    let Some((mut app, root)) = history_app("git-log-tag", 40, false) else {
        return;
    };
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    let oid = app.editor.active().unwrap().log.as_deref().unwrap().commits[2]
        .oid
        .clone();
    // 右键菜单里有「新建标签…」和「复制短提交号」。
    use crate::app::input::context_menu::{CommitActions, log_commit_menu};
    let actions = CommitActions {
        enabled: true,
        undo: false,
        push: false,
        on_head: None,
        child: false,
        parent: true,
        changes: true,
        in_log: true,
        web: false,
    };
    let menu = log_commit_menu(actions, "main", Vec::new(), &[]);
    for command in [MenuCommand::LogNewTag, MenuCommand::LogCopyShortOid] {
        assert!(
            menu.contains(&MenuEntry::Item(command, true)),
            "{command:?}"
        );
    }
    app.run_log_commit_command(MenuCommand::LogCopyShortOid, &oid, true);
    assert_eq!(app.clipboard.copied.as_deref(), Some(&oid[..7]));

    // 输入标签名后回车：标签创建在该提交上。
    app.run_log_commit_command(MenuCommand::LogNewTag, &oid, true);
    assert_eq!(app.focus, Focus::Prompt);
    paint(&mut app);
    app.edit_field(|f| f.insert("v9 .0"));
    assert_eq!(app.bars.goto_input.as_ref().unwrap().text(), "v9.0");
    app.submit_prompt();
    let out = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-list", "-n", "1", "v9.0"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), oid);
    // 打开着的日志随之重新读取：该提交上出现这个标签。
    let mut logs = app.editor.documents.iter().filter_map(|d| d.log.as_deref());
    let commit = logs.next().unwrap().commits.iter().find(|c| c.oid == oid);
    let refs = &commit.unwrap().refs;
    assert!(
        refs.contains(&winc_editor::git::Ref::Tag("v9.0".into())),
        "{refs:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn log_rows_left_behind_do_not_swallow_editor_clicks() {
    use crate::app::git::log::LogTarget;

    let dir = sample_folder("log-stale-hits");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    // 日志标签绘制过的提交行：切换到代码标签后不再绘制日志，这些位置不再识别为提交。
    let text = app.layout.text;
    app.hits.log.push((text, LogTarget::Row(0)));
    paint(&mut app);
    let (x, y) = (text.x + 40.0, text.y + 5.0);
    assert_ne!(app.hover_at(x, y), Hover::Log(LogTarget::Row(0)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_open_log_follows_new_commits_and_moved_remote_branches() {
    use winc_editor::git::Ref;

    let Some((mut app, root)) = history_app("git-log-follow", 10, false) else {
        return;
    };
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    let first = |app: &App| {
        let log = app.editor.active().unwrap().log.as_deref().unwrap();
        log.commits.first().cloned().unwrap()
    };

    // 新打开的日志只显示当前分支：仅在 `dev` 上领先的提交不在列表中，最上方是 `main` 上最新的
    // 提交。
    let log = app.editor.active().unwrap().log.as_deref().unwrap();
    assert_eq!(log.query.branches, ["main"]);
    assert_eq!(first(&app).subject, "启动日志写到文件里");
    assert!(
        log.commits
            .iter()
            .all(|c| c.subject != "配置：加入调试开关")
    );

    // 提交后无需手动刷新，新提交出现在最上方。
    git_in(&root, &["commit", "-q", "--allow-empty", "-m", "新的提交"]);
    app.git_refresh();
    paint(&mut app);
    assert_eq!(first(&app).subject, "新的提交");

    // 推送只移动远程分支、`HEAD` 不变：日志同样重新读取，远程分支标在新提交上。
    git_in(&root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    app.git_refresh();
    paint(&mut app);
    let remote = Ref::Remote("origin/main".into());
    assert!(first(&app).refs.contains(&remote), "{:?}", first(&app).refs);
    let _ = std::fs::remove_dir_all(&root);
}

/// 修改上次提交之后，原来的提交不在日志中：按缩写的提交号转到它时固定在最前面并选中，再
/// `⌘` 单击修改后的提交即可比较两者，固定的提交作为旧的一侧。转到已列出的提交时直接选中；
/// 无法解析时提示原因，格式不对时无法提交。
#[test]
fn going_to_an_amended_away_commit_pins_it_for_comparison() {
    use crate::app::git::log::LogTarget;

    let Some((mut app, root)) = git_app("git-go-to-amended", false) else {
        return;
    };
    let rev = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let file = root.join("src/main.rs");
    std::fs::write(&file, "fn main() { before(); }\n").unwrap();
    git_in(&root, &["add", "src/main.rs"]);
    git_in(&root, &["commit", "-m", "before amend"]);
    let old = rev(&["rev-parse", "HEAD"]);
    std::fs::write(&file, "fn main() { after(); }\n").unwrap();
    git_in(&root, &["commit", "--amend", "-am", "after amend"]);
    let new = rev(&["rev-parse", "HEAD"]);
    let branch = rev(&["rev-parse", "--abbrev-ref", "HEAD"]);

    app.git_refresh();
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    fn log(app: &App) -> &winc_editor::git::log::LogView {
        app.editor.active().unwrap().log.as_deref().unwrap()
    }
    assert!(log(&app).commits.iter().all(|c| c.oid != old));

    let go_to = |app: &mut App, text: &str| {
        app.run_action(Action::GitGoToRevision);
        assert_eq!(app.focus, Focus::Dialog);
        app.edit_field(|f| f.insert(text));
        assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", false));
        paint(app);
    };
    // 以 `-` 开头的文字不能提交。
    app.run_action(Action::GitGoToRevision);
    app.edit_field(|f| f.insert("--all"));
    assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", false));
    assert!(app.overlays.form_dialog.is_some());
    app.close_form_dialog();

    // 不存在的提交：提示原因，日志不变。
    go_to(&mut app, &"0".repeat(12));
    assert!(app.notices.text().unwrap().contains(&"0".repeat(12)));
    assert_eq!(log(&app).query.pin, None);

    // 修改之前的提交：固定在最前面并选中。
    go_to(&mut app, &old[..10].to_ascii_uppercase());
    let view = log(&app);
    assert_eq!(view.query.pin.as_deref(), Some(old.as_str()));
    assert_eq!(view.commits[0].oid, old);
    assert_eq!(view.selected, Some(0));
    assert!(view.query.filtered());

    // `⌘` 单击修改后的提交：比较两者，旧的在左。
    let row = view.commits.iter().position(|c| c.oid == new).unwrap();
    app.pointer.modifiers = command_modifiers();
    app.press_log(LogTarget::Row(row));
    app.pointer.modifiers = Default::default();
    paint(&mut app);
    let view = log(&app);
    let compare = view.compare.as_ref().unwrap();
    assert_eq!(
        (compare.from.as_str(), compare.to.as_str()),
        (old.as_str(), new.as_str())
    );
    let files = compare.files.as_ref().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, file);

    // 转到分支：分支所指的提交已列出，直接选中，固定的提交保留。
    go_to(&mut app, &branch);
    let view = log(&app);
    assert_eq!(view.commits[view.selected.unwrap()].oid, new);
    assert_eq!(view.query.pin.as_deref(), Some(old.as_str()));

    // 清除筛选时取消固定；之后转到分支不固定。
    app.press_log(LogTarget::ClearFilters);
    paint(&mut app);
    assert_eq!(log(&app).query.pin, None);
    go_to(&mut app, &branch);
    let view = log(&app);
    assert_eq!(view.query.pin, None);
    assert_eq!(view.commits[view.selected.unwrap()].oid, new);
    let _ = std::fs::remove_dir_all(&root);
}

/// 分支比较列出一方自分叉以来的改动，另一方在分叉之后的提交不算在内；可以交换两方，也可以点
/// 名称换一个对象，看哪一方不变。
#[test]
fn branches_are_compared_from_the_fork_point() {
    use crate::app::git::branch::BranchOp;
    use crate::app::git::log::LogTarget;

    let Some((mut app, root)) = git_app("git-compare-branches", false) else {
        return;
    };
    let commit = |name: &str| {
        std::fs::write(root.join(name), name).unwrap();
        git_in(&root, &["add", "."]);
        git_in(&root, &["commit", "-q", "-m", name]);
    };
    commit("base.txt");
    git_in(&root, &["branch", "dev"]);
    git_in(&root, &["switch", "-q", "-c", "feature"]);
    commit("feature.txt");
    git_in(&root, &["switch", "-q", "dev"]);
    commit("dev.txt");
    git_in(&root, &["switch", "-q", "feature"]);
    app.git_refresh();

    let compared = |app: &App| {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        let compare = view.compare.as_ref().expect("在比较分支");
        let sides = compare.branches.as_ref().unwrap();
        let files: Vec<_> = (compare.files.iter().flatten())
            .map(|file| file.path.clone())
            .collect();
        (sides.label.clone(), sides.reversed, files)
    };
    let dev = app.git.branches.iter().find(|b| b.name == "dev").unwrap();
    app.run_branch_op(BranchOp::Compare, dev.clone());
    paint(&mut app);
    shoot_if_asked(&mut app, "git-compare-branches");
    let own = vec![root.join("feature.txt")];
    assert_eq!(compared(&app), ("dev".to_owned(), false, own));

    app.press_log(LogTarget::CompareSwap);
    paint(&mut app);
    shoot_if_asked(&mut app, "git-compare-branches-swapped");
    let theirs = vec![root.join("dev.txt")];
    assert_eq!(compared(&app), ("dev".to_owned(), true, theirs));

    app.press_log(LogTarget::CompareTarget);
    app.edit_field(|f| f.insert("main"));
    app.picker_accept();
    paint(&mut app);
    assert_eq!(compared(&app), ("main".to_owned(), true, Vec::new()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn log_compares_with_a_revision_missing_from_the_list() {
    use crate::app::git::log::LogTarget;
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

    let Some((mut app, root)) = git_app("git-compare-revision", false) else {
        return;
    };
    let head = || {
        let output = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let file = root.join("src/main.rs");
    let before = "fn main() { before(); }\n";
    let after = "fn main() { after(); }\n";
    std::fs::write(&file, before).unwrap();
    git_in(&root, &["add", "src/main.rs"]);
    git_in(&root, &["commit", "-m", "before amend"]);
    let old = head();
    std::fs::write(&file, after).unwrap();
    git_in(&root, &["commit", "--amend", "-am", "after amend"]);
    let new = head();
    git_in(&root, &["commit", "--amend", "-m", "amended again"]);
    let tip = head();

    app.git_refresh();
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    fn log(app: &App) -> &winc_editor::git::log::LogView {
        app.editor.active().unwrap().log.as_deref().unwrap()
    }
    assert!(
        log(&app)
            .commits
            .iter()
            .all(|c| c.oid != old && c.oid != new)
    );
    let enter = |app: &mut App| assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", false));
    app.run_action(Action::GitGoToRevision);
    app.edit_field(|f| f.insert(&old[..12]));
    enter(&mut app);
    paint(&mut app);
    assert_eq!(log(&app).query.pin.as_deref(), Some(old.as_str()));

    let open_compare = |app: &mut App| {
        let command = MenuCommand::LogCompareRevision;
        app.open_context_menu(MenuTarget::LogCommit(old.clone()), (0.0, 0.0));
        assert!(
            app.overlays
                .context_menu
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .any(|entry| matches!(entry, MenuEntry::Item(item, true) if *item == command))
        );
        app.run_menu_command(command);
        assert_eq!(app.focus, Focus::Dialog);
    };
    open_compare(&mut app);
    app.edit_field(|f| f.insert(&"0".repeat(12)));
    enter(&mut app);
    // 无法解析的版本：只提示原因，不进入比较。
    paint(&mut app);
    assert!(log(&app).compare.is_none());
    let notice = app.notices.text().unwrap_or_default();
    assert!(notice.contains(&"0".repeat(12)), "{notice}");

    open_compare(&mut app);
    app.edit_field(|f| f.insert(&new[..12]));
    enter(&mut app);
    paint(&mut app);
    let view = log(&app);
    assert_eq!(view.query.pin.as_deref(), Some(old.as_str()));
    assert!(view.commits.iter().all(|c| c.oid != new));
    let compare = view.compare.as_ref().unwrap();
    assert_eq!((&compare.from, &compare.to), (&old, &new));
    let files = compare.files.as_ref().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, file);
    app.press_log(LogTarget::File(0));
    let diff = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert_eq!(diff.old.text, before);
    assert_eq!(diff.new.text, after);
    assert_eq!(head(), tip);

    // 输入的标签是所选提交的祖先：排在旧的一侧，显示标签名，取数据用解析出的提交号。
    git_in(&root, &["tag", "base", "HEAD~1"]);
    git_in(&root, &["checkout", "--quiet", "HEAD~1"]);
    let base = head();
    git_in(&root, &["checkout", "--quiet", "-"]);
    app.run_action(Action::GitShowLog);
    open_compare(&mut app);
    app.edit_field(|f| f.insert("base"));
    enter(&mut app);
    paint(&mut app);
    let compare = log(&app).compare.as_ref().unwrap();
    assert_eq!((&compare.from, &compare.to), (&base, &old));
    assert_eq!(compare.from_name.as_deref(), Some("base"));
    assert_eq!(compare.to_name, None);
    assert_eq!(compare.files.as_ref().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_branch_tree_search_does_not_change_the_log_query() {
    use crate::app::git::branch::picker::BranchRow;
    use crate::app::git::log::LogTarget;

    let Some((mut app, root)) = history_app("git-log-branch-search", 10, false) else {
        return;
    };
    show_all_log(&mut app);
    paint(&mut app);

    let names = |app: &App| -> Vec<String> {
        app.log_branch_rows()
            .into_iter()
            .filter_map(|row| match row {
                BranchRow::Branch { index, .. } => {
                    app.git.branches.get(index).map(|b| b.name.clone())
                }
                BranchRow::Tag(index) => app.git.tags.get(index).cloned(),
                _ => None,
            })
            .collect()
    };
    assert!(names(&app).iter().any(|n| n == "main"));
    let view = app.log_view().unwrap();
    let (query, commits) = (view.query.clone(), view.commits.len());

    // 分支搜索只过滤左侧的树，不改提交列表。
    app.press_log(LogTarget::BranchSearch);
    assert_eq!(app.focus, Focus::LogBranchSearch);
    app.edit_field(|f| f.insert("no-such-ref"));
    assert!(names(&app).is_empty());
    let view = app.log_view().unwrap();
    assert_eq!(view.query, query);
    assert_eq!(view.commits.len(), commits);

    // 「清除筛选」只清提交筛选，不清分支搜索。
    app.change_log_query(|q| q.text = "登录".into());
    app.git.log.filter.set_text("登录");
    paint(&mut app);
    app.press_log(LogTarget::ClearFilters);
    assert!(app.log_view().unwrap().query.text.is_empty());
    assert_eq!(app.git.log.branch_filter.text(), "no-such-ref");
    assert!(names(&app).is_empty());

    // ⌘F 进入提交筛选，不抢走分支搜索的输入框。
    assert!(app.run_action(Action::Find));
    assert_eq!(app.focus, Focus::LogFilter);
    assert_eq!(app.git.log.branch_filter.text(), "no-such-ref");

    // 输入能命中的名字后只留下匹配的分支或标签。
    app.press_log(LogTarget::BranchSearch);
    app.edit_field(|f| {
        f.set_text("main");
        true
    });
    assert_eq!(names(&app), ["main", "origin/main"]);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn log_branch_search_marks_matched_chars() {
    use crate::app::git::branch::picker::BranchRow;
    use crate::app::git::log::LogTarget;

    // 在分支面板里找到完整分支名（或标签名）`name` 对应的行，返回该行搜索命中的字符下标。
    // 找不到时直接 panic：断言里不该用「找不到就当空」来掩盖列表里根本没有这一行。
    fn matched_at(app: &App, name: &str) -> Vec<usize> {
        let rows = app.log_branch_rows();
        let row = rows.iter().find(|row| match row {
            BranchRow::Branch { index, .. } => {
                app.git.branches.get(*index).is_some_and(|b| b.name == name)
            }
            BranchRow::Tag(index) => app.git.tags.get(*index).is_some_and(|t| t == name),
            _ => false,
        });
        let row = row.unwrap_or_else(|| panic!("no row for {name}"));
        app.log_branch_matched(row)
    }

    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let Some((mut app, root)) = history_app(&format!("git-log-branch-marks-{theme}"), 10, dark)
        else {
            return;
        };
        git_in(
            &root,
            &[
                "update-ref",
                "refs/remotes/origin/feature/login",
                "feature/login",
            ],
        );
        app.git_refresh();
        show_all_log(&mut app);
        paint(&mut app);
        // 在分支搜索框里输入 `q` 并重绘一帧，确认绘制不 panic。
        let search = |app: &mut App, q: &str| {
            app.press_log(LogTarget::BranchSearch);
            app.edit_field(|f| {
                f.set_text(q);
                true
            });
            paint(app);
        };

        // 空查询：列表里所有行都不标。
        search(&mut app, "");
        let rows = app.log_branch_rows();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| app.log_branch_matched(r).is_empty()));

        search(&mut app, "login");
        assert_eq!(matched_at(&app, "feature/login"), [0, 1, 2, 3, 4]);
        assert_eq!(matched_at(&app, "origin/feature/login"), [0, 1, 2, 3, 4]);

        // 大小写不敏感。
        search(&mut app, "LOGIN");
        assert_eq!(matched_at(&app, "feature/login"), [0, 1, 2, 3, 4]);
        assert_eq!(matched_at(&app, "origin/feature/login"), [0, 1, 2, 3, 4]);

        // 查询跨过目录：目录里的一部分不算在叶子上。
        search(&mut app, "feature/lo");
        assert_eq!(matched_at(&app, "feature/login"), [0, 1]);
        assert_eq!(matched_at(&app, "origin/feature/login"), [0, 1]);

        search(&mut app, "main");
        assert_eq!(matched_at(&app, "main"), [0, 1, 2, 3]);
        assert_eq!(matched_at(&app, "origin/main"), [0, 1, 2, 3]);

        // 远程 `main` 的完整名先命中 `origin`，但显示的名字优先。
        search(&mut app, "in");
        assert_eq!(matched_at(&app, "main"), [2, 3]);
        assert_eq!(matched_at(&app, "origin/main"), [2, 3]);
        assert_eq!(matched_at(&app, "feature/login"), [3, 4]);
        assert_eq!(matched_at(&app, "origin/feature/login"), [3, 4]);

        // 分散命中：`f` 在目录 `feature` 里，`n` 在叶子里。
        search(&mut app, "fn");
        assert_eq!(matched_at(&app, "feature/login"), [4]);
        assert_eq!(matched_at(&app, "origin/feature/login"), [4]);

        search(&mut app, "v1");
        assert_eq!(matched_at(&app, "v1.0"), [0, 1]);

        // 目录行不标：搜索时目录名也可能含查询，但目录不是搜索结果本身。`feature` 既是目录名又
        // 含查询，此时面板里确有目录行：先确认有，再确认它们都不标。
        search(&mut app, "feature");
        let rows = app.log_branch_rows();
        let folders: Vec<_> = rows
            .iter()
            .filter(|r| matches!(r, BranchRow::Folder { .. }))
            .collect();
        assert!(!folders.is_empty());
        assert!(folders.iter().all(|r| app.log_branch_matched(r).is_empty()));

        // 查询 `in` 并选中 `feature/login`（按它筛选）时留截图：`ma|in`、`log|in` 是部分命中，
        // 截图能看出分段绘制的接缝。
        search(&mut app, "in");
        let rows = app.log_branch_rows();
        let pos = rows
            .iter()
            .position(|r| {
                matches!(r, BranchRow::Branch { index, .. }
                    if app.git.branches.get(*index).is_some_and(|b| b.name == "feature/login"))
            })
            .expect("no row for feature/login");
        app.press_log(LogTarget::BranchRow(pos));
        paint(&mut app);
        shoot_if_asked(&mut app, &format!("log-branch-marks-{theme}"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
