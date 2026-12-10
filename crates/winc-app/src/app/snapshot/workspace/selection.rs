//! 文件树多选的测试：⌘ 单击、⇧ 单击、⇧↑↓ 选中多项，对选中的各项删除、复制、复制路径、
//! 拖动移动（按着 ⌥ 时复制），剪切后粘贴移动，一起打开，比较两个文件。

use winit::keyboard::ModifiersState;

use super::*;

/// 返回文件树里选中的各项的名字，按显示顺序。
fn selected_names(app: &App) -> Vec<String> {
    app.editor
        .workspace
        .as_ref()
        .unwrap()
        .selection()
        .iter()
        .map(|p| winc_editor::display_name(p).into_owned())
        .collect()
}

/// 按着 `modifiers` 单击文件树第 `index` 行。
fn click_row_with(app: &mut App, index: usize, modifiers: ModifiersState) {
    app.pointer.modifiers = modifiers;
    let at = tree_row_center(app, index);
    click(app, at);
    app.pointer.modifiers = ModifiersState::empty();
}

#[test]
fn copy_as_prompt_respects_ignore_rules_only_when_expanding_folders() {
    let dir = sample_folder("tree-copy-prompt-ignore");
    let selected = dir.join("src");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".gitignore"), "target/\n*.o\n/src/vendor/\n").unwrap();
    std::fs::create_dir_all(selected.join("vendor/.git")).unwrap();
    std::fs::write(selected.join("vendor/.gitignore"), "private.rs\n").unwrap();
    std::fs::write(selected.join("vendor/lib.rs"), "nested repository").unwrap();
    std::fs::write(
        selected.join("vendor/private.rs"),
        "ignored by nested repository",
    )
    .unwrap();
    std::fs::create_dir_all(selected.join("target")).unwrap();
    let compiled = selected.join("target/compiled.rs");
    std::fs::write(&compiled, "generated").unwrap();
    std::fs::write(selected.join("cache.o"), "generated").unwrap();

    let mut app = app_with(&dir, false);
    paint(&mut app);
    let folder_at = tree_row_center(&app, row_of(&app, "src"));
    right_click(&mut app, folder_at);
    assert!(menu_commands(&app).contains(&(MenuCommand::CopyAsPrompt, true)));
    app.run_menu_command(MenuCommand::CopyAsPrompt);
    let copied = app.clipboard.copied.as_deref().unwrap();
    assert!(copied.contains("File: src/main.rs\n"));
    assert!(!copied.contains("generated"));
    assert!(copied.contains("File: src/vendor/lib.rs\n"));
    assert!(!copied.contains("vendor/private.rs"));

    app.copy_as_prompt(vec![selected, compiled.clone(), compiled]);
    let copied = app.clipboard.copied.as_deref().unwrap();
    assert!(copied.contains("File: src/main.rs\n"));
    assert_eq!(copied.matches("File: src/target/compiled.rs\n").count(), 1);
    assert!(!copied.contains("cache.o"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn copy_as_prompt_keeps_explicit_file_symlinks() {
    let dir = sample_folder("tree-copy-prompt-symlink");
    let file = dir.join("short.rs");
    let link = dir.join("symlink.rs");
    std::os::unix::fs::symlink(file, &link).unwrap();
    std::fs::write(dir.join(".gitignore"), "symlink.rs\n").unwrap();

    let mut app = app_with(&dir, false);
    app.copy_as_prompt(vec![link]);
    let copied = app.clipboard.copied.as_deref().unwrap();
    assert!(copied.starts_with("File: symlink.rs\n"));
    assert!(copied.contains("fn main()"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn delete_key_trashes_the_selection_and_a_selected_folder_covers_its_children() {
    let dir = sample_folder("tree-multi-delete-key");
    let mut app = app_with(&dir, false);
    app.trash = delete_for_test;
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    // 展开 `src`，连同其中的 `main.rs` 一起选中：只删除 `src` 一次，不会再删除已不存在的
    // `main.rs`。
    let src = row_of(&app, "src");
    click_row_with(&mut app, src, ModifiersState::empty());
    let main = row_of(&app, "main.rs");
    click_row_with(&mut app, main, ModifiersState::SHIFT);
    let a = row_of(&app, "a.txt");
    click_row_with(&mut app, a, command_modifiers());
    assert_eq!(selected_names(&app), ["src", "main.rs", "a.txt"]);
    assert_eq!(app.tree_targets(), [root.join("src"), root.join("a.txt")]);

    app.run_action(crate::keymap::Action::DeleteFile);
    assert!(!root.join("src").exists());
    assert!(!root.join("a.txt").exists());
    let moved = format!("已将 2 项移到{}", crate::app::snapshot::trash_name());
    assert_eq!(app.status.message.as_deref(), Some(moved.as_str()));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn permanent_delete_skips_the_trash() {
    let dir = sample_folder("tree-permanent-delete");
    let mut app = app_with(&dir, false);
    // 用到废纸篓就失败。
    app.trash = |_| Err(std::io::Error::other("trash"));
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    // 确认框说明无法恢复，按钮是「永久删除」；平常的删除是移到废纸篓。
    let file = [root.join("a.txt")];
    let (message, _, button) = app.delete_prompt(&file, true);
    assert_eq!(message, "要永久删除「a.txt」吗？");
    assert_eq!(button, "永久删除");
    let (_, _, button) = app.delete_prompt(&file, false);
    assert_eq!(
        button,
        format!("移到{}", crate::app::snapshot::trash_name())
    );

    let a = row_of(&app, "a.txt");
    click_row_with(&mut app, a, ModifiersState::empty());
    app.run_action(crate::keymap::Action::DeleteFilePermanently);
    assert!(!root.join("a.txt").exists());
    assert_eq!(app.status.message.as_deref(), Some("已删除：a.txt"));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dragging_a_selected_row_moves_the_whole_selection() {
    let dir = sample_folder("tree-multi-drag");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    let a = row_of(&app, "a.txt");
    let short = row_of(&app, "short.rs");
    click_row_with(&mut app, a, ModifiersState::empty());
    click_row_with(&mut app, short, command_modifiers());

    // 按在选区里的一行上拖到 lib：两项一起移过去，移过去以后仍选中这两项。
    let lib = row_of(&app, "lib");
    let (x, y) = tree_row_center(&app, short);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(selected_names(&app), ["a.txt", "short.rs"]);
    let (_, lib_y) = tree_row_center(&app, lib);
    app.on_mouse_move(x + 10.0, lib_y);
    assert_eq!(app.tree_dragging().unwrap().paths.len(), 2);
    app.on_mouse_up(MouseButton::Left);
    assert!(root.join("lib/a.txt").is_file());
    assert!(root.join("lib/short.rs").is_file());
    assert!(!root.join("a.txt").exists());
    assert_eq!(selected_names(&app), ["a.txt", "short.rs"]);

    // 在选区里的一行上按下又松开（没有拖动）：只选这一行并打开它。
    let moved = row_of(&app, "short.rs");
    click_row_with(&mut app, moved, ModifiersState::empty());
    assert_eq!(selected_names(&app), ["short.rs"]);
    assert_eq!(app.editor.active().unwrap().name(), "short.rs");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cut_and_paste_in_the_tree_moves_the_selection_once() {
    let dir = sample_folder("tree-multi-cut");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    let a = row_of(&app, "a.txt");
    let short = row_of(&app, "short.rs");
    click_row_with(&mut app, a, ModifiersState::empty());
    click_row_with(&mut app, short, command_modifiers());
    app.focus = Focus::Tree;
    app.run_action(crate::keymap::Action::Cut);
    assert_eq!(
        *app.link.shared.cut_files.borrow(),
        [root.join("a.txt"), root.join("short.rs")]
    );
    assert_eq!(
        app.clipboard.copied_files,
        *app.link.shared.cut_files.borrow()
    );
    assert_eq!(app.status.message.as_deref(), Some("已剪切 2 项"));

    // 粘贴到 lib：两项移过去，剪切的记录清掉，移过去的两项选中。
    let lib = row_of(&app, "lib");
    click_row_with(&mut app, lib, ModifiersState::empty());
    app.focus = Focus::Tree;
    app.run_action(crate::keymap::Action::Paste);
    assert!(root.join("lib/a.txt").is_file());
    assert!(root.join("lib/short.rs").is_file());
    assert!(!root.join("a.txt").exists() && !root.join("short.rs").exists());
    assert!(app.link.shared.cut_files.borrow().is_empty());
    assert_eq!(selected_names(&app), ["a.txt", "short.rs"]);

    // 先前剪切过的文件不参与这次复制：按普通复制处理。
    let docker = row_of(&app, "Dockerfile");
    click_row_with(&mut app, docker, ModifiersState::empty());
    app.focus = Focus::Tree;
    app.run_action(crate::keymap::Action::Cut);
    app.run_action(crate::keymap::Action::Copy);
    assert!(app.link.shared.cut_files.borrow().is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}
