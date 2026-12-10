//! 改动标记的测试：行号栏与概览标尺上的标记、回滚、跳转，以及关闭标签时释放。

use super::*;

#[test]
fn closing_a_tab_lets_go_of_its_blame_and_change_marks() {
    let Some((mut app, root)) = git_app("git-close-tab", false) else {
        return;
    };
    app.open_path(&root.join("src/main.rs"));
    paint(&mut app);
    assert!(app.run_action(Action::GitBlame));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    let (id, path) = (doc.id, doc.path.clone().unwrap());
    assert!(app.git.blame.is_on(id) && app.blame_of(id).is_some());
    assert!(!app.git.changes.hunks(id).is_empty());
    assert!(app.git.changes.base(&path).is_some());

    // 关闭标签后逐行追溯、改动标记和 `HEAD` 中的内容都要释放，不保留到会话结束。
    app.remove_tabs(&[id]);
    assert!(!app.git.blame.is_on(id) && app.blame_of(id).is_none());
    assert!(app.git.changes.hunks(id).is_empty());
    assert!(app.git.changes.base(&path).is_none());
    let _ = std::fs::remove_dir_all(&root);
}

/// 不在仓库中的文件：默认不标；开启「标记未保存的修改」后与已保存的版本比较，修改、删除、新增的
/// 行都有标记，卡片可以回滚；没有未保存的修改（撤销回去、保存之后）时不标，保存后按新的版本比较。
#[test]
fn unsaved_changes_are_marked_against_the_saved_version_when_turned_on() {
    let dir = sample_folder("unsaved-marks");
    let path = dir.join("notes.txt");
    let text: String = (0..20).map(|i| format!("line {i}\n")).collect();
    std::fs::write(&path, &text).unwrap();
    let mut app = app_with(&path, false);
    let settle = |app: &mut App| {
        paint(app);
        paint(app);
    };
    let edit_at = |app: &mut App, line: usize, inserted: &str| {
        let pos = app.editor.active().unwrap().text().line_start(line);
        app.select(pos, pos);
        app.run(winc_editor::Command::Insert(inserted.into()));
        settle(app);
    };
    settle(&mut app);
    let id = app.editor.active().unwrap().id;
    let hunks = |app: &App| app.git.changes.hunks(id).to_vec();

    edit_at(&mut app, 2, "x");
    assert!(hunks(&app).is_empty());
    assert!(!app.switch_on(Setting::UnsavedChanges));
    app.settings_toggle(Setting::UnsavedChanges);
    assert!(app.switch_on(Setting::UnsavedChanges));
    assert_eq!(app.config.mark_unsaved_changes, Some(true));
    settle(&mut app);
    let found = hunks(&app);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].old.clone(), found[0].new.clone()), (2..3, 2..3));
    assert!(app.git.changes.against_saved(id));

    // 新增一行、删掉最后一行：各是一处改动。
    edit_at(&mut app, 10, "added\n");
    let end = app.editor.active().unwrap().text().end_pos();
    let last = app.editor.active().unwrap().text().line_start(20);
    app.select(last, end);
    app.run(winc_editor::Command::Insert(String::new()));
    settle(&mut app);
    let found = hunks(&app);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[1].old.is_empty() && found[2].new.is_empty());

    // 卡片：说明是已保存的版本；回滚第一处，第 3 行恢复为已保存的内容。
    app.select(0, 0);
    app.editor.active_mut().unwrap().scroll_line = 0.0;
    settle(&mut app);
    let l = app.layout;
    let (x, y) = (
        crate::app::mark_x(l.gutter, true) + 1.0,
        l.text.y + 2.5 * app.fonts.line_height,
    );
    assert_eq!(app.hover_at(x, y), Hover::ChangeMark(0));
    click(&mut app, (x, y));
    assert!(app.git.changes.popup.is_some());
    app.press_change(ChangeTarget::Revert);
    settle(&mut app);
    let now = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap();
    assert!(now.starts_with("line 0\nline 1\nline 2\n"), "{now}");
    assert_eq!(hunks(&app).len(), 2);

    // 撤销回已保存的内容：没有未保存的修改，不标。
    while app.editor.active().unwrap().is_dirty() {
        app.run(winc_editor::Command::Undo);
    }
    settle(&mut app);
    assert!(hunks(&app).is_empty());

    // 保存之后不标；再改，按新保存的版本比较。
    edit_at(&mut app, 0, "y");
    assert_eq!(hunks(&app).len(), 1);
    assert!(app.run_action(Action::Save));
    settle(&mut app);
    assert!(!app.editor.active().unwrap().is_dirty());
    assert!(hunks(&app).is_empty());
    edit_at(&mut app, 5, "z");
    let found = hunks(&app);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].new, 5..6);

    // 关掉设置：不再标。
    app.settings_toggle(Setting::UnsavedChanges);
    settle(&mut app);
    assert!(hunks(&app).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
