//! 合并冲突的测试：标记行上的按钮、「采用对方」与「两者都保留」、标记为已解决并完成合并。

use winc_editor::git::merge::{Pick, SideAlign};

use crate::app::git::merge::MergeTarget;

use super::*;

/// 在 `dir` 中做一次会冲突的合并：`main` 与 `other` 修改了 `src/main.rs` 的同一行。
fn conflicted_repo(dir: &Path) -> bool {
    let made = use_template(dir, Template::Conflict, build_conflicted_repo);
    if !made {
        skip_without_git("无法用 git 建测试仓库");
    }
    made
}

fn build_conflicted_repo(dir: &Path) -> bool {
    let text: String = (0..30).map(|i| format!("let value_{i} = {i};\n")).collect();
    std::fs::write(dir.join("src/main.rs"), &text).unwrap();
    if !build_repo(dir) {
        return false;
    }
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    // `make_repo` 修改或新增的文件先储藏，工作区干净后才能合并。
    assert!(git(&["stash", "-u", "-q"]));
    assert!(git(&["switch", "-q", "-c", "other"]));
    std::fs::write(
        dir.join("src/main.rs"),
        text.replace("let value_10 = 10;", "let value_10 = 1000; // other"),
    )
    .unwrap();
    assert!(git(&["commit", "-q", "-am", "other"]));
    assert!(git(&["switch", "-q", "main"]));
    std::fs::write(
        dir.join("src/main.rs"),
        text.replace("let value_10 = 10;", "let value_10 = 100; // main"),
    )
    .unwrap();
    assert!(git(&["commit", "-q", "-am", "main"]));
    assert!(!git(&["merge", "other"]));
    true
}

#[test]
fn conflicts_resolve_in_the_file_and_finish_the_merge() {
    let dir = search_folder("git-merge");
    if !conflicted_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let status = app.git.status.clone().unwrap();
    assert_eq!(status.operation, Some(winc_editor::git::Operation::Merge));
    let index = app.editor.active.unwrap();
    assert_eq!(app.conflicts(index).len(), 1);
    // 合并的提交信息草稿已经填入。
    assert!(app.git.commit.message.text().contains("other"));

    // 标记行上有按钮；右上角的卡片显示还剩一处。
    paint(&mut app);
    use crate::app::git::merge::MergeTarget;
    use winc_editor::git::merge::Pick;
    assert!(
        app.hits
            .merge
            .iter()
            .any(|(_, t)| *t == MergeTarget::Pick(0, Pick::Both))
    );
    assert!(app.hits.merge_card.is_some());
    // 下一处冲突：光标跳转到冲突所在的行。
    assert!(app.run_action(Action::NextDifference));

    // 采用对方：整段替换为对方的那一行，可以撤销。
    app.press_merge(MergeTarget::Pick(0, Pick::Theirs));
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(text.contains("let value_10 = 1000; // other\n"));
    assert!(!text.contains("<<<<<<<") && !text.contains("// main"));
    assert!(app.run_action(Action::Undo));
    assert_eq!(app.conflicts(index).len(), 1);
    app.press_merge(MergeTarget::Pick(0, Pick::Both));
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(text.contains("// main\nlet value_10 = 1000; // other\n"));

    // 冲突全部解决后：卡片变成「标记为已解决」；点击后保存并 `git add`。
    paint(&mut app);
    assert!(
        app.hits
            .merge
            .iter()
            .any(|(_, t)| *t == MergeTarget::MarkResolved)
    );
    app.press_merge(MergeTarget::MarkResolved);
    app.git_refresh();
    let status = app.git.status.clone().unwrap();
    assert!(
        status
            .entries
            .iter()
            .all(|e| e.shown() != winc_editor::git::Change::Conflicted)
    );

    app.git_commit();
    app.git_refresh();
    let status = app.git.status.clone().unwrap();
    assert_eq!(status.operation, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_with_conflict_markers_are_not_committed() {
    let dir = search_folder("git-merge-guard");
    if !conflicted_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let status = app.git.status.clone().unwrap();
    assert_eq!(status.unresolved.len(), 1);
    // 冲突的文件单独成组并排在最上方；提交信息上方显示说明条和「中止」。
    let first = app.commit_rows().first().cloned();
    assert!(matches!(
        first,
        Some(CommitRow::Group(CommitGroup::Conflicts))
    ));
    assert!(app.commit_parts().banner.is_some());
    assert!(
        app.hits
            .commit
            .iter()
            .any(|(_, t)| *t == CommitTarget::Abort)
    );
    // 仍有冲突标记时按钮不可用，按下也不会提交。
    let blocker = app.commit_blocker(&status);
    assert_eq!(blocker.as_deref(), Some("1 个文件仍有未解决的冲突"));
    app.git_commit();
    app.git_refresh();
    assert_eq!(
        app.git.status.as_ref().unwrap().operation,
        Some(winc_editor::git::Operation::Merge)
    );

    // 在编辑器中选定一侧但尚未保存时，按下按钮先保存；标记已移除，因此正常提交。
    use crate::app::git::merge::MergeTarget;
    use winc_editor::git::merge::Pick;
    paint(&mut app);
    app.press_merge(MergeTarget::Pick(0, Pick::Theirs));
    app.git_commit();
    app.git_refresh();
    let status = app.git.status.clone().unwrap();
    assert_eq!(status.operation, None);
    assert!(status.unresolved.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 暂存区视图中从文件树回滚冲突的文件：暂存区里没有可还原的版本，回滚到 `HEAD`，冲突随之
/// 解除。
///
/// 回归：暂存区视图中回滚冲突的文件，只提示没有可回滚的未暂存更改。
#[test]
fn rolling_back_a_conflict_in_the_staging_view_restores_head() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    let dir = search_folder("git-merge-rollback");
    if !conflicted_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.git.commit.set_staging(true);
    let main = dir.join("src/main.rs");
    app.open_context_menu(MenuTarget::Tree(Some(main.clone())), (0.0, 0.0));
    let listed = menu_commands(&app);
    assert!(
        listed
            .iter()
            .any(|(c, _)| *c == MenuCommand::GitRollbackFile),
        "{listed:?}"
    );
    app.run_menu_command(MenuCommand::GitRollbackFile);
    app.git_refresh();
    let text = std::fs::read_to_string(&main).unwrap();
    assert!(text.contains("let value_10 = 100; // main"), "{text}");
    assert!(!text.contains("<<<<<<<"), "{text}");
    let status = app.git.status.as_ref().unwrap();
    assert!(status.entries.iter().all(|e| !e.conflicted()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 截图：在文件里解决合并冲突，深浅两套配色。
#[test]
#[ignore]
fn shoot_merge_conflict() {
    for dark in [false, true] {
        let dir = search_folder(if dark {
            "git-merge-dark"
        } else {
            "git-merge-light"
        });
        if !conflicted_repo(&dir) {
            return;
        }
        let mut app = app_with(&dir.join("src/main.rs"), dark);
        app.settings_toggle(Setting::GitModule);
        app.run_action(Action::NextDifference);
        shoot(&mut app, if dark { "merge-dark" } else { "merge-light" });
        app.run_action(Action::ShowCommit);
        shoot(
            &mut app,
            if dark {
                "merge-commit-dark"
            } else {
                "merge-commit-light"
            },
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 打开有一段冲突的文件：两侧都改了第 2 行，对方还改了第 5 行，后者由 `git` 自动合入。
fn three_way_app(name: &str) -> Option<(App, PathBuf)> {
    three_way_app_with(
        name,
        "one\ntwo\nthree\nfour\nfive\n",
        "one\nTWO side\nthree\nfour\nFIVE\n",
        "one\nTWO main\nthree\nfour\nfive\n",
    )
}

/// 与 [`three_way_app`] 相同，文件的共同祖先、`side` 和 `main` 分支上的内容由调用方给出。
fn three_way_app_with(name: &str, base: &str, side: &str, main: &str) -> Option<(App, PathBuf)> {
    let dir = search_folder(name);
    let template = Template::ThreeWay(base.to_owned(), side.to_owned(), main.to_owned());
    let ready = use_template(&dir, template, |root| {
        let run = |args: &[&str]| {
            Command::new("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .output()
                .is_ok_and(|o| o.status.success())
        };
        if !run(&["init", "-q", "-b", "main"]) {
            return false;
        }
        use std::io::Write;
        fs::OpenOptions::new()
            .append(true)
            .open(root.join(".git/config"))
            .unwrap()
            .write_all(b"[user]\n\tname = t\n\temail = t@t\n[commit]\n\tgpgsign = false\n")
            .unwrap();
        let file = root.join("merged.txt");
        fs::write(&file, base).unwrap();
        let ready = run(&["add", "--all"])
            && run(&["commit", "-q", "-m", "base"])
            && run(&["switch", "-q", "-c", "side"]);
        fs::write(&file, side).unwrap();
        let ready = ready && run(&["commit", "-qam", "side"]) && run(&["switch", "-q", "main"]);
        fs::write(&file, main).unwrap();
        if !ready || !run(&["commit", "-qam", "main"]) {
            return false;
        }
        // 合并必然产生冲突，退出码不为零。
        let _ = run(&["merge", "--no-edit", "side"]);
        true
    });
    if !ready {
        skip_without_git("无法用 git 建测试仓库");
        return None;
    }
    let file = dir.join("merged.txt");
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return None;
    }
    app.open_path(&file);
    paint(&mut app);
    Some((app, file))
}

#[test]
#[ignore = "截图，手动运行"]
fn snapshot_three_way_view() {
    let Some((mut app, _file)) = three_way_app("merge-three-way-shot") else {
        return;
    };
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    shoot(&mut app, "git-three-way");
}

/// 回归：折叠行的文字被提示条遮挡，光标移到该行时必须展开，否则键入的字符会修改不可见的标记。
#[test]
fn moving_the_caret_onto_a_folded_conflict_expands_it() {
    let Some((mut app, _file)) = three_way_app("merge-three-way-caret") else {
        return;
    };
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    let start = app.conflicts(app.editor.active.unwrap())[0].start;
    assert!(app.editor.active().unwrap().folds().is_collapsed(start));
    let doc = app.editor.active().unwrap();
    let pos = doc.text().line_start(start);
    app.select(pos, pos);
    paint(&mut app);
    assert!(!app.editor.active().unwrap().folds().is_collapsed(start));
    // 光标离开后恢复折叠。
    app.select(0, 0);
    paint(&mut app);
    assert!(app.editor.active().unwrap().folds().is_collapsed(start));
}

/// 选区一端位于冲突中时不折叠，避免选区在用户不知情时被改动。
#[test]
fn folding_never_moves_a_selection_endpoint() {
    let Some((mut app, _file)) = three_way_app("merge-three-way-selection") else {
        return;
    };
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    let start = app.conflicts(app.editor.active.unwrap())[0].start;
    let inside = app.editor.active().unwrap().text().line_start(start + 1);
    app.select(inside, 0);
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection.anchor, inside);
    assert_eq!(doc.selection.head, 0);
}

/// 后台任务不保证按提交的顺序完成：旧版本的结果不能覆盖新版本的。
#[test]
fn an_older_alignment_never_replaces_a_newer_one() {
    let Some((mut app, _file)) = three_way_app("merge-three-way-order") else {
        return;
    };
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    let align = || {
        let rope = ropey::Rope::from_str("x\n");
        let side = |pick| SideAlign::new(&rope, &[], "x\n", pick, true);
        [side(Pick::Ours), side(Pick::Theirs)]
    };
    let panes = app.git.merge.panes.as_mut().unwrap();
    let at = panes.aligned.as_ref().unwrap().0;
    panes.aligning = Some(at + 1);
    panes.accept_alignment(at + 1, align());
    assert_eq!(panes.aligned.as_ref().unwrap().0, at + 1);
    assert_eq!(panes.aligning, None);
    panes.aligning = Some(at + 2);
    panes.accept_alignment(at, align());
    assert_eq!(panes.aligned.as_ref().unwrap().0, at + 1);
    assert_eq!(panes.aligning, Some(at + 2));
}

#[test]
fn conflict_double_click_removes_only_the_preview_it_opened() {
    let dir = search_folder("git-conflict-double-click");
    if !conflicted_repo(&dir) {
        return;
    }
    let Some((mut app, root)) = open_git_app(&dir, false) else {
        return;
    };
    app.config.git_combined_diff = Some(false);
    app.run_action(Action::ShowCommit);
    let path = root.join("src/main.rs");
    let index = app
        .git
        .status
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .position(|entry| entry.path == path)
        .unwrap();
    for existing in [false, true] {
        let separate = existing.then(|| {
            app.fetch_changes(&path, Target::Open);
            app.editor.active().unwrap().id
        });
        paint(&mut app);
        let (rect, _) = app
            .hits
            .commit
            .iter()
            .find(|(_, target)| *target == CommitTarget::File(index))
            .unwrap();
        let at = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        app.pointer.last_click = None;
        click(&mut app, at);
        let preview = app.editor.active().unwrap();
        assert!(preview.diff.is_some());
        let preview = preview.id;
        app.pointer.last_click.as_mut().unwrap().at = std::time::Instant::now();
        click(&mut app, at);
        assert_eq!(
            app.editor.active().unwrap().path.as_deref(),
            Some(path.as_path())
        );
        assert_eq!(app.conflicts(app.editor.active.unwrap()).len(), 1);
        assert_eq!(app.editor.document(preview).is_some(), existing);
        assert_eq!(separate, existing.then_some(preview));
    }
}

#[test]
fn other_repository_conflict_double_click_discards_a_late_diff() {
    let dir = search_folder("git-other-conflict-double-click");
    if !conflicted_repo(&dir) {
        return;
    }
    let Some((mut app, root)) = open_git_app(&dir, false) else {
        return;
    };
    let other = search_folder("git-other-conflict-current");
    assert!(make_repo(&other));
    app.git.repositories = vec![root.clone(), other.clone()];
    app.git_set_root(Some(other));
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let path = root.join("src/main.rs");
    let index = app
        .other_status(0, |_, status| {
            status
                .entries
                .iter()
                .position(|entry| entry.path == path && entry.conflicted())
        })
        .flatten()
        .unwrap();
    let target = CommitTarget::OtherFile(0, index);
    app.press_commit(target);
    assert!(app.editor.active().unwrap().diff.is_some());
    let seq = app.git.preview_seq;
    app.close_tab(app.editor.active.unwrap());
    app.pointer.last_click.as_mut().unwrap().at = std::time::Instant::now();
    app.press_commit(target);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(path.as_path()));
    let id = doc.id;
    assert_eq!(app.conflicts(app.editor.active.unwrap()).len(), 1);
    let tabs = app.editor.documents.len();

    app.deliver_delayed_preview(&root, &path, seq);
    assert_eq!(app.editor.active().unwrap().id, id);
    assert_eq!(app.editor.documents.len(), tabs);
}

/// 命令行要求的三路合并（`winc -m`）：结果文件打开后写入带冲突标记的合并结果，不需要仓库；
/// 三栏合并的两侧读取给出的文件。全部解决后「完成合并」保存结果并关闭标签。
///
/// 样本用 CRLF：还不存在的结果文件沿用合并出的换行，正文中不混入多余的 `\r`。
#[test]
fn command_line_merges_resolve_into_the_result_file() {
    let dir = sample_folder("merge-command-line");
    let write = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text.replace('\n', "\r\n")).unwrap();
        path.to_string_lossy().into_owned()
    };
    let base = write("base.txt", "one\ntwo\nthree\n");
    let ours = write("ours.txt", "one\nTWO mine\nthree\n");
    let theirs = write("theirs.txt", "one\nTWO yours\nthree\n");
    let result = dir.join("result.txt");
    let args = ["-m", &ours, &theirs, &base, &result.to_string_lossy()];
    let args = crate::cli::parse(args.map(Into::into)).unwrap();
    let mut app = app_with(&dir, false);
    app.open_files(&args.targets);
    app.start_merges(&args.merges);
    let index = app.editor.active.unwrap();
    if app.conflicts(index).is_empty() {
        // 没有 `git` 时合并失败，提示原因。
        return;
    }
    assert!(app.active_external_merge() && app.active_unmerged());
    let doc = &app.editor.documents[index];
    assert!(doc.is_dirty());
    assert_eq!(doc.line_ending, winc_core::LineEnding::CrLf);
    assert!(!doc.text().rope().unwrap().to_string().contains("\r\r"));

    app.press_merge(MergeTarget::ThreePane);
    let panes = app.git.merge.panes.as_ref().unwrap();
    let sides = (panes.sides.each_ref()).map(|side| side.text.to_string().replace('\r', ""));
    assert_eq!(sides, ["one\nTWO mine\nthree\n", "one\nTWO yours\nthree\n"]);
    app.press_merge(MergeTarget::ThreePane);

    app.press_merge(MergeTarget::All(Pick::Theirs));
    app.press_merge(MergeTarget::MarkResolved);
    assert_eq!(
        std::fs::read_to_string(&result).unwrap(),
        "one\r\nTWO yours\r\nthree\r\n"
    );
    let open = |app: &App| (app.editor.documents.iter()).any(|d| d.name() == "result.txt");
    assert!(!open(&app));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 建一个冲突合并后手工解决的仓库，并从日志打开合并提交里的那个文件（三栏审阅）。
///
/// 返回界面与仓库目录；`git` 不可用时返回 `None`。
fn merge_review_app(name: &str, dark: bool) -> Option<(App, PathBuf)> {
    use crate::app::git::log::LogTarget;

    let dir = search_folder(name);
    // 模板按目录内容缓存：写一个只属于这个测试的文件，避免和别的冲突测试共用同一份仓库。
    std::fs::write(dir.join("note.txt"), name).unwrap();
    let made = use_template(&dir, Template::Conflict, build_conflicted_repo);
    if !made {
        skip_without_git("无法用 git 建测试仓库");
        return None;
    }
    // 手工解决冲突：两边各留一行，结果与两个父提交都不同。
    let base: String = (0..30).map(|i| format!("let value_{i} = {i};\n")).collect();
    let resolved = base.replace(
        "let value_10 = 10;",
        "let value_10 = 100; // main\nlet value_10 = 1000; // other",
    );
    std::fs::write(dir.join("src/main.rs"), &resolved).unwrap();
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(args)
                .output()
                .is_ok_and(|o| o.status.success())
        );
    };
    git(&["add", "src/main.rs"]);
    git(&["commit", "-q", "--no-edit"]);

    let mut app = app_with(&dir, dark);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return None;
    }
    assert!(app.run_action(Action::GitShowLog));
    paint(&mut app);
    // 最新的提交就是刚完成的合并。
    {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        assert_eq!(view.commits[0].parents.len(), 2);
    }
    app.press_log(LogTarget::Row(0));
    paint(&mut app);
    app.press_log(LogTarget::File(0));
    Some((app, dir))
}

/// 截图：合并提交的三栏审阅（`merge-review-light`、`merge-review-dark`）。
#[test]
#[ignore]
fn shoot_merge_review() {
    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let Some((mut app, dir)) = merge_review_app(&format!("git-merge-review-{theme}"), dark)
        else {
            return;
        };
        paint(&mut app);
        shoot(&mut app, &format!("merge-review-{theme}"));
        app.toggle_merge_blame(1);
        paint(&mut app);
        shoot(&mut app, &format!("merge-review-blame-{theme}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
