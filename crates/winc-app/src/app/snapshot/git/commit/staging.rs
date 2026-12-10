//! 暂存区视图的测试：各项的状态取自暂存区，提交取暂存区的内容。
//!
//! 按段、按行暂存的测试打开整体的差异（上次提交 ↔ 工作区，编辑区中「显示当前文件的改动」
//! 打开的就是它），勾选框显示各段在暂存区中的状态；从两组打开的分开显示的差异见 `split`。

use super::*;
use crate::app::git::{DiffKind, Target};

/// 返回 `root` 中 `HEAD` 里的 `src/main.rs`。
fn head_main(root: &Path) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["show", "HEAD:src/main.rs"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

/// 返回 `root` 的暂存区相对 `HEAD` 的差异（`git diff --cached`）。
fn staged_diff(root: &Path) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["diff", "--cached"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

/// 返回文件 `path` 的勾选框状态（见 [`CommitState::file_state`]）。
fn file_state(app: &App, path: &Path) -> Option<bool> {
    let status = app.git.status.as_ref().unwrap();
    let entry = status.entries.iter().find(|e| e.path == path).unwrap();
    app.git.commit.file_state(entry)
}

/// 返回当前差异标签中各段改动的暂存状态。
fn picks(app: &App) -> Vec<winc_core::diff::Pick> {
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    let entry = app.diff_entry(view).unwrap();
    app.git.commit.hunk_inclusions(
        entry,
        view,
        app.active_diff_kind(),
        app.editor.indent_heuristic,
    )
}

#[test]
fn only_the_staged_hunks_are_committed() {
    use winc_core::diff::Pick;
    let dir = search_folder("git-partial-staging");
    if !long_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir, false);
    app.git.commit.set_staging(true);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let root = app.git.root.clone().unwrap();
    let file = root.join("src/main.rs");
    app.fetch_changes(&file, Target::Open);
    paint(&mut app);
    // 两处改动各有一个勾选框，都没有暂存；勾上第一处（`value_5` 改成 500），文件变成「部分」。
    assert!(
        app.hits
            .diff
            .iter()
            .any(|(_, t)| *t == DiffTarget::Include(1))
    );
    assert_eq!(picks(&app), [Pick::Skip, Pick::Skip]);
    assert_eq!(file_state(&app, &file), None);
    app.press_diff(DiffTarget::Include(0));
    assert_eq!(picks(&app), [Pick::Apply, Pick::Skip]);
    assert_eq!(file_state(&app, &file), Some(false));
    // 暂存区里只有这一处：与在终端里看到的一致。
    let staged = staged_diff(&root);
    assert!(staged.contains("+let value_5 = 500;"), "{staged}");
    assert!(!staged.contains("-let value_50 = 50;"), "{staged}");

    // 暂存之后又修改了别处：新的修改不在暂存区里，不进入提交。
    let disk = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        disk.replace(
            "let value_49 = 49;\n",
            "let value_49 = 49;\nlet value_50 = 5000;\n",
        ),
    )
    .unwrap();

    app.git.commit.message.set_text("only value_5");
    app.git_commit();
    let head = head_main(&root);
    assert!(head.contains("let value_5 = 500;"));
    assert!(head.contains("let value_50 = 50;") && !head.contains("5000"));
    // 没提交的那处还在工作区里，文件仍然有改动，不再有暂存的内容。
    let disk = std::fs::read_to_string(&file).unwrap();
    assert!(disk.contains("let value_50 = 5000;"));
    app.git_refresh();
    assert_eq!(file_state(&app, &file), None);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 没有暂存任何内容时提交全部更改（含未跟踪的文件）：先询问，确认后暂存再提交；勾选「不再
/// 询问」后直接提交。「提交并推送」的确认框一并说明，不再询问第二次。
#[test]
fn nothing_staged_stages_everything_and_commits_after_asking() {
    let Some((mut app, root)) = git_app("git-commit-stage-all", false) else {
        return;
    };
    app.git.commit.set_staging(true);
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let (main, new) = (root.join("src/main.rs"), root.join("src/new.rs"));
    let status = app.git.status.clone().unwrap();
    assert_eq!(
        app.git.commit.group_state(&status, CommitGroup::Changes),
        None
    );
    assert_eq!(app.commit_files(), [main.clone(), new.clone()]);
    assert_eq!(app.commit_scope(), Some(CommitScope::All(2)));

    // 收起和展开「更改」不改变暂存状态；收起时不在这组的文件之间切换。
    app.press_commit(CommitTarget::Group(CommitGroup::Changes));
    assert!(app.commit_files().is_empty());
    assert_eq!(file_state(&app, &new), None);
    app.press_commit(CommitTarget::Group(CommitGroup::Changes));
    assert_eq!(app.commit_files(), [main.clone(), new.clone()]);

    // 单独暂存新文件：成为新增的文件，移到「暂存的更改」；这时只提交暂存区里的它。
    app.press_commit(CommitTarget::StageFile(1, true));
    assert_eq!(file_state(&app, &new), Some(true));
    let status = app.git.status.clone().unwrap();
    assert!(status.entries.iter().all(|e| !e.untracked()));
    assert_eq!(app.commit_scope(), Some(CommitScope::Staged(1)));
    app.stage_paths(std::slice::from_ref(&new), false);

    // 取消询问：暂存区和仓库都不变。
    app.git.commit.message.set_text("全部提交");
    app.git_commit();
    let alert = app.overlays.alert.as_ref().unwrap();
    assert_eq!(alert.message, "要暂存全部更改并提交吗？");
    assert!(alert.detail.contains("未跟踪"), "{}", alert.detail);
    press_alert(&mut app, 1);
    assert_eq!(app.commit_scope(), Some(CommitScope::All(2)));

    // 确认：改动和未跟踪的文件一起提交。
    app.git_commit();
    press_alert(&mut app, 0);
    assert!(app.git.status.as_ref().unwrap().entries.is_empty());
    assert_eq!(app.commit_scope(), None);

    // 「提交并推送」只弹一个确认框。
    std::fs::write(&main, "fn main() { let pushed = 1; }\n").unwrap();
    app.git_refresh();
    app.git.commit.message.set_text("提交并推送");
    app.confirm_commit_and_push();
    let detail = &app.overlays.alert.as_ref().unwrap().detail;
    assert!(detail.contains("暂存全部"), "{detail}");
    press_alert(&mut app, 0);
    assert!(app.overlays.alert.is_none());
    assert!(head_main(&root).contains("let pushed = 1;"));

    // 勾选「不再询问」后写入配置，之后直接提交。
    std::fs::write(&main, "fn main() { let asked = 1; }\n").unwrap();
    app.git_refresh();
    app.git.commit.message.set_text("最后一次询问");
    app.git_commit();
    paint(&mut app);
    let alert = app.overlays.alert.as_ref().unwrap();
    let never = alert.parts.checkbox.unwrap();
    click(&mut app, (never.x + 4.0, never.y + 4.0));
    press_alert(&mut app, 0);
    assert_eq!(app.config.git_confirm_commit_all, Some(false));
    std::fs::write(&main, "fn main() { let direct = 1; }\n").unwrap();
    app.git_refresh();
    app.git.commit.message.set_text("直接提交");
    app.git_commit();
    assert!(app.overlays.alert.is_none());
    assert!(head_main(&root).contains("let direct = 1;"));

    // 没有任何更改时提示先暂存（暂存区视图没有勾选框）。
    app.git.commit.message.set_text("没有改动");
    let status = app.git.status.clone().unwrap();
    let hint = Some("请先暂存要提交的文件");
    assert_eq!(app.commit_blocker(&status).as_deref(), hint);
    app.git_commit();
    assert_eq!(app.status.message.as_deref(), hint);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn only_the_staged_lines_are_committed() {
    let dir = search_folder("git-partial-lines-staging");
    if !long_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir, false);
    app.git.commit.set_staging(true);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let root = app.git.root.clone().unwrap();
    let file = root.join("src/main.rs");
    let disk = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        disk.replace(
            "let value_5 = 500;\n",
            "let value_5 = 500;\nlet added_a = 1;\nlet added_b = 2;\n",
        ),
    )
    .unwrap();
    app.git_refresh();
    app.fetch_changes(&file, Target::Open);
    paint(&mut app);

    // 暂存 `added_b` 所在的那处改动，再把 `added_b` 这一行取消暂存；另一处改动不暂存。
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let line = text.lines().position(|l| l == "let added_b = 2;").unwrap();
    let hunk = view
        .hunks
        .iter()
        .position(|h| h.new.contains(&line))
        .unwrap();
    app.press_diff(DiffTarget::Include(hunk));
    assert_eq!(picks(&app)[hunk], winc_core::diff::Pick::Apply);
    app.press_diff(DiffTarget::IncludeLine(RIGHT, line));
    paint(&mut app);
    assert!(
        app.hits
            .diff
            .iter()
            .any(|(_, t)| *t == DiffTarget::IncludeLine(RIGHT, line))
    );
    assert!(matches!(picks(&app)[hunk], winc_core::diff::Pick::Lines(_)));
    assert_eq!(file_state(&app, &file), Some(false));
    let staged = staged_diff(&root);
    assert!(staged.contains("+let added_a = 1;") && !staged.contains("added_b"));

    app.git.commit.message.set_text("only added_a");
    app.git_commit();
    let head = head_main(&root);
    assert!(head.contains("let added_a = 1;"), "{head}");
    assert!(!head.contains("added_b"), "{head}");
    assert!(head.contains("let value_50 = 50;"), "{head}");
    // 没提交的行还在工作区里。
    assert!(std::fs::read_to_string(&file).unwrap().contains("added_b"));

    // 再暂存这一行：这处改动全部暂存。
    app.fetch_changes(&file, Target::Open);
    paint(&mut app);
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let line = text.lines().position(|l| l == "let added_b = 2;").unwrap();
    let hunk = view
        .hunks
        .iter()
        .position(|h| h.new.contains(&line))
        .unwrap();
    app.press_diff(DiffTarget::IncludeLine(RIGHT, line));
    assert_eq!(picks(&app)[hunk], winc_core::diff::Pick::Apply);
    assert!(staged_diff(&root).contains("+let added_b = 2;"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 暂存之后又修改的文件变为「部分」：改过的那处显示为部分暂存，新的改动未暂存，提交取暂存时
/// 的内容。
#[test]
fn a_file_edited_after_staging_is_partly_staged() {
    use winc_core::diff::Pick;
    let Some((mut app, root)) = git_app("git-stage-then-edit", true) else {
        return;
    };
    app.git.commit.set_staging(true);
    let file = root.join("src/main.rs");
    app.run_action(Action::ShowCommit);
    app.stage_paths(std::slice::from_ref(&file), true);
    assert_eq!(file_state(&app, &file), Some(true));

    let disk = std::fs::read_to_string(&file).unwrap();
    let edited = disk
        .replace("let value_5 = 500;", "let value_5 = 555;")
        .replace("let value_30 = 30;", "let value_30 = 3000;");
    std::fs::write(&file, edited).unwrap();
    app.git_refresh();
    assert_eq!(file_state(&app, &file), Some(false));

    // 三处改动：`value_5` 暂存后又改过，`value_30` 是新的改动，删掉的 `value_50` 已暂存。
    app.fetch_changes(&file, Target::Open);
    paint(&mut app);
    let now = picks(&app);
    assert!(matches!(now[0], Pick::Lines(_)), "{now:?}");
    assert_eq!(now[1..], [Pick::Skip, Pick::Apply]);

    app.git.commit.message.set_text("暂存时的内容");
    app.git_commit();
    let head = head_main(&root);
    assert!(head.contains("let value_5 = 500;") && head.contains("let value_30 = 30;"));
    assert!(!head.contains("let value_50 = 50;"));
    assert_eq!(file_state(&app, &file), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// 暂存区视图中回滚「更改」只放弃未暂存的更改，未跟踪的文件移到废纸篓；「暂存的更改」没有回滚
/// 按钮。
#[test]
fn rolling_back_changes_keeps_what_is_staged() {
    let Some((mut app, root)) = git_app("git-staging-group-rollback", false) else {
        return;
    };
    app.settings_toggle(Setting::GitStagingArea);
    app.trash = |path| std::fs::remove_file(path);
    let main = root.join("src/main.rs");
    let added = root.join("src/added.rs");
    let config = root.join("src/config.rs");
    let new = root.join("src/new.rs");
    let before_config = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&main, "staged\n").unwrap();
    std::fs::write(&added, "first\n").unwrap();
    git_in(&root, &["add", "src/main.rs", "src/added.rs"]);
    std::fs::write(&main, "staged\nnot staged\n").unwrap();
    std::fs::write(&added, "first\nsecond\n").unwrap();
    std::fs::write(&config, "pub struct Updated;\n").unwrap();
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let hover = |app: &mut App, group: CommitGroup| {
        let target = CommitTarget::Group(group);
        let rect = app
            .hits
            .commit
            .iter()
            .find(|(_, t)| *t == target)
            .unwrap()
            .0;
        app.on_mouse_move(rect.x + 40.0, rect.y + 4.0);
        paint(app);
    };
    let shown = |app: &App, target: CommitTarget| app.hits.commit.iter().any(|(_, t)| *t == target);

    hover(&mut app, CommitGroup::Staged);
    assert!(shown(&app, CommitTarget::GroupStage(CommitGroup::Staged)));
    assert!(!shown(&app, CommitTarget::GroupRevert(CommitGroup::Staged)));
    hover(&mut app, CommitGroup::Changes);
    assert!(shown(&app, CommitTarget::GroupStage(CommitGroup::Changes)));
    assert!(shown(&app, CommitTarget::GroupRevert(CommitGroup::Changes)));
    app.press_commit(CommitTarget::GroupRevert(CommitGroup::Changes));

    assert_eq!(std::fs::read_to_string(&main).unwrap(), "staged\n");
    assert_eq!(std::fs::read_to_string(&added).unwrap(), "first\n");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before_config);
    assert!(!new.exists());
    let diff = staged_diff(&root);
    assert!(
        diff.contains("+staged") && diff.contains("+first"),
        "{diff}"
    );
    let status = app.git.status.as_ref().unwrap();
    assert!(status.entries.iter().all(|e| e.unstaged.is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

mod split;

/// 暂存区视图中用 `>`、`<` 切换文件：从标签显示的那一行起算；只暂存了一部分的文件有两行，
/// 在「更改」一组里不会跳回「暂存的更改」；手动选了别的文件之后从新的位置起算。
#[test]
fn stepping_files_follows_the_shown_row_and_manual_selection() {
    let dir = search_folder("git-staging-stepping");
    if !make_repo(&dir) {
        return;
    }
    git_in(&dir, &["add", "src/main.rs"]);
    std::fs::write(dir.join("src/main.rs"), "fn main() { let later = 1; }\n").unwrap();
    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
    let mut app = app_with(&dir, false);
    app.git.commit.set_staging(true);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let root = app.git.root.clone().unwrap();
    let name = |path: &Path| {
        path.strip_prefix(&root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    };
    // 暂存的更改：src/main.rs；更改：a.txt、src/main.rs、src/new.rs。
    let rows: Vec<_> = (app.commit_file_rows().into_iter())
        .map(|(path, group)| (name(&path), group))
        .collect();
    let (staged, changes) = (CommitGroup::Staged, CommitGroup::Changes);
    assert_eq!(
        rows,
        [
            ("src/main.rs".to_owned(), Some(staged)),
            ("a.txt".to_owned(), Some(changes)),
            ("src/main.rs".to_owned(), Some(changes)),
            ("src/new.rs".to_owned(), Some(changes)),
        ]
    );
    let shown = |app: &App| {
        let doc = app.editor.active().unwrap();
        let view = doc.diff.as_deref().unwrap();
        let path = view.repo_path.as_deref().unwrap();
        (name(path), app.active_diff_kind())
    };
    let step = |app: &mut App, forward: bool| {
        let stepped = app.step_changed_file(forward);
        paint(app);
        stepped
    };
    let click_row = |app: &mut App, file: usize, nth: usize| {
        let rows: Vec<_> = (app.hits.commit.iter())
            .filter(|(_, t)| *t == CommitTarget::File(file))
            .map(|(rect, _)| *rect)
            .collect();
        let rect = rows[nth];
        click(app, (rect.x + 40.0, rect.y + 4.0));
        paint(app);
    };

    // 状态里的文件按路径排列：a.txt、src/main.rs、src/new.rs 是文件 0、1、2。点开「更改」里的
    // src/main.rs（文件 1 的第二行）。
    let main = ("src/main.rs".to_owned(), DiffKind::Unstaged);
    click_row(&mut app, 1, 1);
    assert_eq!(shown(&app), main);
    // 向后是「更改」里的 a.txt，不是上面一组的同名文件；向前是 src/new.rs。
    assert!(step(&mut app, false));
    assert_eq!(shown(&app), ("a.txt".to_owned(), DiffKind::Unstaged));
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), main);
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), ("src/new.rs".to_owned(), DiffKind::Unstaged));
    assert!(!step(&mut app, true), "已经是最后一个");

    // 从最后一个手动点开 a.txt，之后向前仍是「更改」里的 src/main.rs：不从上一次切换到的
    // src/new.rs 起算。
    click_row(&mut app, 0, 0);
    assert_eq!(shown(&app), ("a.txt".to_owned(), DiffKind::Unstaged));
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), main);

    // 「暂存的更改」里的 src/main.rs 向前是「更改」的 a.txt，向后没有了。
    click_row(&mut app, 1, 0);
    assert_eq!(shown(&app), ("src/main.rs".to_owned(), DiffKind::Staged));
    assert!(!step(&mut app, false));
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), ("a.txt".to_owned(), DiffKind::Unstaged));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 切换到打不开差异的文件（二进制）时标签保持原样，再切换即跳过它；标签的内容被别处换掉，
/// 或手动选了文件之后，这一记录不再适用。
#[test]
fn stepping_skips_a_file_without_a_diff_and_forgets_it_once_the_tab_changes() {
    let dir = search_folder("git-staging-stepping-binary");
    if !make_repo(&dir) {
        return;
    }
    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
    std::fs::write(dir.join("src/bin.dat"), [0u8, 1, 2, 0, 255]).unwrap();
    let mut app = app_with(&dir, false);
    app.git.commit.set_staging(true);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let root = app.git.root.clone().unwrap();
    let shown = |app: &App| {
        let view = app.editor.active().unwrap().diff.as_deref().unwrap();
        let path = view.repo_path.as_deref().unwrap();
        path.strip_prefix(&root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    };
    let step = |app: &mut App, forward: bool| {
        let stepped = app.step_changed_file(forward);
        paint(app);
        stepped
    };
    let click_row = |app: &mut App, file: usize| {
        let rect = (app.hits.commit.iter())
            .find(|(_, t)| *t == CommitTarget::File(file))
            .map(|(rect, _)| *rect)
            .unwrap();
        // 连续点同一处算双击（打开文件），清掉上一次点击。
        app.pointer.last_click = None;
        click(app, (rect.x + 40.0, rect.y + 4.0));
        paint(app);
    };

    // 文件按路径排列：a.txt、src/bin.dat、src/main.rs、src/new.rs。
    click_row(&mut app, 0);
    assert_eq!(shown(&app), "a.txt");
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), "a.txt", "二进制文件没有差异，标签不变");
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), "src/main.rs", "再切换跳过它");
    assert!(step(&mut app, false));
    assert_eq!(shown(&app), "src/main.rs");
    assert!(step(&mut app, false));
    assert_eq!(shown(&app), "a.txt");

    // 标签的内容被别处换掉（不经过切换）：从新显示的文件起算，不是从没能打开的那个起算。
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), "a.txt");
    app.git_preview_changes(&root.join("src/main.rs"));
    paint(&mut app);
    assert_eq!(shown(&app), "src/main.rs");
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), "src/new.rs");

    // 手动选回显示着的文件：同样从它起算，会再试一次那个二进制文件。
    click_row(&mut app, 0);
    assert_eq!(shown(&app), "a.txt");
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), "a.txt");
    click_row(&mut app, 0);
    assert!(step(&mut app, true));
    assert_eq!(shown(&app), "a.txt");
    let _ = std::fs::remove_dir_all(&dir);
}
