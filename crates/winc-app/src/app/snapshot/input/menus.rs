//! 右键菜单与关闭标签的测试：文件树和标签栏菜单的目标与菜单项、重命名同步已打开文档、
//! 删除后标签的取舍、有未保存修改时的保存提示，以及「全部保存」。

use super::*;
use crate::keymap::Action;

#[test]
fn closing_unsaved_tabs_asks_save_discard_or_cancel() {
    let dir = search_folder("closing");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let main = root.join("src/main.rs");
    let original = std::fs::read_to_string(&main).unwrap();
    app.open_path(&main);
    app.run(Command::Insert("// x\n".into()));

    // 取消：标签和修改都保留。
    app.close_tab(0);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.closing.prompt.as_ref().unwrap().dirty.len(), 1);
    app.answer_save_prompt(SaveChoice::Cancel);
    assert!(app.closing.prompt.is_none());
    assert!(app.editor.active().unwrap().is_dirty());

    // 不保存：关闭标签，磁盘上的文件保持原样。
    app.close_tab(0);
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.editor.documents.is_empty());
    assert_eq!(std::fs::read_to_string(&main).unwrap(), original);

    // ⇧⌘T 重新打开，光标回到关闭时的位置。
    app.reopen_closed();
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(main.as_path())
    );
    assert_eq!(app.editor.active().unwrap().selection.head, 5);
    assert!(app.history.closed.is_empty());

    // 保存：先保存，再关闭。
    app.run(Command::Insert("// y\n".into()));
    app.close_tab(0);
    app.answer_save_prompt(SaveChoice::Save);
    assert!(app.editor.documents.is_empty());
    assert!(std::fs::read_to_string(&main).unwrap().contains("// y"));

    // 未命名的文档：先弹出「另存为」，在面板上取消则不关闭任何标签。
    app.new_file();
    app.run(Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    app.close_tab(0);
    app.answer_save_prompt(SaveChoice::Save);
    assert!(app.closing.continuation.is_some());
    app.on_picked(Pick::SaveAs(id), None);
    assert!(app.closing.continuation.is_none());
    assert_eq!(app.editor.documents.len(), 1);

    // 再次关闭并这次选定保存位置：文件写入磁盘，标签关闭。
    app.close_tab(0);
    app.answer_save_prompt(SaveChoice::Save);
    let draft = root.join("draft.txt");
    app.on_picked(Pick::SaveAs(id), Some(draft.clone()));
    assert_eq!(std::fs::read_to_string(&draft).unwrap(), "draft");
    assert!(app.editor.documents.is_empty());

    // 一次关闭多个标签：没有修改的直接关闭，有修改的合并成一次询问。
    app.open_path(&root.join("Cargo.toml"));
    app.open_path(&root.join("a.txt"));
    app.run(Command::Insert("1".into()));
    app.open_path(&main);
    app.run(Command::Insert("2".into()));
    let ids: Vec<_> = app.editor.documents.iter().map(|d| d.id).collect();
    app.close_tabs(ids);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.closing.prompt.as_ref().unwrap().dirty.len(), 2);
    // 提示框已显示时再请求关闭，不会再次询问。
    app.request_quit();
    assert_eq!(app.closing.prompt.as_ref().unwrap().dirty.len(), 2);
    app.answer_save_prompt(SaveChoice::Cancel);

    // 退出：有修改时先询问，选择不保存则直接退出；没有修改时不询问，直接退出。
    app.request_quit();
    assert!(!app.closing.quit_requested);
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.closing.quit_requested);
    let mut clean = app_with(&dir, false);
    clean.request_quit();
    assert!(clean.closing.quit_requested && clean.closing.prompt.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 「全部保存」先保存有路径的文档，再为未命名的弹出「另存为」；在面板上取消时停下。
#[test]
fn save_all_saves_named_files_before_asking_where_to_save_untitled_ones() {
    let dir = search_folder("save-all");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.new_file();
    app.run(Command::Insert("draft".into()));
    let draft = app.editor.active().unwrap().id;
    let named = [root.join("a.txt"), root.join("src/main.rs")];
    for path in &named {
        app.open_path(path);
        app.run(Command::Insert("// x\n".into()));
    }

    app.run_action(Action::SaveAll);
    for path in &named {
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.starts_with("// x"), "{}", path.display());
    }
    assert!(app.closing.continuation.is_some());
    app.on_picked(Pick::SaveAs(draft), None);
    assert!(app.editor.document(draft).unwrap().is_dirty());

    app.run_action(Action::SaveAll);
    let path = root.join("draft.txt");
    app.on_picked(Pick::SaveAs(draft), Some(path.clone()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "draft");
    assert!(app.editor.documents.iter().all(|doc| !doc.is_dirty()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rename_in_the_tree_moves_open_documents() {
    let dir = search_folder("ctx-rename");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    // 先修改内容，用于验证重命名之后修改仍然保留。
    app.run(Command::Insert("// x\n".into()));
    assert!(app.editor.active().unwrap().is_dirty());

    // 右键文件 → 重命名：该行原地变成输入框，选中扩展名之前的部分，不插入新行。
    let main = row_of(&app, "main.rs");
    let rows_before = app.editor.workspace.as_ref().unwrap().rows().len();
    let at = tree_row_center(&app, main);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::Rename);
    assert_eq!(app.name_input_row().map(|(index, _)| index), Some(main));
    let entry = app.panels.name_input.as_ref().unwrap();
    assert_eq!(entry.field.selected_text(), "main");
    assert_eq!(app.focus, Focus::Prompt);
    assert_eq!(
        app.name_input_rect().unwrap().y,
        tree_row_center(&app, main).1 - TREE_ROW / 2.0
    );
    paint(&mut app);
    // 重命名期间下方的行位置不变：点击下一行的位置，命中的仍是下一行。
    assert_eq!(
        app.tree_row_at(tree_row_center(&app, main + 1).1),
        Some(main + 1)
    );
    assert_eq!(
        app.editor.workspace.as_ref().unwrap().rows().len(),
        rows_before
    );

    // 名称已存在：输入框保持打开，并显示原因。
    app.edit_field(|f| f.insert("config"));
    app.submit_prompt();
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().error.as_deref(),
        Some("已存在同名项")
    );

    // 换用新名称：磁盘文件改名，标签的路径同步更新，未保存的修改仍然保留。
    app.edit_field(|f| {
        f.select_all();
        f.insert("app.rs")
    });
    app.submit_prompt();
    assert!(app.panels.name_input.is_none());
    assert!(root.join("src/app.rs").is_file() && !root.join("src/main.rs").exists());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(root.join("src/app.rs").as_path()));
    assert!(doc.is_dirty());
    assert_eq!(app.focus, Focus::Tree);

    // 目录改名：其中已打开文件的路径同步更新；用快捷键触发的重命名走同一流程。
    let src = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().selected = Some(src);
    app.focus = Focus::Tree;
    app.start_rename(&root.join("src"));
    app.edit_field(|f| {
        f.select_all();
        f.insert("lib")
    });
    app.submit_prompt();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(root.join("lib/app.rs").as_path()));

    // Esc 放弃：不做任何修改。
    app.start_rename(&root.join("Cargo.toml"));
    app.close_name_input();
    assert!(root.join("Cargo.toml").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delete_from_the_tree_closes_clean_tabs_and_keeps_dirty_ones() {
    let dir = search_folder("ctx-delete");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    app.trash = delete_for_test;
    app.open_path(&dir.join("src/config.rs"));
    app.run(Command::Insert("// x\n".into()));
    app.open_path(&dir.join("Cargo.toml"));
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    // 删除目录 `src`：没有修改的 `main.rs` 关闭，有修改的 `config.rs` 保留。
    let src = row_of(&app, "src");
    let at = tree_row_center(&app, src);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::Delete);
    assert!(!root.join("src").exists());
    let names: Vec<String> = app
        .editor
        .documents
        .iter()
        .map(|d| d.name().into_owned())
        .collect();
    assert_eq!(names, ["config.rs", "Cargo.toml"]);
    assert!(
        app.status
            .message
            .as_deref()
            .is_some_and(|m| m.contains(&format!("已移到{}", super::trash_name())))
    );
    // 选中原位置上的行（即原先排在 `src` 之后的那一行）。
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.selected, Some(src));
    assert_eq!(ws.selected_entry().unwrap().name, ws.rows()[src].name);

    // 保留的 `config.rs` 仍可保存：所在目录已被删除时，保存过程会重新创建该目录。
    let config = app.editor.documents[0].id;
    assert!(app.save_document(config, None));
    assert!(root.join("src/config.rs").is_file());

    // 焦点在文件树时按 ⌘⌫ 走同一流程；根目录本身不能删除。
    app.ask_delete(&root);
    assert!(root.is_dir());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 标签菜单的「保存」写右键点击的标签，不切换活动标签；点在多选的标签上时保存选中的各个。
#[test]
fn the_tab_menu_saves_the_clicked_tab_or_the_selection() {
    let dir = search_folder("ctx-tab-save");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    let target = app.editor.active().unwrap().id;
    app.open_path(&dir.join("Cargo.toml"));
    let active = app.editor.active().unwrap().id;
    let edit_both = |app: &mut App| {
        for id in [target, active] {
            app.activate_tab(app.editor.index_of(id).unwrap());
            app.run(Command::Insert("// edit\n".into()));
        }
    };
    let dirty = |app: &App| [target, active].map(|id| app.editor.document(id).unwrap().is_dirty());
    let save = |app: &mut App| {
        app.open_context_menu(MenuTarget::Tab(target), (20.0, 20.0));
        shoot_if_asked(app, "tab-context-save");
        app.run_menu_command(MenuCommand::Save);
    };

    edit_both(&mut app);
    save(&mut app);
    assert_eq!(dirty(&app), [false, true]);
    assert_eq!(app.editor.active().unwrap().id, active);

    edit_both(&mut app);
    app.tabs.marked = vec![target, active];
    save(&mut app);
    assert_eq!(dirty(&app), [false, false]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tab_context_menu_closes_others_right_and_saved() {
    let dir = search_folder("ctx-tabs");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    app.open_path(&dir.join("src/config.rs"));
    app.open_path(&dir.join("Cargo.toml"));
    app.new_file();
    paint(&mut app);
    let names = |app: &App| -> Vec<String> {
        app.editor
            .documents
            .iter()
            .map(|d| d.name().into_owned())
            .collect()
    };
    let tab = |app: &App, i: usize| {
        let rect = app.hits.tabs.iter().find(|h| h.index == i).unwrap().tab;
        (rect.x + 20.0, rect.y + rect.h / 2.0)
    };

    // 未命名的标签：与路径相关的菜单项都置灰。
    let at = tab(&app, 3);
    right_click(&mut app, at);
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::CopyPath, false)));
    assert!(commands.contains(&(MenuCommand::CloseRight, false)));
    app.run_menu_command(MenuCommand::CopyPath);
    assert!(app.clipboard.copied.is_none());

    // 在 `config.rs` 上「关闭右侧」：右侧的两个标签关闭。
    let at = tab(&app, 1);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::CloseRight);
    assert_eq!(names(&app), ["main.rs", "config.rs"]);

    // 有未保存修改的标签不会被「关闭其他」直接关闭，而是弹出保存提示。
    app.activate_tab(0);
    app.run(Command::Insert("// x\n".into()));
    paint(&mut app);
    let at = tab(&app, 1);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::CloseOthers);
    assert_eq!(names(&app), ["main.rs", "config.rs"]);
    assert_eq!(app.closing.prompt.as_ref().unwrap().dirty.len(), 1);
    app.answer_save_prompt(SaveChoice::Cancel);

    // 「关闭已保存」只保留有未保存修改的标签。
    paint(&mut app);
    let at = tab(&app, 0);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::CloseSaved);
    assert_eq!(names(&app), ["main.rs"]);

    // 「在文件树中显示」：侧栏切回文件树，并选中该文件。
    app.set_sidebar_view(SidebarView::Search);
    paint(&mut app);
    let at = tab(&app, 0);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::RevealInTree);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.selected_entry().unwrap().name, "main.rs");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 二进制文件「以文本打开」以后，编码菜单里「通过编码重新打开」的各项可用，选了 UTF-16 LE 就按它
/// 显示，不再只读。
#[test]
fn a_binary_file_can_be_reopened_with_an_encoding() {
    use crate::app::PlaceholderAction;
    use crate::app::status::status_bar::StatusItem;
    use winc_editor::Encoding;
    use winc_editor::encoding::CHOICES;
    let dir = sample_folder("reopen-binary-menu");
    let path = dir.join("wide.txt");
    let wide: Vec<u8> = "中文 ok\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&path, wide).unwrap();
    let mut app = app_with(&path, false);
    app.run_placeholder_action(PlaceholderAction::OpenAsText);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.encoding, Encoding::Binary);
    let id = doc.id;

    paint(&mut app);
    app.open_status_menu(StatusItem::Encoding);
    let reopen = (menu_commands(&app).into_iter())
        .filter(|(command, _)| matches!(command, MenuCommand::ReopenEncoding(_)));
    assert!(reopen.into_iter().all(|(_, enabled)| enabled));
    app.overlays.context_menu = None;

    let le = (CHOICES.iter())
        .position(|(e, _)| *e == Encoding::Utf16Le)
        .unwrap();
    app.run_status_command(MenuCommand::ReopenEncoding(le), id);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.encoding, Encoding::Utf16Le);
    assert_eq!(doc.text().rope().unwrap().to_string(), "中文 ok\n");
    assert!(doc.readonly_reason().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 标签页右键「重命名…」：对右键点中的磁盘文件弹窗改名（不切换活动标签、保留未保存修改并同步
/// 文件树），没有打开工作区时的单文件同样可用，未命名与差异标签灰显。
#[test]
fn tab_context_menu_renames_clicked_tab_in_workspace_and_standalone() {
    use crate::app::git::form::FormKind;

    let dir = search_folder("ctx-tab-rename");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let main_path = root.join("src/main.rs");
    app.open_path(&main_path);
    let target = app.editor.active().unwrap().id;
    app.run(Command::Insert("// edit\n".into()));
    app.open_path(&root.join("Cargo.toml"));
    let active = app.editor.active().unwrap().id;
    assert_ne!(active, target);
    paint(&mut app);

    // 右键非活动标签：重命名可用，打开表单对话框并选中扩展名之前的部分。
    app.open_context_menu(MenuTarget::Tab(target), (20.0, 20.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::Rename, true)));
    app.run_menu_command(MenuCommand::Rename);
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert_eq!(dialog.kind, FormKind::RenameFile(main_path.clone()));
    assert_eq!(dialog.name.text(), "main.rs");
    assert_eq!(dialog.name.selected_text(), "main");
    assert_eq!(app.focus, Focus::Dialog);

    // 非法名称：立即在对话框内提示，主按钮不可用。
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("../escape.rs");
    let plan = app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    assert!(!plan.enabled && plan.problem.is_some());

    // 与同目录已有文件重名：提交后保留对话框并显示原因。
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("config.rs");
    app.submit_form_dialog();
    assert_eq!(
        app.overlays
            .form_dialog
            .as_ref()
            .and_then(|d| d.error.as_deref()),
        Some("已存在同名项")
    );

    // 改为新名称：磁盘文件与目标标签路径同步更新，未保存修改保留，活动标签不变，文件树刷新。
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("entry.rs");
    app.submit_form_dialog();
    let entry_path = root.join("src/entry.rs");
    assert!(app.overlays.form_dialog.is_none());
    assert!(entry_path.is_file() && !main_path.exists());
    let doc = app.editor.document(target).unwrap();
    assert_eq!(doc.path.as_deref(), Some(entry_path.as_path()));
    assert!(doc.is_dirty());
    assert_eq!(app.editor.active().unwrap().id, active);
    assert!(
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .any(|row| row.path == entry_path)
    );

    // 差异标签没有自身路径：重命名灰显。
    app.compare_files(&root.join("short.rs"), &entry_path);
    let diff = app.editor.active().unwrap().id;
    app.open_context_menu(MenuTarget::Tab(diff), (20.0, 20.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::Rename, false)));

    // 未打开工作区时的单文件标签：同样可以直接从标签右键重命名；未命名标签灰显。
    let solo_dir = search_folder("ctx-tab-rename-solo");
    let solo = solo_dir.join("fc2.py");
    std::fs::write(&solo, "print('hi')\n").unwrap();
    let mut standalone = blank_app(false);
    standalone.open_path(&solo);
    assert!(standalone.editor.workspace.is_none());
    let solo_id = standalone.editor.active().unwrap().id;
    let solo_path = standalone
        .editor
        .document(solo_id)
        .unwrap()
        .path
        .clone()
        .unwrap();
    standalone.open_context_menu(MenuTarget::Tab(solo_id), (20.0, 20.0));
    assert!(menu_commands(&standalone).contains(&(MenuCommand::Rename, true)));
    standalone.run_menu_command(MenuCommand::Rename);
    standalone
        .overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("fc3.py");
    standalone.submit_form_dialog();
    let renamed_solo = solo_path.with_file_name("fc3.py");
    assert!(standalone.overlays.form_dialog.is_none());
    assert!(renamed_solo.is_file() && !solo_path.exists());
    assert_eq!(
        standalone.editor.document(solo_id).unwrap().path.as_deref(),
        Some(renamed_solo.as_path())
    );

    standalone.new_file();
    let untitled = standalone.editor.active().unwrap().id;
    standalone.open_context_menu(MenuTarget::Tab(untitled), (20.0, 20.0));
    assert!(menu_commands(&standalone).contains(&(MenuCommand::Rename, false)));

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&solo_dir);
}
