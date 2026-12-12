//! 标签栏的测试：按序号与最近使用切换、拖动调整顺序、把未命名文档拖到文件树上另存、多选与关闭、
//! 双击关闭、窗口变窄时留住当前标签，以及图片和 SVG 的预览标签。

use super::*;

/// Return a point in the tab body, away from its close button.
fn tab_point(app: &App, index: usize) -> (f32, f32) {
    let rect = app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab;
    (rect.x + 40.0, rect.y + rect.h / 2.0)
}

#[test]
fn close_button_position_changes_and_both_positions_close_the_tab() {
    for left in [false, true] {
        let mut app = blank_app(false);
        app.new_file();
        if left {
            app.settings_toggle(Setting::TabCloseLeft);
        }
        paint(&mut app);
        let hit = app.hits.tabs.iter().find(|hit| hit.index == 0).unwrap();
        if left {
            assert_eq!(hit.close.x, hit.tab.x + 6.0);
        } else {
            assert_eq!(hit.close.right(), hit.tab.right() - 6.0);
        }
        let (x, y) = (hit.close.x + 8.0, hit.close.y + 8.0);
        click(&mut app, (x, y));
        assert_eq!(app.editor.tab_count(), 0);
    }
}

/// 未命名文档的标签拖到文件树中的目录上松开：在该目录中插入填好名字的输入行，确认后文档保存为
/// 该目录中的新文件，仍是原来的标签。
#[test]
fn dropping_an_untitled_tab_on_a_folder_saves_it_there() {
    let dir = search_folder("tabs-save-drop");
    let mut app = app_with(&dir, false);
    app.new_file();
    app.run(winc_editor::Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    paint(&mut app);
    let (x, y) = tab_point(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    let (x, y) = tree_row_center(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_up(MouseButton::Left);
    let src = dir.join("src");
    let input = app.panels.name_input.as_ref().unwrap();
    assert_eq!((&input.dir, input.field.text()), (&src, "untitled.txt"));

    app.submit_name_input();
    let path = src.join("untitled.txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "draft");
    let doc = app.editor.document(id).unwrap();
    assert_eq!(doc.path.as_deref(), Some(path.as_path()));
    assert!(!doc.is_dirty());
    assert_eq!(app.editor.tab_count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn emptied_drafts_close_without_a_save_prompt() {
    use crate::keymap::Action;

    for action in [
        Action::CloseTab,
        Action::CloseAllTabs,
        Action::CloseWindow,
        Action::Quit,
    ] {
        let mut app = blank_app(false);
        app.config.hot_exit = Some(false);
        app.new_file();
        app.run(Command::Insert("草稿".into()));
        assert!(app.editor.active().unwrap().is_dirty());
        app.run(Command::SelectAll);
        app.run(Command::Backspace { word: false });
        assert!(!app.editor.active().unwrap().is_dirty());
        assert!(app.run_action(action));
        assert!(app.closing.prompt.is_none(), "{action:?}");
        assert!(app.editor.documents.is_empty() || app.closing.quit_requested);
    }
}

/// 开启「关闭标签页时放弃修改」后关闭标签不询问、不写盘，退出仍然询问。
#[test]
fn closing_a_tab_discards_edits_only_when_enabled() {
    let dir = sample_folder("close-discard");
    let file = dir.join("a.txt");
    std::fs::write(&file, "a\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.close_without_saving = Some(true);
    app.config.hot_exit = Some(false);
    app.run(winc_editor::Command::Insert("x".into()));
    app.close_tab(app.editor.active.unwrap());
    assert!(app.closing.prompt.is_none() && app.editor.documents.is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\n");

    app.open_path(&file);
    app.run(winc_editor::Command::Insert("x".into()));
    app.request_close(crate::app::lifecycle::closing::CloseRequest::Quit);
    assert!(app.closing.prompt.is_some() && !app.closing.quit_requested);
    let _ = std::fs::remove_dir_all(&dir);
}
