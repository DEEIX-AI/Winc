//! 提交视图中贮藏列表的测试。

use super::*;

/// 改动列表下面的储藏一组：默认收起；展开后每条一行。单击在储藏的预览标签里打开它的第一个文件，
/// 差异里的下一个文件在这条储藏的文件之间切换，一起收进去的未跟踪文件排在后面；悬停时的「应用」
/// 把改动放回工作区。
#[test]
fn stashes_are_listed_below_the_changes_and_open_their_files() {
    let Some((mut app, root)) = git_app("git-commit-stashes", false) else {
        return;
    };
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["commit", "-q", "-m", "base"]);
    std::fs::write(root.join("src/main.rs"), "fn main() { stashed(); }\n").unwrap();
    std::fs::write(root.join("notes.txt"), "draft\n").unwrap();
    git_in(&root, &["stash", "push", "-q", "-u", "-m", "试一下新写法"]);
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let stash = app.git.stashes[0].clone();
    assert_eq!(stash.branch(), Some("main"));
    assert_eq!(stash.parents.len(), 3);

    // 保存时只有标题一行，在列表下面。
    let parts = app.commit_parts();
    let section = parts.stashes.unwrap();
    assert_eq!(section.h, crate::app::git::commit::DRAWER_CLOSED);
    assert!(parts.list.bottom() <= section.y);
    assert!(!(app.hits.commit.iter()).any(|(_, t)| *t == CommitTarget::Stash(0)));
    app.press_commit(CommitTarget::Stashes);
    paint(&mut app);
    assert!((app.hits.commit.iter()).any(|(_, t)| *t == CommitTarget::Stash(0)));

    // 单击：两个文件，已跟踪的在前；预览标签里是第一个，标题显示储藏的名字。
    app.press_commit(CommitTarget::Stash(0));
    let view = app.git.commit.peek.clone().unwrap();
    let names: Vec<String> = (view.files.iter())
        .map(|(f, ..)| winc_editor::display_name(&f.path).into_owned())
        .collect();
    assert_eq!(names, ["main.rs", "notes.txt"]);
    assert!(view.files[1].1.is_none());
    let doc = app.editor.active().unwrap();
    assert!(doc.diff.is_some());
    assert_eq!(app.git.commit.peek_preview, Some(doc.id));
    assert!(doc.name().contains("stash@{0}"));
    assert!(app.diff_steps_files());
    // 下一个文件是一起收进去的未跟踪文件。
    app.step_diff_file(true);
    assert_eq!(app.git.commit.peek.as_ref().unwrap().at, 1);
    assert!(app.editor.active().unwrap().name().contains("notes.txt"));
    assert_eq!(app.next_peek_file(true), None);

    // 储藏那一行下面列出它的两个文件，点击第一个时预览标签切回该文件。
    use crate::app::StashLine;
    let lines = [StashLine::Stash(0), StashLine::File(0), StashLine::File(1)];
    assert_eq!(app.stash_lines(), lines);
    paint(&mut app);
    let section = app.commit_parts().stashes.unwrap();
    assert_eq!(
        section.h,
        3.0 * COMMIT_ROW + crate::app::git::commit::DRAWER_CLOSED
    );
    assert!((app.hits.commit.iter()).any(|(_, t)| *t == CommitTarget::StashFile(1)));
    app.press_commit(CommitTarget::StashFile(0));
    assert_eq!(app.git.commit.peek.as_ref().unwrap().at, 0);
    assert!(app.editor.active().unwrap().name().contains("main.rs"));

    // 再次点击这条储藏：文件收起，预览标签保留；再次点击时重新展开。
    app.press_commit(CommitTarget::Stash(0));
    assert_eq!(app.stash_lines(), [StashLine::Stash(0)]);
    assert!(app.editor.active().unwrap().name().contains("main.rs"));
    app.press_commit(CommitTarget::Stash(0));
    assert_eq!(app.stash_lines(), lines);
    // 关闭预览标签：文件不再列出。
    app.run_action(Action::CloseTab);
    paint(&mut app);
    assert_eq!(app.stash_lines(), [StashLine::Stash(0)]);

    // 「应用」：改动回到工作区，储藏还在。
    app.press_commit(CommitTarget::StashApply(0));
    app.git_refresh();
    assert!(root.join("notes.txt").exists());
    assert_eq!(app.git.stashes.len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn drop_all_stashes_confirms_the_list_and_leaves_a_new_stash() {
    let Some((mut app, root)) = git_app("git-drop-stashes", false) else {
        return;
    };
    let path = root.join("src/main.rs");
    let stash = |name: &str| {
        std::fs::write(&path, format!("{name}\n")).unwrap();
        git_in(&root, &["stash", "push", "-qm", name]);
    };
    for name in ["first", "second", "third"] {
        stash(name);
    }
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let (head, _) = app
        .hits
        .commit
        .iter()
        .find(|(_, target)| *target == CommitTarget::Stashes)
        .copied()
        .unwrap();
    app.on_mouse_move(head.x + 12.0, head.y + head.h / 2.0);
    paint(&mut app);
    let (button, _) = app
        .hits
        .commit
        .iter()
        .find(|(_, target)| *target == CommitTarget::StashDropAll)
        .copied()
        .unwrap();
    click(
        &mut app,
        (button.x + button.w / 2.0, button.y + button.h / 2.0),
    );
    assert_eq!(
        app.overlays.alert.as_ref().unwrap().message,
        winc_i18n::t!("git-stash-drop-all-confirm", count = 3)
    );

    git_in(&root, &["stash", "drop", "-q", "stash@{1}"]);
    stash("new");
    app.git_refresh();
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(app.git.stashes.len(), 1);
    assert!(app.git.stashes[0].message.ends_with("new"));

    app.confirm_drop_all_stashes();
    let other = search_folder("git-drop-stashes-other");
    assert!(make_repo(&other));
    let started = app.git.branch.started;
    app.git_set_root(Some(other));
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(app.git.branch.started, started);
    app.git_set_root(Some(root.clone()));
    assert_eq!(app.git.stashes.len(), 1);

    app.confirm_drop_all_stashes();
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.git.stashes.is_empty());
}
