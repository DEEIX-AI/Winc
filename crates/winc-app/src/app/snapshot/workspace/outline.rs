//! 文件视图底部大纲的测试：展开、收起与调整高度，符号树与层级、光标所在符号的高亮、收起与
//! 展开符号、收起状态的记忆、点击与键盘跳转、编辑后的延迟刷新，以及没有符号时的说明。

use std::time::Instant;

use super::*;
use crate::app::workspace::outline::OUTLINE_DELAY;
use crate::app::{OutlineEmpty, OutlineTarget};
use crate::keymap::Action;

/// 一个类带两个方法，后面是两个顶层函数；方法的行号分别是 1、4，函数是 8、12。
const PYTHON: &str = "class Path:
    def resolve(self):
        pass

    def parent(self):
        pass


def load_config():
    pass


def main():
    pass
";

/// 打开写有 [`PYTHON`] 的 `tool.py`，按 `⌘7` 展开大纲。
fn outline_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let file = dir.join("tool.py");
    std::fs::write(&file, PYTHON).unwrap();
    let mut app = app_with(&file, dark);
    app.run_action(Action::ShowOutline);
    paint(&mut app);
    (app, dir)
}

/// 各行的符号名，按列出的顺序。
fn row_names(app: &App) -> Vec<String> {
    let rows = app.outline_rows();
    rows.iter()
        .map(|&i| app.panels.outline.items[i].name.clone())
        .collect()
}

/// 符号按层级排成树，方法在类下面；光标所在的符号高亮，移动光标后高亮跟着变。
#[test]
fn the_outline_lists_symbols_as_a_tree_and_follows_the_caret() {
    let (mut app, dir) = outline_app("outline-tree", false);
    assert_eq!(app.focus, Focus::Outline);
    let tree: Vec<(&str, usize)> = (app.panels.outline.items.iter())
        .map(|s| (s.name.as_str(), s.depth))
        .collect();
    assert_eq!(
        tree,
        [
            ("Path", 0),
            ("resolve", 1),
            ("parent", 1),
            ("load_config", 0),
            ("main", 0)
        ]
    );
    assert_eq!(row_names(&app).len(), 5);

    // 光标在 `parent` 的方法体里：高亮 `parent`。
    app.go_to(5, 4, 0);
    paint(&mut app);
    let rows = app.outline_rows();
    assert_eq!(app.outline_highlight(&rows), Some(2));
    // 收起 `Path` 后，光标所在的方法被挡住，高亮落在 `Path` 上。
    app.press_outline(OutlineTarget::Arrow(0));
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);
    app.panels.outline.selected = None;
    let rows = app.outline_rows();
    assert_eq!(app.outline_highlight(&rows), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 点击一行跳转到该符号并选中名字，焦点交给编辑区；点击箭头只收起、展开；标题行右端的按钮
/// 全部折叠或全部展开。
#[test]
fn clicking_the_outline_jumps_and_folds() {
    let (mut app, dir) = outline_app("outline-click", false);
    let find = |app: &App, target| {
        app.hits
            .outline
            .iter()
            .find(|(_, t)| *t == target)
            .unwrap()
            .0
    };

    let row = find(&app, OutlineTarget::Row(3));
    click(&mut app, (row.x + row.w / 2.0, row.y + row.h / 2.0));
    paint(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head).0, 8);
    let (from, to) = (doc.selection.anchor, doc.selection.head);
    assert_eq!(
        doc.text_range(from.min(to), from.max(to)).as_deref(),
        Some("load_config")
    );

    let arrow = find(&app, OutlineTarget::Arrow(0));
    click(&mut app, (arrow.x + arrow.w / 2.0, arrow.y + arrow.h / 2.0));
    paint(&mut app);
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);
    assert_eq!(app.focus, Focus::Outline);

    // 唯一有下级的符号已收起，按钮是「全部展开」。
    assert!(!app.outline_any_expanded());
    let fold = find(&app, OutlineTarget::FoldAll);
    click(&mut app, (fold.x + fold.w / 2.0, fold.y + fold.h / 2.0));
    paint(&mut app);
    assert_eq!(row_names(&app).len(), 5);
    app.press_outline(OutlineTarget::FoldAll);
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 收起状态按文件记录：关闭标签后重新打开仍保持收起；状态随目录的现场保存，重新打开目录后
/// 恢复；全部展开后现场中不再记录该文件。
#[test]
fn folded_symbols_are_remembered_across_tabs_and_sessions() {
    let (mut app, dir) = outline_app("outline-remember", false);
    let file = app.editor.active().unwrap().path.clone().unwrap();
    app.press_outline(OutlineTarget::Arrow(0));
    paint(&mut app);
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);

    app.run_action(Action::CloseTab);
    paint(&mut app);
    app.open_path(&file);
    paint(&mut app);
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);

    app.remember_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let state = app.state.clone();
    let session = state.session_for(&root).unwrap();
    assert_eq!(session.outline, [(file.clone(), vec!["Path".to_owned()])]);

    // 模拟重新启动：新的界面从保存的现场读入收起状态。
    let mut again = blank_app(false);
    again.state = state;
    again.open_path(&dir);
    again.open_path(&file);
    again.run_action(Action::ShowOutline);
    paint(&mut again);
    assert_eq!(row_names(&again), ["Path", "load_config", "main"]);

    // 展开后，现场中不再记录该文件。
    again.press_outline(OutlineTarget::Arrow(0));
    again.remember_session();
    assert!(again.state.session_for(&root).unwrap().outline.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 后台读取的文件：读完之前不提取（此时内容为空），读完后列出符号。读完后文档的版本号不变，
/// 不能据此判定内容没有变化。
#[test]
fn a_file_read_in_the_background_lists_its_symbols_once_read() {
    let (mut app, dir) = outline_app("outline-loading", false);
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "# Title\n\n## Usage\n").unwrap();
    let index = app.editor.open_tab(&notes);
    let job = app.editor.begin_load(index).unwrap();
    let id = job.id();
    let ticket = app.disk.loads.tickets.issue(id);
    paint(&mut app);
    assert!(app.editor.active().unwrap().is_pending());
    assert_ne!(app.panels.outline.empty, Some(OutlineEmpty::NoSymbols));

    app.disk
        .loads
        .results
        .0
        .send((id, ticket, job.run()))
        .unwrap();
    app.poll_loads();
    paint(&mut app);
    assert!(!app.editor.active().unwrap().is_pending());
    let names: Vec<&str> = app
        .panels
        .outline
        .items
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["Title", "Usage"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 编辑后不立即重新提取：等 `OUTLINE_DELAY` 内没有新的修改才提取，连续输入时不逐键重算。
#[test]
fn edits_refresh_the_outline_after_a_pause() {
    let (mut app, dir) = outline_app("outline-edit", false);
    app.go_to(0, 0, 0);
    app.run(winc_editor::Command::Insert(
        "def first():\n    pass\n\n".into(),
    ));
    let now = Instant::now();
    let due = app.sync_outline(now);
    assert!(due.is_some_and(|due| due > now));
    assert_eq!(app.panels.outline.items.len(), 5);
    assert_eq!(app.sync_outline(now + OUTLINE_DELAY), None);
    assert_eq!(app.panels.outline.items.len(), 6);
    assert_eq!(app.panels.outline.items[0].name, "first");
    let _ = std::fs::remove_dir_all(&dir);
}
