//! 日志里提交菜单上改写历史的操作的测试：编辑提交说明、删除提交、撤销提交、推送此前所有提交。

use crate::app::git::form::FormKind;
use crate::app::git::rebase::RebaseMode;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::layout::DialogPart;

use super::rebase::{four_commits, rev, subjects};
use super::*;

/// 打开日志，在提交 `oid` 上弹出右键菜单，返回菜单里的命令及是否可用。
fn commit_menu(app: &mut App, oid: &str) -> Vec<(MenuCommand, bool)> {
    if app.editor.active().and_then(|d| d.log.as_deref()).is_none() {
        app.run_action(Action::GitShowLog);
    }
    paint(app);
    app.open_context_menu(MenuTarget::LogCommit(oid.to_owned()), (0.0, 0.0));
    menu_commands(app)
}

/// 编辑提交说明的对话框里信息框的内容；不是这个对话框时 panic。
fn reword_text(app: &App) -> String {
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    match &dialog.kind {
        FormKind::Rebase(form) => assert_eq!(form.mode, RebaseMode::Reword),
        _ => panic!("应当是编辑提交说明的对话框"),
    }
    dialog.name.text().to_owned()
}

/// 编辑 `HEAD` 的说明只改信息：暂存区里的更改留着；说明没变时不能保存。
#[test]
fn editing_the_head_message_keeps_staged_changes() {
    let Some((mut app, dir)) = four_commits("rewrite-reword-head") else {
        return;
    };
    std::fs::write(dir.join("a.txt"), "staged").unwrap();
    git_in(&dir, &["add", "a.txt"]);
    let head = rev(&dir, "HEAD");
    commit_menu(&mut app, &head);
    app.run_menu_command(MenuCommand::LogReword);
    paint(&mut app);
    assert_eq!(reword_text(&app), "d");
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert_eq!(dialog.focus, DialogPart::Branch);
    assert!(!app.form_plan(dialog).enabled);

    let field = &mut app.overlays.form_dialog.as_mut().unwrap().name;
    field.insert(" 改");
    // 回车换行，⌘回车保存。
    assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", false));
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .insert("\n正文");
    assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", true));
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(subjects(&dir), ["d 改", "c", "b", "a"]);
    let staged = Command::new("git")
        .arg("-C")
        .arg(&dir)
        .args(["diff", "--cached", "--name-only"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&staged.stdout).trim(), "a.txt");
}

/// 编辑更早的提交的说明：之后的提交重新应用，只有这一个的说明变了。
#[test]
fn editing_an_older_message_rebases_the_commits_after_it() {
    let Some((mut app, dir)) = four_commits("rewrite-reword-old") else {
        return;
    };
    commit_menu(&mut app, &rev(&dir, "HEAD~2"));
    app.run_menu_command(MenuCommand::LogReword);
    paint(&mut app);
    assert_eq!(reword_text(&app), "b");
    let field = &mut app.overlays.form_dialog.as_mut().unwrap().name;
    field.set_text("b 新的说明");
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(subjects(&dir), ["d", "c", "b 新的说明", "a"]);
}

/// 删除提交：确认后去掉它，之后的提交保留；仓库里唯一的提交不能删。
#[test]
fn dropping_a_commit_keeps_the_ones_after_it() {
    let Some((mut app, dir)) = four_commits("rewrite-drop") else {
        return;
    };
    let c = rev(&dir, "HEAD~1");
    commit_menu(&mut app, &c);
    app.run_menu_command(MenuCommand::LogDropCommit);
    paint(&mut app);
    assert_eq!(subjects(&dir), ["d", "b", "a"]);
    assert!(!dir.join("c.txt").exists() && dir.join("d.txt").exists());
}

/// 按住 `Shift` 选中连续的几个提交，压缩成一个：说明预填它们的说明（从早到晚），编辑后变基，
/// 之后的提交保留；不连续的提交不压缩；`⌘` 单击拆开选中的一段后，它不再是一段。
#[test]
fn squashing_selected_commits_folds_them_into_one() {
    use crate::app::git::log::LogTarget;
    let Some((mut app, dir)) = four_commits("rewrite-squash-range") else {
        return;
    };
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    let row = |app: &App, subject: &str| {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        view.commits
            .iter()
            .position(|c| c.subject == subject)
            .unwrap()
    };
    app.press_log(LogTarget::Row(row(&app, "c")));
    app.pointer.modifiers = ModifiersState::SHIFT;
    app.press_log(LogTarget::Row(row(&app, "b")));
    app.pointer.modifiers = ModifiersState::empty();
    let oids = vec![rev(&dir, "HEAD~1"), rev(&dir, "HEAD~2")];
    let at = app
        .hits
        .log
        .iter()
        .find(|(_, t)| *t == LogTarget::Row(row(&app, "b")));
    let at = at.map(|(r, _)| (r.x + 10.0, r.y + 5.0)).unwrap();
    assert_eq!(app.log_range_context_target(at.0, at.1), Some(oids.clone()));
    app.open_context_menu(MenuTarget::LogCommits(oids), (0.0, 0.0));
    let menu = [
        (MenuCommand::LogCherryPick, false),
        (MenuCommand::LogSquashCommits, true),
        (MenuCommand::LogCompareCommits, true),
    ];
    assert_eq!(menu_commands(&app), menu);
    app.run_menu_command(MenuCommand::LogSquashCommits);
    paint(&mut app);
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert_eq!(dialog.name.text(), "b\n\nc");

    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("b 和 c");
    assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", true));
    assert_eq!(subjects(&dir), ["d", "b 和 c", "a"]);
    assert!(dir.join("b.txt").exists() && dir.join("c.txt").exists());

    app.start_squash_commits(vec![rev(&dir, "HEAD"), rev(&dir, "HEAD~2")]);
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(subjects(&dir), ["d", "b 和 c", "a"]);

    let range = |app: &App| app.log_view().and_then(|v| v.selected_range());
    app.press_log(LogTarget::Row(row(&app, "d")));
    app.pointer.modifiers = ModifiersState::SHIFT;
    app.press_log(LogTarget::Row(row(&app, "a")));
    assert!(range(&app).is_some());
    app.pointer.modifiers = command_modifiers();
    app.press_log(LogTarget::Row(row(&app, "b 和 c")));
    app.pointer.modifiers = ModifiersState::empty();
    assert_eq!(range(&app), None);
}
