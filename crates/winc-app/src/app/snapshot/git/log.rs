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
        let point = |ch| body.point(ch);
        app.git.log.text_sel = Some((point(2), point(body.edges.len() - 3)));
        shoot(&mut app, &format!("log-select-{theme}"));
        app.git.log.text_sel = None;

        // ⌘ 单击另一个提交：合并查看两者的改动。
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

    // 比较固定的提交与修改后的提交：旧的在左。
    app.compare_log_commits(&[new.clone(), old.clone()]);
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

/// `⌘` 单击逐个选中提交：不相连的几个提交合并查看，各文件按所选提交中最早、最晚改动它的提交
/// 对照；选中的提交相连时按一段处理，只剩一个时回到单选。
#[test]
fn command_clicks_select_commits_one_by_one_and_merge_their_changes() {
    use crate::app::git::log::LogTarget;

    let Some((mut app, root)) = git_app("git-log-picked", false) else {
        return;
    };
    let commits = [
        ("p", "1\n"),
        ("q", "2\n"),
        ("p", "3\n"),
        ("r", "4\n"),
        ("s", "5\n"),
    ];
    for (name, text) in commits {
        let file = format!("{name}.txt");
        std::fs::write(root.join(&file), text).unwrap();
        git_in(&root, &["add", &file]);
        git_in(
            &root,
            &["commit", "-q", "-m", &format!("{file} {}", text.len())],
        );
    }
    app.git_refresh();
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    // 从新到旧：s（加）、r（加）、p（改写那一行）、q（加）、p（加）。
    let click = |app: &mut App, row: usize| {
        app.pointer.modifiers = command_modifiers();
        app.press_log(LogTarget::Row(row));
        app.pointer.modifiers = Default::default();
        paint(app);
    };
    // 选中的各行、一段的首尾、合并的提交数，以及合并后的文件：改动类型都是新加入，只看行数。
    let merged = |app: &App| {
        let view = app.log_view().unwrap();
        let compare = view.compare.as_ref();
        let files = compare.and_then(|c| c.files.as_ref()).into_iter().flatten();
        let files: Vec<_> = files
            .map(|f| (f.path.file_name().unwrap().to_owned(), f.lines))
            .collect();
        (
            view.marked.clone(),
            view.selected_range(),
            compare.and_then(|c| c.commits),
            files,
        )
    };
    let lines = |name: &str, added: usize| {
        (
            std::ffi::OsString::from(format!("{name}.txt")),
            Some((added, 0)),
        )
    };

    // 打开时选中的是最新的一个：再选中不相连的两个。p 被两个提交改动，行数是两个版本之间的
    // 真实差异（空 → 一行，+1），不是两个提交各自行数的相加（+2 −1）。
    click(&mut app, 2);
    click(&mut app, 4);
    assert_eq!(
        merged(&app),
        (
            vec![0, 2, 4],
            None,
            Some(3),
            vec![lines("p", 1), lines("s", 1)]
        )
    );

    // 较旧的两个不相连。
    app.press_log(LogTarget::Row(4));
    click(&mut app, 2);
    assert_eq!(
        merged(&app),
        (vec![2, 4], None, Some(2), vec![lines("p", 1)])
    );
    // 点文件：对照所选提交里最早改动它的提交之前（这里是空），和最晚改动它的提交。
    let newest = app.log_view().unwrap().commits[2].oid.clone();
    app.press_log(LogTarget::File(0));
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.diff.as_ref().unwrap().stats(), (1, 0));
    assert!(doc.title.as_deref().unwrap().ends_with(&newest[..7]));
    app.run_action(Action::GitShowLog);

    click(&mut app, 0);
    assert_eq!(
        merged(&app),
        (
            vec![0, 2, 4],
            None,
            Some(3),
            vec![lines("p", 1), lines("s", 1)]
        )
    );

    // 补上中间的提交：相连了，按一段处理（`Shift` 选中的相同）。
    click(&mut app, 1);
    click(&mut app, 3);
    let files = vec![lines("p", 1), lines("q", 1), lines("r", 1), lines("s", 1)];
    assert_eq!(merged(&app), (Vec::new(), Some((0, 4)), Some(5), files));

    // 取消中间的一个：又不相连了，p 只剩第一次加入的那次。右键菜单作用于选中的各个提交，
    // 压缩不可用。
    click(&mut app, 2);
    let files = vec![lines("p", 1), lines("q", 1), lines("r", 1), lines("s", 1)];
    assert_eq!(merged(&app), (vec![0, 1, 3, 4], None, Some(4), files));
    let oids = [0, 1, 3, 4].map(|i| app.log_view().unwrap().commits[i].oid.clone());
    app.open_context_menu(MenuTarget::LogCommits(oids.to_vec()), (0.0, 0.0));
    assert_eq!(
        menu_commands(&app),
        [
            (MenuCommand::LogCherryPick, false),
            (MenuCommand::LogSquashCommits, false)
        ]
    );
    app.overlays.context_menu = None;

    // 只剩一个时回到单选，最后一个不能取消。
    for row in [0, 1, 3, 4] {
        click(&mut app, row);
    }
    assert_eq!(merged(&app), (Vec::new(), None, None, Vec::new()));
    assert_eq!(app.log_view().unwrap().selected, Some(4));

    // `Esc` 只留下当前的提交；方向键移到相邻的提交，也只选中它。
    click(&mut app, 0);
    assert_eq!(app.log_view().unwrap().marked, [0, 4]);
    app.log_key(&Key::Named(NamedKey::Escape));
    assert_eq!(merged(&app), (Vec::new(), None, None, Vec::new()));
    assert_eq!(app.log_view().unwrap().selected, Some(0));
    click(&mut app, 3);
    app.log_key(&Key::Named(NamedKey::ArrowDown));
    assert_eq!(merged(&app), (Vec::new(), None, None, Vec::new()));
    assert_eq!(app.log_view().unwrap().selected, Some(4));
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

/// 日志里选中别的分支上的几个提交，一起拣选到当前分支，按从旧到新的顺序应用；合并提交和已经在
/// 当前分支上的提交不能一起拣选。
#[test]
fn several_selected_commits_are_cherry_picked_together() {
    let Some((mut app, root)) = git_app("git-log-cherry-pick-many", false) else {
        return;
    };
    let main = app.current_branch_label();
    git_in(&root, &["switch", "-q", "-c", "side"]);
    for name in ["one", "two"] {
        std::fs::write(root.join(format!("{name}.txt")), name).unwrap();
        git_in(&root, &["add", "."]);
        git_in(&root, &["commit", "-q", "-m", name]);
    }
    git_in(&root, &["switch", "-q", &main]);
    app.git_refresh();
    assert!(show_all_log(&mut app));
    paint(&mut app);
    let oids: Vec<String> = {
        let view = app.log_view().unwrap();
        ["two", "one"]
            .map(|subject| view.commits.iter().find(|c| c.subject == subject).unwrap())
            .map(|c| c.oid.clone())
            .to_vec()
    };
    app.open_context_menu(MenuTarget::LogCommits(oids.clone()), (0.0, 0.0));
    assert_eq!(menu_commands(&app)[0], (MenuCommand::LogCherryPick, true));
    app.run_menu_command(MenuCommand::LogCherryPick);
    let log = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["log", "--format=%s", "-2"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&log.stdout), "two\none\n");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_panel_buttons_stay_put_while_the_panels_fold() {
    use crate::app::git::log::log_parts;
    use cpui_render::Rect;

    let editor = Rect::new(0.0, 0.0, 1200.0, 600.0);
    let at = |details: f32, branches: f32| log_parts(editor, (None, details), (None, branches));
    let open = at(1.0, 1.0);
    let (details, branches) = (open.details_toggle(), open.branches_button());
    for t in [0.0, 0.02, 0.3, 0.7] {
        let mid = at(t, t);
        assert_eq!(mid.details_toggle(), details, "details at {t}");
        assert_eq!(mid.branches_button(), branches, "branches at {t}");
        // 随面板变窄的筛选框和刷新按钮不会压到它们。
        assert!(mid.search().x >= branches.right());
        assert!(mid.columns_button().right() <= details.x);
    }
}
