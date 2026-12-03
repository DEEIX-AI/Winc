//! 文件树的测试：放不下的名称、横向滚动、新建条目的输入行、工具栏、固定在顶部的目录，
//! 紧凑目录，以及在终端中打开。

use super::*;

mod rows;

#[test]
fn big_tree_does_not_steal_clicks_from_the_editor() {
    // 文件多到文件树出现竖直滑块时，在编辑区点击或拖选，都不能被当作拖动文件树的滚动条。
    let dir = sample_folder("big-tree");
    let code: String = (0..50).map(|i| format!("line {i}\n")).collect();

    for i in 0..80 {
        std::fs::write(dir.join(format!("file{i:02}.txt")), &code).unwrap();
    }

    let mut app = app_with(&dir.join("file00.txt"), false);
    paint(&mut app);
    let tree = app.layout.tree;
    let rows = app.editor.workspace.as_ref().unwrap().rows().len();
    assert!(scrollbar_thumb(tree, 0.0, (rows as f32 + 1.0) * TREE_ROW).is_some());
    let scroll = app.panels.tree.scroll;

    // 在编辑区第 3 行按下、拖到第 6 行：选中文本，文件树不滚动。
    let text = app.layout.text;
    let line_height = app.fonts.line_height;
    let line_y = |line: f32| text.y + line * line_height + line_height / 2.0;
    app.on_mouse_move(text.x + 40.0, line_y(2.0));
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(text.x + 40.0, line_y(5.0));
    app.on_mouse_up(MouseButton::Left);

    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.panels.tree.scroll, scroll);
    let doc = app.editor.active().unwrap();
    assert!(doc.selection.to() > doc.selection.from());

    // 状态栏同样如此：从状态栏按下并拖到文件树区域，文件树不滚动。
    app.on_mouse_move(text.x + 40.0, app.layout.status.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(text.x + 40.0, tree.y + 4.0);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.panels.tree.scroll, scroll);

    // 文件树自己的滚动条仍可正常拖动。
    let thumb = scrollbar_thumb(tree, scroll, (rows as f32 + 1.0) * TREE_ROW).unwrap();
    app.on_mouse_move(thumb.x + 3.0, thumb.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(thumb.x + 3.0, thumb.y + 200.0);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panels.tree.scroll > scroll);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tree_tools_create_a_file_and_collapse_folders() {
    let dir = sample_folder("tools");
    let mut app = app_with(&dir.join("a.txt"), false);
    paint(&mut app);

    let button = |app: &App, tool: TreeTool| {
        app.hits
            .tree_tools
            .iter()
            .find(|(_, t)| *t == tool)
            .map(|(r, _)| *r)
            .unwrap()
    };

    // 新建文件：输入名称并回车，文件被创建并打开。
    let new_file = button(&app, TreeTool::NewFile);
    app.on_mouse_move(new_file.x + 4.0, new_file.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.panels.name_input.as_ref().map(|e| e.kind),
        Some(EntryKind::File)
    ));
    app.edit_field(|f| f.insert("deep/hello.rs"));
    app.submit_prompt();
    assert!(dir.join("deep/hello.rs").exists());
    assert_eq!(app.editor.active().unwrap().name(), "hello.rs");
    assert!(app.panels.name_input.is_none());

    // 新建目录：创建在选中文件所在的目录中（`hello.rs` 在 `deep` 里），焦点留在文件树。
    paint(&mut app);
    let new_folder = button(&app, TreeTool::NewFolder);
    app.on_mouse_move(new_folder.x + 4.0, new_folder.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.edit_field(|f| f.insert("docs"));
    app.submit_prompt();
    assert!(dir.join("deep/docs").is_dir());
    assert_eq!(app.focus, Focus::Tree);

    // 点击「刷新」后文件树仍然存在，没有报错。
    let refresh = button(&app, TreeTool::Refresh);
    app.on_mouse_move(refresh.x + 4.0, refresh.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.editor.workspace.is_some());

    // 全部折叠：只剩根目录下的行；选中的文件被收起时，改为选中包含它的最外层目录。
    let collapse = button(&app, TreeTool::CollapseAll);
    app.on_mouse_move(collapse.x + 4.0, collapse.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    let ws = app.editor.workspace.as_ref().unwrap();
    assert!(ws.rows().iter().all(|e| e.depth == 0));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 创建嵌套目录测试用的目录并返回其路径。
///
/// `src` 与 `src/core` 两层目录各有 30 个文件，展开后比文件树高很多；
/// `src` 中 `core` 之前还有一个收起的目录 `api`。
pub(in crate::app::snapshot) fn nested_folder(name: &str) -> PathBuf {
    let dir = sample_folder(name);
    for i in 0..30 {
        std::fs::write(dir.join(format!("src/aa_{i:02}.rs")), "x").unwrap();
    }
    std::fs::create_dir_all(dir.join("src/api")).unwrap();
    std::fs::write(dir.join("src/api/a.rs"), "x").unwrap();
    std::fs::create_dir_all(dir.join("src/core")).unwrap();
    for i in 0..30 {
        std::fs::write(dir.join(format!("src/core/m_{i:02}.rs")), "x").unwrap();
    }
    dir
}

/// 展开 `src` 和 `src/core`，返回这两个目录在文件树中的行号（从 0 起）。
///
/// # Panics
///
/// 文件树中没有这两个目录时 panic，调用方须先用 [`nested_folder`] 建目录。
pub(in crate::app::snapshot) fn expand_nested(app: &mut App) -> (usize, usize) {
    let src = row_of(app, "src");
    app.set_dir_expanded(src, Some(true));
    let core = row_of(app, "core");
    app.set_dir_expanded(core, Some(true));
    paint(app);
    (src, core)
}

#[test]
fn double_clicking_below_the_tree_creates_a_file_in_the_root() {
    let dir = nested_folder("blank-double-click");
    let mut app = app_with(&dir, false);
    let (src, core) = expand_nested(&mut app);
    let tree = app.layout.tree;

    // 选中 `core` 中的一个文件，再滚到底：最后一行下方还留有一行空白。
    app.editor.workspace.as_mut().unwrap().selected = Some(core + 3);
    app.panels.tree.scroll = 1e6;
    paint(&mut app);
    // 点在空白行的上半部分，避开底边横向滚动条的点击范围（`SCROLLBAR_HIT`）。
    let blank = (tree.x + 80.0, tree.bottom() - TREE_ROW + 4.0);
    assert!(app.tree_blank_at(blank.1));
    assert!(!app.tree_blank_at(tree.y + 5.0));

    // 单击空白处只是取消选中，不选中任何一项。
    click(&mut app, blank);
    assert_eq!(app.editor.workspace.as_ref().unwrap().selected, None);
    assert!(app.panels.name_input.is_none());

    // 双击：在根目录插入一行输入名称的输入行，并滚动到该行。
    app.pointer.last_click = None;
    double_click(&mut app, blank);
    let input = app.panels.name_input.as_ref().unwrap();
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    assert_eq!((&input.dir, input.index, input.depth), (&root, 0, 0));
    assert_eq!(app.focus, Focus::Prompt);
    paint(&mut app);
    assert!(app.name_input_rect().is_some());

    app.panels
        .name_input
        .as_mut()
        .unwrap()
        .field
        .set_text("新文件.txt");
    app.submit_name_input();
    assert!(dir.join("新文件.txt").is_file());
    assert!(!dir.join("src/core/新文件.txt").exists());

    // 在行上双击时行为不变：目录先展开再收起，不新建文件。
    app.pointer.last_click = None;
    let row = (tree.x + 80.0, app.tree_row_top(src) + 5.0);
    app.panels.tree.scroll = 0.0;
    paint(&mut app);
    let row = (row.0, app.tree_row_top(src) + 5.0);
    double_click(&mut app, row);
    assert!(app.panels.name_input.is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn open_in_terminal_goes_to_the_folder_of_what_is_selected() {
    let dir = search_folder("terminal");
    let mut app = app_with(&dir, false);
    let root = app.editor.root().unwrap().to_path_buf();

    // 没有打开的文件：使用打开的目录。
    app.run_action(crate::keymap::Action::OpenInTerminal);
    assert_eq!(app.opened_terminal.as_deref(), Some(root.as_path()));

    // 已有打开的文件：使用该文件所在的目录。
    app.open_path(&root.join("src/main.rs"));
    app.run_action(crate::keymap::Action::OpenInTerminal);
    assert_eq!(
        app.opened_terminal.as_deref(),
        Some(root.join("src").as_path())
    );

    // 在文件树中右键一个目录：使用该目录本身。
    app.run_tree_command(MenuCommand::OpenInTerminal, Some(root.join("src")));
    assert_eq!(
        app.opened_terminal.as_deref(),
        Some(root.join("src").as_path())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 打开含 `src/main/java/{a,b}` 的目录，展开 `src`，并绘制一帧。
fn compact_app(name: &str) -> (App, PathBuf, usize) {
    let dir = sample_folder(name);
    let root = dir.join("project");
    std::fs::create_dir_all(root.join("src/main/java/a")).unwrap();
    std::fs::create_dir_all(root.join("src/main/java/b")).unwrap();
    let mut app = app_with(&root, true);
    let root = app.editor.root().unwrap().to_path_buf();
    let row = row_of(&app, "src");
    let ws = app.editor.workspace.as_mut().unwrap();
    ws.toggle(row);
    ws.select(None);
    paint(&mut app);
    (app, root, row)
}

/// 返回第 `row` 行里合并显示的目录 `path` 的中点横坐标。
fn segment_x(app: &App, row: usize, path: &Path) -> f32 {
    app.hits
        .tree_segments
        .iter()
        .find(|(index, .., p)| *index == row && p == path)
        .map(|(_, left, right, _)| (left + right) / 2.0)
        .unwrap()
}

#[test]
fn option_clicking_a_folder_expands_and_collapses_it_all_the_way() {
    let dir = sample_folder("recursive-click");
    let root = dir.join("project");
    std::fs::create_dir_all(root.join("a/b/c")).unwrap();
    std::fs::create_dir_all(root.join("a/d/e")).unwrap();
    std::fs::create_dir_all(root.join("other")).unwrap();
    let mut app = app_with(&root, true);
    paint(&mut app);
    let row = row_of(&app, "a");
    let click = |app: &mut App, modifiers| {
        let (x, y) = tree_row_center(app, row);
        app.pointer.modifiers = modifiers;
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
        paint(app);
    };
    let labels = |app: &App| -> Vec<String> {
        let ws = app.editor.workspace.as_ref().unwrap();
        ws.rows().iter().map(|e| e.label().into_owned()).collect()
    };
    let alt = winit::keyboard::ModifiersState::ALT;

    // 一次展开到底，单子目录仍然合并。
    click(&mut app, alt);
    assert_eq!(labels(&app), ["a", "b/c", "d/e", "other"]);

    // 再按 `⌥` 单击全部收起，之后普通单击只展开一层。
    click(&mut app, alt);
    assert_eq!(labels(&app), ["a", "other"]);
    click(&mut app, winit::keyboard::ModifiersState::empty());
    assert_eq!(labels(&app), ["a", "b", "d", "other"]);
}

/// 在文件树中单击（`clicks` 为 2 时双击）名为 `name` 的文件，之后画一帧。
fn click_tree_file(app: &mut App, root: &Path, name: &str, clicks: usize) {
    let ws = app.editor.workspace.as_ref().unwrap();
    let row = ws
        .rows()
        .iter()
        .position(|e| e.path == root.join(name))
        .unwrap();
    let (x, y) = (
        app.layout.tree.x + 60.0,
        app.tree_row_top(row) + TREE_ROW / 2.0,
    );
    // 与上一次单击无关：快速连续的测试步骤不被当成双击。
    app.pointer.last_click = None;
    for _ in 0..clicks {
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
    }
    paint(app);
}

#[cfg(unix)]
#[test]
fn the_tree_reveals_the_spelling_used_to_open_a_file() {
    let dir = sample_folder("symlink-reveal");
    let target = dir.join("a.txt");
    let link = dir.join("b.txt");
    let other = dir.join("short.rs");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let selected = |app: &App| {
        let ws = app.editor.workspace.as_ref().unwrap();
        ws.selected_entry().map(|entry| entry.path.clone())
    };

    click_tree_file(&mut app, &dir, "b.txt", 1);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(target.as_path()));
    assert_eq!(selected(&app).as_ref(), Some(&link));
    let id = doc.id;

    app.open_path(&other);
    assert_eq!(selected(&app).as_ref(), Some(&other));
    app.activate_tab(app.editor.index_of(id).unwrap());
    assert_eq!(selected(&app).as_ref(), Some(&link));

    app.set_sidebar_view(SidebarView::Search);
    app.editor.workspace.as_mut().unwrap().select(None);
    app.set_sidebar_view(SidebarView::Files);
    assert_eq!(selected(&app).as_ref(), Some(&link));

    app.editor.workspace.as_mut().unwrap().select(None);
    app.locate_active_in_tree();
    assert_eq!(selected(&app).as_ref(), Some(&link));

    let tabs = app.editor.tab_count();
    click_tree_file(&mut app, &dir, "a.txt", 1);
    assert_eq!(app.editor.active().unwrap().id, id);
    assert_eq!(app.editor.tab_count(), tabs);
    assert_eq!(selected(&app).as_ref(), Some(&target));
    click_tree_file(&mut app, &dir, "b.txt", 1);
    assert_eq!(app.editor.active().unwrap().id, id);
    assert_eq!(selected(&app).as_ref(), Some(&link));

    // 用键盘打开文件树中选中的行，同样改用该行的写法。
    let ws = app.editor.workspace.as_mut().unwrap();
    let row = ws.rows().iter().position(|e| e.path == target);
    ws.select(row);
    app.run_action(crate::keymap::Action::OpenSelected);
    assert_eq!(app.editor.active().unwrap().id, id);
    assert_eq!(selected(&app).as_ref(), Some(&target));
    click_tree_file(&mut app, &dir, "b.txt", 1);

    std::fs::remove_file(&link).unwrap();
    app.locate_active_in_tree();
    assert_eq!(selected(&app).as_ref(), Some(&target));
    std::os::unix::fs::symlink(&other, &link).unwrap();
    app.locate_active_in_tree();
    assert_eq!(selected(&app).as_ref(), Some(&target));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 回归：文件内的跳转以文档路径重新打开当前文件，不应改变文件树中选中的链接。
#[cfg(unix)]
#[test]
fn jumping_inside_a_file_opened_through_a_link_keeps_the_link_selected() {
    let dir = sample_folder("symlink-jump");
    let target = dir.join("usage.py");
    std::fs::write(&target, "def run():\n    total = 1\n    return total\n").unwrap();
    let link = dir.join("usage-link.py");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    click_tree_file(&mut app, &dir, "usage-link.py", 1);

    // 光标在局部变量的定义上，只有一处用法：直接跳到该用法（以文档路径打开当前文件）。
    let doc = app.editor.active().unwrap();
    let text = doc.text_range(0, usize::MAX).unwrap();
    let at = text.find("total").unwrap() + 1;
    app.select(at, at);
    app.go_to_definition();
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (2, 11));
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.selected_entry().map(|e| &e.path), Some(&link));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn single_clicks_preview_files_in_one_tab() {
    let dir = sample_folder("preview-click");
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(name), format!("{name}\n")).unwrap();
    }
    let mut app = app_with(&dir, false);
    app.config.preview_on_click = Some(true);
    paint(&mut app);
    // 文件树中是规范化后的路径（macOS 上临时目录经过符号链接）。
    let dir = winc_config::files::canonicalize(&dir).unwrap();
    let tabs = app.editor.documents.len();
    let active_name = |app: &App| {
        let doc = app.editor.active().unwrap();
        doc.path.as_ref().unwrap().file_name().unwrap().to_owned()
    };

    // 单击：在预览标签中打开，焦点留在文件树；单击下一个文件时就地替换，标签数不变。
    click_tree_file(&mut app, &dir, "a.txt", 1);
    assert_eq!(app.editor.documents.len(), tabs + 1);
    let preview = app.editor.active;
    assert_eq!(app.preview_index(), preview);
    assert_eq!(app.focus, Focus::Tree);
    click_tree_file(&mut app, &dir, "b.txt", 1);
    assert_eq!(app.editor.documents.len(), tabs + 1);
    assert_eq!(app.editor.active, preview);
    assert_eq!(active_name(&app), "b.txt");
    assert_eq!(app.preview_index(), preview);

    // 双击使其成为普通标签；之后单击的文件另开预览标签。
    click_tree_file(&mut app, &dir, "b.txt", 2);
    assert_eq!(app.preview_index(), None);
    click_tree_file(&mut app, &dir, "c.txt", 1);
    assert_eq!(app.editor.documents.len(), tabs + 2);
    assert_eq!(app.preview_index(), app.editor.active);

    // 编辑过的预览标签成为普通标签：下一次单击另开标签。
    app.focus = Focus::Editor;
    app.run(Command::Insert("x".into()));
    assert_eq!(app.preview_index(), None);
    click_tree_file(&mut app, &dir, "a.txt", 1);
    assert_eq!(app.editor.documents.len(), tabs + 3);

    // 以其他方式打开预览标签中的文件、双击其标签，都使其成为普通标签。
    app.open_path(&dir.join("a.txt"));
    assert_eq!(app.preview_index(), None);
    let a = app.editor.active().unwrap().id;
    app.remove_tabs(&[a]);
    click_tree_file(&mut app, &dir, "a.txt", 1);
    let index = app.preview_index().unwrap();
    let hit = app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab;
    let (x, y) = (hit.x + hit.w / 2.0, hit.y + hit.h / 2.0);
    app.pointer.last_click = None;
    for _ in 0..2 {
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
    }
    assert_eq!(app.preview_index(), None);

    // 关闭设置后，单击在普通标签中打开。
    app.config.preview_on_click = Some(false);
    let before = app.editor.documents.len();
    click_tree_file(&mut app, &dir, "c.txt", 1);
    click_tree_file(&mut app, &dir, "b.txt", 1);
    assert_eq!(app.editor.documents.len(), before);
    let _ = std::fs::remove_dir_all(&dir);
}
