//! 合并冲突的测试：标记行上的按钮、「采用对方」与「两者都保留」、标记为已解决并完成合并。

use winc_editor::git::merge::{Pick, SideAlign};
use winc_i18n::t;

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
fn the_three_way_view_shows_both_sides_next_to_the_file() {
    let Some((mut app, file)) = three_way_app("merge-three-way") else {
        return;
    };
    let editor_w = app.layout.editor.w;
    assert!(app.git.merge.pane_rects[0].w == 0.0);
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    assert!(app.merge_panes_shown());
    let [left, right] = app.git.merge.pane_rects;
    assert!(left.w > 0.0 && right.w > 0.0);
    // 中栏位于两侧之间，文字区随文档移动。
    assert!(app.layout.editor.x >= app.git.merge.ribbons[0].right());
    assert!(app.layout.editor.right() <= app.git.merge.ribbons[1].x);
    assert!(app.git.merge.footer.y >= left.bottom());
    // 冲突折叠成一行，文件的内容不变。
    let conflict = app.conflicts(app.editor.active.unwrap())[0].clone();
    let doc = app.editor.active().unwrap();
    assert!(doc.folds().is_collapsed(conflict.start));
    assert!(doc.text().rope().unwrap().to_string().contains("<<<<<<<"));
    assert!(app.layout.text.x >= app.layout.editor.x);
    let panes = app.git.merge.panes.as_ref().unwrap();
    assert_eq!(
        panes.sides[0].text.to_string(),
        "one\nTWO main\nthree\nfour\nfive\n"
    );
    assert_eq!(
        panes.sides[1].text.to_string(),
        "one\nTWO side\nthree\nfour\nFIVE\n"
    );

    // 右栏的按钮采用对方这一段；中间是普通文档，修改可以撤销。
    let target = MergeTarget::Pick(0, Pick::Theirs);
    let ribbon = app.git.merge.ribbons[1];
    assert!(
        (app.hits.merge.iter()).any(|(rect, t)| *t == target && ribbon.contains(rect.x, rect.y)),
        "连接带上应当有采用按钮"
    );
    app.press_merge(target);
    let text = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(
        text.contains("TWO side") && !text.contains("<<<<<<<"),
        "{text}"
    );
    paint(&mut app);
    // 解决后不留下折叠：冲突之后的行都正常显示。
    let doc = app.editor.active().unwrap();
    assert!(doc.folds().is_empty());
    let three = text.lines().position(|l| l == "three").unwrap();
    assert!(!doc.folds().is_hidden(three));
    // 没有冲突标记但文件尚未标记为已解决时，两侧仍然显示。
    assert!(app.merge_panes_shown());

    // 标记为已解决后两侧收起，并忘掉这次合并的两侧：再次冲突时不显示上一次的版本。
    app.press_merge(MergeTarget::MarkResolved);
    app.git_refresh();
    paint(&mut app);
    assert!(!app.merge_panes_shown());
    assert!(app.git.merge.panes.is_none());
    assert_eq!(app.git.merge.pane_rects[0].w, 0.0);
    assert_eq!(app.layout.editor.w, editor_w);
    assert!(std::fs::read_to_string(&file).unwrap().contains("FIVE"));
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

/// 手动编辑时展开冲突并将光标放入其中；退出三栏后所有冲突恢复原状。
#[test]
fn a_conflict_can_be_opened_for_manual_editing_and_folds_are_undone_on_exit() {
    let Some((mut app, _file)) = three_way_app("merge-three-way-edit") else {
        return;
    };
    let editor_w = app.layout.editor.w;
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    let start = app.conflicts(app.editor.active.unwrap())[0].start;
    app.press_merge(MergeTarget::EditConflict(0));
    let doc = app.editor.active().unwrap();
    assert!(!doc.folds().is_collapsed(start));
    let caret = doc.text().pos_to_line_col(doc.selection.head).0;
    assert_eq!(caret, start + 1);

    // 在展开的冲突里键入，下一帧不会重新折叠该冲突。
    let pos = app.editor.active().unwrap().selection.head;
    app.select(pos, pos);
    paint(&mut app);
    assert!(!app.editor.active().unwrap().folds().is_collapsed(start));

    // 关闭三栏：文档恢复原来的宽度。
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    assert!(!app.merge_panes_shown());
    assert_eq!(app.layout.editor.w, editor_w);
    assert!(app.editor.active().unwrap().folds().is_empty());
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

/// 创建一个文件，第 100 到 159 行在两个分支上都改过：合并后这一段是 120 多行的冲突。
fn long_conflict_app(name: &str) -> Option<(App, PathBuf)> {
    let text = |tag: &str| -> String {
        (0..300)
            .map(|i| {
                if (100..160).contains(&i) {
                    format!("{tag} {i}\n")
                } else {
                    format!("line {i}\n")
                }
            })
            .collect()
    };
    three_way_app_with(name, &text("base"), &text("side"), &text("main"))
}

/// 返回第 `line` 行与滚动位置之间相隔的显示行数。
fn row_on_screen(app: &App, line: usize) -> f64 {
    let doc = app.editor.active().unwrap();
    doc.row_of(line) as f64 - doc.scroll_line
}

/// 回归：文档已修改而对齐尚未计算完成时，连接带上的冲突序号已经过期，点击会解决另一段冲突。
#[test]
fn ribbon_buttons_ignore_clicks_until_the_alignment_is_current() {
    let Some((mut app, _file)) = three_way_app("merge-three-way-stale") else {
        return;
    };
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    let ribbon = |app: &App| {
        (app.hits.merge.iter()).any(|(_, target)| {
            matches!(
                target,
                MergeTarget::Pick(_, Pick::Ours) | MergeTarget::Pick(_, Pick::Theirs)
            )
        })
    };
    assert!(ribbon(&app));
    let doc = app.editor.active_mut().unwrap();
    crate::app::git::changes::replace_lines(doc, 0..0, "new\n".into()).unwrap();
    let revision = doc.revision;
    // 测试里后台任务就地完成：标记为正在计算，模拟结果尚未送达。
    app.git.merge.panes.as_mut().unwrap().aligning = Some(revision);
    paint(&mut app);
    assert!(!ribbon(&app));
}

/// 回归：冲突收起时光标所在的行不能在屏幕上移动，否则双击的第二下会落到别的行。
#[test]
fn collapsing_a_conflict_keeps_the_caret_line_in_place() {
    let Some((mut app, _file)) = long_conflict_app("merge-three-way-anchor") else {
        return;
    };
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    let conflict = app.conflicts(app.editor.active.unwrap())[0].clone();
    app.press_merge(MergeTarget::EditConflict(0));
    paint(&mut app);
    let below = conflict.end + 1;
    let doc = app.editor.active_mut().unwrap();
    doc.scroll_line = doc.row_of(below) as f64 - 5.0;
    let pos = doc.text().line_start(below);
    assert_eq!(row_on_screen(&app, below), 5.0);
    app.select(pos, pos);
    paint(&mut app);
    assert!(
        (app.editor.active().unwrap().folds()).is_collapsed(conflict.start),
        "光标离开后冲突应当收起"
    );
    assert_eq!(row_on_screen(&app, below), 5.0);
}

/// 回归：退出三栏时展开冲突，下方的内容不能因此滚动离开。
#[test]
fn leaving_the_three_way_view_keeps_the_scrolled_line_in_place() {
    let Some((mut app, _file)) = long_conflict_app("merge-three-way-exit-view") else {
        return;
    };
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    let conflict = app.conflicts(app.editor.active.unwrap())[0].clone();
    let below = conflict.end + 20;
    let doc = app.editor.active_mut().unwrap();
    doc.scroll_line = doc.row_of(below) as f64;
    paint(&mut app);
    assert_eq!(row_on_screen(&app, below), 0.0);
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    assert!(!app.merge_panes_placed());
    assert_eq!(row_on_screen(&app, below), 0.0);
}

/// 回归：无法继续滚动时需要提示没有更多冲突，不能没有任何反应。
#[test]
fn jumping_reports_when_the_view_cannot_move() {
    let Some((mut app, _file)) = three_way_app("merge-three-way-limits") else {
        return;
    };
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    assert_eq!(app.editor.active().unwrap().scroll_line, 0.0);
    app.status.message = None;
    app.press_merge(MergeTarget::Previous);
    assert_eq!(
        app.status.message.as_deref(),
        Some(t!("git-merge-no-previous"))
    );
    app.status.message = None;
    app.press_merge(MergeTarget::Next);
    assert_eq!(app.status.message.as_deref(), Some(t!("git-merge-no-next")));
    assert_eq!(app.editor.active().unwrap().scroll_line, 0.0);
}

/// 回归：`HEAD` 的改动标记不再绘制时，这些位置不能再响应鼠标。
#[test]
fn hidden_change_marks_do_not_respond_in_the_three_way_view() {
    let Some((mut app, _file)) = three_way_app("merge-three-way-marks") else {
        return;
    };
    let responds = |app: &App| {
        let l = app.layout;
        (0..l.editor.h as i32).any(|dy| {
            let y = l.editor.y + dy as f32;
            let mark = (l.gutter.x as i32..l.gutter.right() as i32)
                .any(|x| app.change_mark_at(x as f32, y).is_some());
            let ruler = (l.editor.right() as i32 - 16..l.editor.right() as i32)
                .any(|x| app.ruler_change_at(x as f32, y).is_some());
            mark || ruler
        })
    };
    assert!(responds(&app));
    app.press_merge(MergeTarget::ThreePane);
    paint(&mut app);
    assert!(app.merge_panes_placed());
    assert!(!responds(&app));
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
        let side = |pick| SideAlign::new(&rope, &[], "x\n", pick);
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

/// 变基停在冲突处时写明进度，「⋯」菜单里可以跳过正在处理的提交；合并没有可以跳过的提交。
#[test]
fn a_stopped_rebase_shows_its_progress_and_can_skip_the_commit() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use winc_editor::git::Operation;
    let dir = search_folder("git-rebase-skip");
    if !conflicted_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let skip = MenuEntry::Item(MenuCommand::GitSkip, true);
    assert_eq!(app.git.status.as_ref().unwrap().progress, None);
    assert!(!app.commit_more_menu().contains(&skip));

    // 改成变基：`main` 上的一个提交在 `other` 之上重放时冲突。
    git_in(&dir, &["merge", "--abort"]);
    let rebase = Command::new("git")
        .arg("-C")
        .arg(&dir)
        .args(["rebase", "other"])
        .output()
        .unwrap();
    assert!(!rebase.status.success());
    app.git_refresh();
    let status = app.git.status.clone().unwrap();
    assert_eq!(status.operation, Some(Operation::Rebase));
    assert_eq!(status.progress, Some((1, 1)));
    assert!(app.commit_more_menu().contains(&skip));

    // 跳过这个提交：没有其他提交要处理，变基结束，分支停在 `other` 的内容上。
    app.run_commit_more_command(MenuCommand::GitSkip);
    let status = app.git.status.clone().unwrap();
    assert_eq!(status.operation, None);
    assert!(status.entries.is_empty());
    let text = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert!(text.contains("let value_10 = 1000; // other"));
    let _ = std::fs::remove_dir_all(&dir);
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

/// 合并提交里两个父提交都改过的文件：从日志打开是只读的三栏审阅，中间是合并结果。
#[test]
fn a_merge_commit_opens_a_file_as_a_three_pane_review() {
    use crate::app::git::merge::PanesKind;

    let Some((mut app, dir)) = merge_review_app("git-merge-review", false) else {
        return;
    };
    let base: String = (0..30).map(|i| format!("let value_{i} = {i};\n")).collect();
    let first = base.replace("let value_10 = 10;", "let value_10 = 100; // main");
    let second = base.replace("let value_10 = 10;", "let value_10 = 1000; // other");
    let resolved = base.replace(
        "let value_10 = 10;",
        "let value_10 = 100; // main\nlet value_10 = 1000; // other",
    );

    // 打开的是只读的审阅标签，不是两栏差异；中间是合并结果。
    let index = app.editor.active.unwrap();
    let doc = &app.editor.documents[index];
    assert!(doc.diff.is_none() && doc.readonly);
    assert!(doc.title.as_deref().unwrap().starts_with("main.rs · "));
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), resolved);
    let panes = app.git.merge.panes.as_ref().unwrap();
    assert_eq!(panes.kind, PanesKind::Review);
    assert_eq!(panes.sides[0].text.to_string(), first);
    assert_eq!(panes.sides[1].text.to_string(), second);
    assert!(app.merge_panes_shown() && app.merge_panes_placed());

    // 绘制后算出对齐：两侧都在结果中改过的那一段标为手工解决的冲突。
    paint(&mut app);
    let (_, aligned) = app
        .git
        .merge
        .panes
        .as_ref()
        .unwrap()
        .aligned
        .as_ref()
        .unwrap();
    assert!(aligned[0].segments().iter().any(|segment| segment.resolved));
    assert!(aligned[1].segments().iter().any(|segment| segment.resolved));

    // 窗口比三栏所需的最小宽度还窄：两侧不显示，结果栏照常显示，不 panic。
    resize_to(&mut app, (520.0, 420.0));
    paint(&mut app);
    assert!(!app.merge_panes_placed());
    assert_eq!(app.merge_panes_kind(), Some(PanesKind::Review));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 三栏审阅的逐行追溯：三栏各自开关，来源是各自的版本。
#[test]
fn a_merge_review_shows_blame_for_each_pane() {
    use crate::app::git::blame::BlameKey;
    use crate::app::git::merge::MergeTarget;

    let Some((mut app, dir)) = merge_review_app("git-merge-review-blame", false) else {
        return;
    };
    let index = app.editor.active.unwrap();
    let id = app.editor.documents[index].id;
    // 默认全关：没有追溯一栏，也不去跑 `git blame`。
    assert_eq!(app.git.merge.panes.as_ref().unwrap().blamed, [false; 3]);
    assert_eq!(app.blame_width(), 0.0);

    // 右键在哪一栏，菜单里就只有那一栏的「逐行追溯」，与并排差异是同一项。
    paint(&mut app);
    let last = |app: &App| menu_commands(app).last().copied();
    let left_rect = app.git.merge.pane_rects[0];
    let right_rect = app.git.merge.pane_rects[1];
    let at = |x: f32, y: f32| (x + 40.0, y);

    // 左栏。
    right_click(&mut app, at(left_rect.x, left_rect.y + left_rect.h / 2.0));
    assert_eq!(last(&app), Some((MenuCommand::MergeBlame(0), true)));
    assert!(!app.menu_checked(MenuCommand::MergeBlame(0)));
    // 选过一项后菜单收起，下次右键再选。
    app.run_menu_command(MenuCommand::MergeBlame(0));
    paint(&mut app);
    assert_eq!(
        app.git.merge.panes.as_ref().unwrap().blamed,
        [true, false, false]
    );

    // 结果栏。
    let middle = app.layout.text;
    right_click(&mut app, at(middle.x, middle.y + middle.h / 2.0));
    assert_eq!(last(&app), Some((MenuCommand::MergeBlame(1), true)));
    assert!(!app.menu_checked(MenuCommand::MergeBlame(1)));
    app.run_menu_command(MenuCommand::MergeBlame(1));
    paint(&mut app);
    assert_eq!(
        app.git.merge.panes.as_ref().unwrap().blamed,
        [true, true, false]
    );

    // 右栏。
    right_click(
        &mut app,
        at(right_rect.x, right_rect.y + right_rect.h / 2.0),
    );
    assert_eq!(last(&app), Some((MenuCommand::MergeBlame(2), true)));
    app.run_menu_command(MenuCommand::MergeBlame(2));
    paint(&mut app);
    let panes = app.git.merge.panes.as_ref().unwrap();
    assert_eq!(panes.blamed, [true, true, true]);
    assert!(app.blame_width() > 0.0);
    let left = app.blame_of_key(BlameKey::Side(id, 0)).expect("左栏的追溯");
    assert_eq!(
        left.lines.len(),
        panes.sides[0].text.to_string().lines().count()
    );
    let result = app.blame_of(id).expect("结果栏的追溯");
    let text = app.editor.documents[index]
        .text_range(0, usize::MAX)
        .unwrap_or_default();
    assert_eq!(result.lines.len(), text.lines().count());
    let right = app.blame_of_key(BlameKey::Side(id, 1)).expect("右栏的追溯");
    assert_eq!(
        right.lines.len(),
        panes.sides[1].text.to_string().lines().count()
    );
    // 侧栏的追溯格给出提交，点击在日志里选中它（能用点击区域找到这一格）。
    assert!(app.merge_blame_commit(0, 10).is_some());
    assert!(
        app.hits
            .merge
            .iter()
            .any(|(_, t)| *t == MergeTarget::BlameCell(0, 10))
    );
    // 三栏的宽度：每栏正文至少还有一半，结果栏的行号栏装得下追溯一栏。
    let pane = app.git.merge.pane_rects[0];
    let blame_w = (pane.w * 0.35).clamp(72.0, 160.0);
    // 三栏都开着追溯时，正文仍留得下一行代码（行号栏约 40 逻辑像素宽）。
    assert!(pane.w - blame_w - 40.0 > 100.0, "左栏正文 {pane:?}");
    assert!(app.layout.gutter.w >= app.blame_width() + 20.0);
    assert!(app.layout.text.x >= app.layout.gutter.right() - 1.0);
    assert!(app.layout.text.w > 100.0);
    // 关掉左栏只影响左栏：再在左栏右键，这一项已经打勾。
    right_click(&mut app, at(left_rect.x, left_rect.y + left_rect.h / 2.0));
    assert_eq!(last(&app), Some((MenuCommand::MergeBlame(0), true)));
    assert!(app.menu_checked(MenuCommand::MergeBlame(0)));
    app.run_menu_command(MenuCommand::MergeBlame(0));
    assert!(app.blame_of_key(BlameKey::Side(id, 0)).is_none());
    assert!(app.blame_of(id).is_some());

    // 命令一次开关三栏：不全开时全开，全开时全关。
    assert!(app.run_action(Action::GitBlame));
    assert_eq!(app.git.merge.panes.as_ref().unwrap().blamed, [true; 3]);
    assert!(app.run_action(Action::GitBlame));
    assert_eq!(app.git.merge.panes.as_ref().unwrap().blamed, [false; 3]);
    assert_eq!(app.blame_width(), 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 把离屏界面的窗口改为 `size`（逻辑像素）并重新布局。
fn resize_to(app: &mut App, size: (f32, f32)) {
    app.frame.renderer = Some(offscreen(app, size, SCALE));
    app.relayout();
    app.clamp_scroll();
}

/// 只被一侧改过的文件：合并提交里仍是两栏差异，左栏是第一父提交。
#[test]
fn files_changed_by_one_parent_stay_two_column_diffs() {
    use crate::app::git::log::LogTarget;

    let dir = search_folder("git-merge-one-side");
    std::fs::write(dir.join("note.txt"), "one-side").unwrap();
    let made = use_template(&dir, Template::Conflict, |dir| {
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        if !build_repo(dir) {
            return false;
        }
        // `other` 新增一个文件，`main` 改另一个文件，合并不会冲突。
        git_in(dir, &["switch", "-q", "-c", "other"]);
        std::fs::write(dir.join("src/feature.rs"), "pub fn feature() {}\n").unwrap();
        git_in(dir, &["add", "src/feature.rs"]);
        git_in(dir, &["commit", "-q", "-m", "Add the feature"]);
        git_in(dir, &["switch", "-q", "main"]);
        std::fs::write(dir.join("src/main.rs"), "fn main() { setup(); }\n").unwrap();
        git_in(dir, &["commit", "-q", "-am", "Set up"]);
        git_in(
            dir,
            &["merge", "-q", "--no-ff", "other", "-m", "Merge 'other'"],
        );
        true
    });
    if !made {
        skip_without_git("无法用 git 建测试仓库");
        return;
    }
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    assert!(app.run_action(Action::GitShowLog));
    paint(&mut app);
    app.press_log(LogTarget::Row(0));
    paint(&mut app);
    let files = {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        assert_eq!(view.commits[0].parents.len(), 2);
        view.details.as_ref().unwrap().files.clone().unwrap()
    };
    // 相对第一个父提交改过的只有 `other` 新增的文件；它仍是两栏差异。
    let at = files
        .iter()
        .position(|file| file.path.ends_with("src/feature.rs"))
        .expect("合并提交应列出 only 一侧改动过的文件");
    app.press_log(LogTarget::File(at));
    let doc = app.editor.active().unwrap();
    assert!(doc.diff.is_some());
    assert!(doc.title.as_deref().unwrap().starts_with("feature.rs · "));
    assert!(app.git.merge.panes.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 二进制文件：三栏审阅显示不了，回落两栏，由差异给出原因。
#[test]
fn a_binary_merge_file_does_not_open_a_review() {
    use crate::app::git::log::LogTarget;

    let dir = search_folder("git-merge-binary");
    std::fs::write(dir.join("note.txt"), "binary").unwrap();
    let made = use_template(&dir, Template::Conflict, |dir| {
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("data.bin"), b"base\0\0").unwrap();
        if !build_repo(dir) {
            return false;
        }
        git_in(dir, &["switch", "-q", "-c", "other"]);
        std::fs::write(dir.join("data.bin"), b"other\0\0").unwrap();
        git_in(dir, &["commit", "-q", "-am", "Other data"]);
        git_in(dir, &["switch", "-q", "main"]);
        std::fs::write(dir.join("data.bin"), b"main\0\0").unwrap();
        git_in(dir, &["commit", "-q", "-am", "Main data"]);
        // 二进制文件无法自动合并，写第三份内容解决。
        let _ = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["merge", "other"])
            .output();
        std::fs::write(dir.join("data.bin"), b"resolved\0\0").unwrap();
        git_in(dir, &["add", "data.bin"]);
        git_in(dir, &["commit", "-q", "--no-edit"]);
        true
    });
    if !made {
        skip_without_git("无法用 git 建测试仓库");
        return;
    }
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    assert!(app.run_action(Action::GitShowLog));
    paint(&mut app);
    app.press_log(LogTarget::Row(0));
    paint(&mut app);
    let at = {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        let files = view.details.as_ref().unwrap().files.clone().unwrap();
        files
            .iter()
            .position(|file| file.path.ends_with("data.bin"))
            .unwrap()
    };
    app.press_log(LogTarget::File(at));
    // 没有打开审阅标签，仍停在日志；两栏差异也无法显示，给出原因。
    assert!(app.editor.active().unwrap().log.is_some());
    assert!(app.git.merge.panes.is_none());
    let _ = std::fs::remove_dir_all(&dir);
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
        // 三栏都打开逐行追溯。
        for part in 0..3 {
            app.toggle_merge_blame(part);
        }
        paint(&mut app);
        shoot(&mut app, &format!("merge-review-blame-{theme}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
