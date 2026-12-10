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
fn tree_context_menu_targets_the_clicked_row() {
    let dir = search_folder("ctx-tree");
    let mut app = app_with(&dir.join("Cargo.toml"), false);
    app.trash = delete_for_test;
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    // 在文件上右键：先选中该文件，菜单中没有「在目录中查找」。
    let cargo = row_of(&app, "Cargo.toml");
    let at = tree_row_center(&app, cargo);
    right_click(&mut app, at);
    assert_eq!(app.editor.workspace.as_ref().unwrap().selected, Some(cargo));
    assert_eq!(app.focus, Focus::Tree);
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::Rename, true)));
    assert!(
        !commands
            .iter()
            .any(|(c, _)| *c == MenuCommand::FindInFolder)
    );

    app.run_menu_command(MenuCommand::CopyRelativePath);
    assert_eq!(app.clipboard.copied.as_deref(), Some("Cargo.toml"));
    assert!(app.overlays.context_menu.is_none());

    // 在空白处右键：目标是根目录，不能重命名，也不能删除。
    let below = app.layout.tree.bottom() - 10.0;
    let at = (app.layout.tree.x + 80.0, below);
    right_click(&mut app, at);
    assert_eq!(app.editor.workspace.as_ref().unwrap().selected, None);
    let commands = menu_commands(&app);
    assert!(!commands.iter().any(|(c, _)| *c == MenuCommand::Delete));
    app.run_menu_command(MenuCommand::CopyPath);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some(root.to_str().unwrap())
    );
    // 菜单已经使用过，再次执行菜单命令不产生任何效果。
    app.run_menu_command(MenuCommand::Delete);
    assert!(root.is_dir());

    // 在 `src` 上「新建文件」：输入行插入到 `src` 的子树中。
    let src = row_of(&app, "src");
    let at = tree_row_center(&app, src);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::NewFile);
    let entry = app.panels.name_input.as_ref().unwrap();
    assert_eq!(entry.dir, root.join("src"));
    app.close_name_input();

    // 在 `src` 上「在目录中查找」：全局搜索的范围限定为 `./src`。
    let src = row_of(&app, "src");
    let at = tree_row_center(&app, src);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::FindInFolder);
    assert_eq!(app.panels.sidebar.view, SidebarView::Search);
    assert_eq!(app.panels.global.include.text(), "./src");
    assert!(app.panels.global.details_open);
    assert_eq!(app.focus, Focus::GlobalQuery);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn copy_path_separator_settings_apply_independently_and_reset() {
    use winc_config::CopyPathSeparator::{Backslash, Slash};

    let dir = sample_folder("copy-path-separator-settings");
    let mut app = app_with(&dir, false);
    let file = dir.join("src").join("main.rs");
    let config_path = dir.join("config.json");
    app.store.config_path = Some(config_path.clone());
    app.open_path(&file);
    app.open_settings();
    app.settings_show_page(SettingsPage::Files);
    app.settings.selected = Setting::CopyRelativePathSeparator;
    app.settings_scroll_into_view();
    shoot_if_asked(&mut app, "copy-path-separator-settings");

    // 两项先使用非本机分隔符，再只重置相对路径，验证另一项仍生效。
    let (choice, from, relative) = if cfg!(windows) {
        (Slash, '\\', "src/main.rs")
    } else {
        (Backslash, '/', r"src\main.rs")
    };
    for setting in [
        Setting::CopyPathSeparator,
        Setting::CopyRelativePathSeparator,
    ] {
        let at = settings_point(&app, SettingsPart::Action(setting));
        click(&mut app, at);
        app.run_menu_command(MenuCommand::CopyPathSeparator(choice));
    }
    app.close_settings();

    let assert_copy = |app: &mut App, action, expected: &str| {
        assert!(app.run_action(action));
        assert_eq!(
            app.clipboard.copied.as_deref(),
            Some(expected),
            "{action:?}"
        );
    };
    let absolute = file.to_str().unwrap().replace(from, choice.key());
    let native_relative = file.strip_prefix(&dir).unwrap().to_str().unwrap();
    assert_copy(&mut app, Action::CopyActivePath, &absolute);
    assert_copy(&mut app, Action::CopyRelativePath, relative);
    assert_copy(
        &mut app,
        Action::CopyReference,
        &format!("{native_relative}:1"),
    );
    assert_copy(
        &mut app,
        Action::CopyAbsoluteReference,
        &format!("{}:1", file.display()),
    );

    app.settings_reset(Setting::CopyRelativePathSeparator);
    assert_copy(&mut app, Action::CopyRelativePath, native_relative);
    assert_copy(&mut app, Action::CopyPath, &absolute);
    let (saved, problems) = Config::parse(&std::fs::read_to_string(config_path).unwrap());
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(saved.tree_copy_path_separator, Some(choice));
    assert_eq!(saved.tree_copy_relative_path_separator, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn copy_path_separator_preserves_ssh_names_and_skips_paths_outside_the_workspace() {
    use winc_config::CopyPathSeparator::{Backslash, Slash};

    let mut app = blank_app(false);
    let host = winc_backend::Target::new("build").unwrap();
    let on_host = |path: &str| winc_backend::virtual_path(&host, path.as_bytes());
    let root = on_host("/project");
    app.editor.workspace = Some(winc_editor::Workspace::open_later(&root).unwrap());
    let file = on_host(r"/project/src/with\backslash.rs");
    let outside = on_host("/project-other/notes.txt");

    app.copy_path(&file, false);
    let native = r"/project/src/with\backslash.rs";
    assert_eq!(app.clipboard.copied.as_deref(), Some(native));
    app.config.tree_copy_path_separator = Some(Slash);
    app.copy_path(&file, false);
    assert_eq!(app.clipboard.copied.as_deref(), Some(native));

    app.config.tree_copy_relative_path_separator = Some(Backslash);
    app.copy_paths(
        &[file, outside.clone(), on_host("/project/tests/main.rs")],
        true,
    );
    let relative = "src\\with\\backslash.rs\ntests\\main.rs";
    assert_eq!(app.clipboard.copied.as_deref(), Some(relative));
    app.copy_paths(&[outside, root], true);
    assert_eq!(app.clipboard.copied.as_deref(), Some(relative));
}

#[cfg(windows)]
#[test]
fn copy_path_separator_distinguishes_windows_and_wsl_paths() {
    use winc_config::CopyPathSeparator::{Auto, Backslash, Slash};

    let mut app = blank_app(false);
    let paths = [
        PathBuf::from(r"C:\project/src\main.rs"),
        PathBuf::from(r"\\wsl.localhost\Ubuntu\project\src\main.rs"),
    ];
    for (choice, expected) in [
        (Auto, "C:\\project/src\\main.rs\n/project/src/main.rs"),
        (Slash, "C:/project/src/main.rs\n/project/src/main.rs"),
        (
            Backslash,
            "C:\\project\\src\\main.rs\n\\project\\src\\main.rs",
        ),
    ] {
        app.config.tree_copy_path_separator = Some(choice);
        app.copy_paths(&paths, false);
        assert_eq!(
            app.clipboard.copied.as_deref(),
            Some(expected),
            "{choice:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn copy_path_separator_preserves_local_posix_backslashes() {
    let dir = sample_folder("copy-path-separator-posix");
    let mut app = app_with(&dir, false);
    let name = r"src/with\backslash.rs";
    app.config.tree_copy_relative_path_separator = Some(winc_config::CopyPathSeparator::Slash);
    app.copy_path(&dir.join(name), true);
    assert_eq!(app.clipboard.copied.as_deref(), Some(name));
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

#[test]
fn background_diff_tab_menu_uses_its_own_file() {
    let dir = search_folder("ctx-diff-copy-path");
    let mut app = app_with(&dir, false);
    let target = dir.join("src/main.rs");
    app.compare_files(&dir.join("short.rs"), &target);
    paint(&mut app);
    let diff = app.editor.active().unwrap().id;
    app.open_path(&dir.join("Cargo.toml"));
    let active = app.editor.active().unwrap().id;
    assert_ne!(active, diff);

    app.open_context_menu(MenuTarget::Tab(diff), (20.0, 20.0));
    let commands = menu_commands(&app);
    for cmd in [
        MenuCommand::CopyPath,
        MenuCommand::CopyRelativePath,
        MenuCommand::CopyFileName,
        MenuCommand::Reveal,
    ] {
        assert!(commands.contains(&(cmd, true)), "{cmd:?}");
    }
    for cmd in [MenuCommand::OpenWithDefaultApp, MenuCommand::RevealInTree] {
        assert!(commands.contains(&(cmd, false)), "{cmd:?}");
    }
    for cmd in [MenuCommand::Save, MenuCommand::SaveAs] {
        assert!(commands.contains(&(cmd, false)), "{cmd:?}");
    }
    app.run_menu_command(MenuCommand::CopyPath);
    assert_eq!(
        app.clipboard.copied.as_deref().map(Path::new),
        Some(target.as_path())
    );
    app.open_context_menu(MenuTarget::Tab(diff), (20.0, 20.0));
    app.run_menu_command(MenuCommand::CopyRelativePath);
    assert_eq!(
        app.clipboard.copied.as_deref().map(Path::new),
        Some(Path::new("src/main.rs"))
    );

    // 文件被删除后仍能复制比较目标的名称，文件管理器无法再定位它。
    std::fs::remove_file(&target).unwrap();
    app.open_context_menu(MenuTarget::Tab(diff), (20.0, 20.0));
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::CopyFileName, true)));
    assert!(commands.contains(&(MenuCommand::Reveal, false)));
    app.run_menu_command(MenuCommand::CopyFileName);
    assert_eq!(app.clipboard.copied.as_deref(), Some("main.rs"));
    assert_eq!(app.editor.active().unwrap().id, active);
    std::fs::remove_dir_all(dir).unwrap();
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
fn git_file_menus_reveal_only_existing_ssh_mount_entries() {
    let dir = sample_folder("git-menus-mounted-files");
    let mut app = app_with(&dir, false);
    let host = winc_backend::Target::new("build").unwrap();
    let path = winc_backend::virtual_path(&host, b"/repo/short.rs");
    app.config
        .remote_local_folders
        .insert("build:/repo".into(), dir.to_string_lossy().into_owned());

    for exists in [true, false] {
        if !exists {
            std::fs::remove_file(dir.join("short.rs")).unwrap();
        }
        for target in [
            MenuTarget::CommitFile(path.clone()),
            MenuTarget::LogFile(0, path.clone()),
        ] {
            app.open_context_menu(target, (20.0, 20.0));
            let commands = menu_commands(&app);
            assert!(commands.contains(&(MenuCommand::Reveal, exists)));
            assert!(commands.contains(&(MenuCommand::GitOpenFile, true)));
            assert!(commands.contains(&(MenuCommand::CopyFileName, true)));
            app.dismiss_popup();
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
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

/// 「用默认应用打开」对本机的文件、目录、根目录和已保存的标签可用；未命名的标签灰显。WSL
/// 发行版中的文件由本机的默认应用打开，同样可用。
#[test]
fn default_app_menu_is_available_for_local_files_and_folders() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};

    let dir = sample_folder("ctx-default-app");
    let file = dir.join("short.rs");
    let mut app = app_with(&file, false);
    let saved = app.editor.active().unwrap().id;
    let offered = |app: &mut App, target| {
        app.open_context_menu(target, (20.0, 20.0));
        let commands = menu_commands(app);
        app.overlays.context_menu = None;
        (commands.iter()).find_map(|&(command, enabled)| {
            (command == MenuCommand::OpenWithDefaultApp).then_some(enabled)
        })
    };
    assert_eq!(
        offered(&mut app, MenuTarget::Tree(Some(file.clone()))),
        Some(true)
    );
    assert_eq!(
        offered(&mut app, MenuTarget::Tree(Some(dir.join("src")))),
        Some(true)
    );
    assert_eq!(offered(&mut app, MenuTarget::Tree(None)), Some(true));
    assert_eq!(offered(&mut app, MenuTarget::Tab(saved)), Some(true));
    if cfg!(windows) {
        let wsl = PathBuf::from(r"\\wsl.localhost\Ubuntu\workspace\notes.txt");
        assert_eq!(offered(&mut app, MenuTarget::Tree(Some(wsl))), Some(true));
    }
    app.new_file();
    let untitled = app.editor.active().unwrap().id;
    assert_eq!(offered(&mut app, MenuTarget::Tab(untitled)), Some(false));

    app.open_with_default_app(&file);
    assert!(app.notices.is_empty(), "{:?}", app.notices.text());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn copy_reference_copies_the_lines() {
    use crate::app::snapshot::editor::navigation::press;
    use crate::keymap::KeyCode::Char;
    use winc_core::Selection;

    let dir = sample_folder("copy-reference");
    let mut app = app_with(&dir.join("short.rs"), false);
    let copy = |app: &mut App, anchor, head| {
        app.editor.active_mut().unwrap().selection = Selection { anchor, head };
        assert!(press(app, &["cmd", "shift", "alt"], Char('c')));
        app.clipboard.copied.clone().unwrap()
    };
    // `short.rs` 的第 0 行是 `fn main() {`，第 1 行从字符偏移 12 起，第 2 行从字符偏移 35 起。
    assert_eq!(copy(&mut app, 3, 3), "short.rs:1");
    assert_eq!(copy(&mut app, 20, 3), "short.rs:1-2");
    // 选区结束在行首时不含该行：位置 35 是第 3 行行首，位置 36 才进入该行。
    assert_eq!(copy(&mut app, 0, 35), "short.rs:1-2");
    assert_eq!(copy(&mut app, 0, 36), "short.rs:1-3");

    // 完整路径。
    assert!(app.run_action(crate::keymap::Action::CopyAbsoluteReference));
    let file = app.editor.active().unwrap().path.clone().unwrap();
    let expected = format!("{}:1-3", file.display());
    assert_eq!(app.clipboard.copied.as_deref(), Some(expected.as_str()));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 回归：窗口内的菜单和提示框为模态，打开后即显示箭头，即使鼠标下方是文字；提示框打开期间，
/// 下方的标签不显示悬停，按住主修饰键滚动也不缩放编辑区。关掉以后鼠标不动，指针也回到文字上的
/// 文本光标。
#[test]
fn menus_and_alerts_drawn_in_the_window_cover_what_is_below() {
    use crate::app::AlertButton;
    use winit::keyboard::{Key, NamedKey};
    use winit::window::CursorIcon;

    let dir = sample_folder("modal-pointer");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let l = app.layout.text;
    let text = (l.x + 8.0, l.y + app.fonts.line_height / 2.0);
    right_click(&mut app, text);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    app.popup_logical_key(&Key::Named(NamedKey::Escape));
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);

    app.on_mouse_move(text.0, text.1);
    let buttons = vec![AlertButton::new("好")];
    assert!(app.show_alert("提示", "", buttons, None, |_, _| None));
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    app.pointer.modifiers = command_modifiers();
    let notch = MouseScrollDelta::LineDelta(0.0, 1.0);
    app.on_wheel_event(notch, winit::event::TouchPhase::Moved);
    assert_eq!(app.config.editor_size, None);
    let tab = app.hits.tabs[0].tab;
    app.on_mouse_move(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    paint(&mut app);
    assert_eq!(app.pointer.hover, Hover::None);
    app.on_mouse_move(text.0, text.1);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 提示框的按钮一行比卡片的常规宽度宽一点时，卡片加宽到放下这一行，按钮仍排成一行；再宽就纵向
/// 排列，按钮占满内容区的宽度，默认按钮在最上面，都不超出卡片。
#[test]
fn alert_widens_for_a_slightly_wide_button_row_and_stacks_beyond() {
    use crate::app::AlertButton;
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("alert-buttons");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let window = app.layout.window;
    let centre = window.x + window.w / 2.0;
    let mut show = |titles: &[&str]| {
        let buttons = titles.iter().map(|title| AlertButton::new(title)).collect();
        assert!(app.show_alert("在哪里打开？", "", buttons, None, |_, _| None));
        paint(&mut app);
        let rects = app.overlays.alert.as_ref().unwrap().parts.buttons.clone();
        assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
        rects
    };

    let row = show(&["This Window", "New Window", "Add to This Project", "Cancel"]);
    let (left, right) = (row[3].x, row[0].right());
    assert!(row.iter().all(|r| r.y == row[0].y));
    // 按钮都在卡片里：左右对称地看，最左边的按钮没有越过卡片的左边。
    assert!(left >= 2.0 * centre - right);

    let stack = show(&[
        "在当前窗口中打开此目录并保留标签",
        "在新窗口中打开此目录并关闭当前窗口",
        "添加到当前工作区并同步设置",
        "取消",
    ]);
    assert!(stack.windows(2).all(|w| w[0].bottom() < w[1].y));
    assert!(stack.iter().all(|r| (r.x, r.w) == (stack[0].x, stack[0].w)));
    assert!(stack[0].w <= crate::theme::DIALOG_W);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 命令「更改文件的语言」在面板中列出语言，键入文字筛选：查询恰好是扩展名的语言排在最前，名字
/// 中分散出现的也能找到；没有匹配时列表为空。
#[test]
fn the_language_picker_filters_by_name_and_extension() {
    use crate::app::LanguageRow;
    let dir = sample_folder("language-picker");
    let mut app = app_with(&dir.join("a.txt"), false);
    paint(&mut app);
    app.run_action(crate::keymap::Action::ChangeLanguageMode);
    let first = |app: &mut App, query: &str| {
        app.overlays.picker.input.set_text(query);
        app.picker_refresh();
        (app.overlays.picker.hits.first())
            .and_then(|&h| LanguageRow::of(h))
            .map(LanguageRow::title)
    };
    assert_eq!(first(&mut app, "ts"), Some("TypeScript"));
    assert_eq!(first(&mut app, "md"), Some("Markdown"));
    assert_eq!(first(&mut app, "rust"), Some("Rust"));
    assert!(first(&mut app, "rs").is_some());
    assert_eq!(first(&mut app, "zzqq"), None);
    // 命中的字标出：「rust」标出 Rust 的四个字。
    first(&mut app, "rust");
    assert_eq!(app.language_matched(0), [0, 1, 2, 3]);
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

/// `.properties` 打开后按 Unicode 转义显示字符，编码菜单中列出「Unicode 转义」并勾选，小写的转义
/// 同样处理；其他文件不列出。
#[test]
fn the_encoding_menu_offers_unicode_escapes_for_properties() {
    use crate::app::status::status_bar::StatusItem;
    use winc_editor::Encoding;
    use winc_editor::encoding::CHOICES;
    let dir = sample_folder("unicode-escapes-menu");
    let escapes = (CHOICES.iter())
        .position(|(e, _)| matches!(e, Encoding::UnicodeEscapes { .. }))
        .unwrap();
    let listed = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let mut app = app_with(&path, false);
        paint(&mut app);
        let encoding = app.editor.active().unwrap().encoding;
        app.open_status_menu(StatusItem::Encoding);
        let command = MenuCommand::ReopenEncoding(escapes);
        let listed = (menu_commands(&app).into_iter()).any(|(c, _)| c == command);
        (encoding, listed, listed && app.menu_checked(command))
    };
    for (lowercase, text) in [(false, "hi=\\u4F60\n"), (true, "hi=\\u4f60\n")] {
        let latin1 = false;
        assert_eq!(
            listed("messages.properties", text),
            (Encoding::UnicodeEscapes { lowercase, latin1 }, true, true)
        );
    }
    assert_eq!(
        listed("notes.txt", "hi=\\u4F60\n"),
        (Encoding::Utf8, false, false)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 菜单栏的命令菜单（#996）：快捷键取当前键位；关掉的模块的命令不列出；选中一项与按下它的
/// 快捷键一样执行命令。
#[cfg(target_os = "macos")]
#[test]
fn the_menu_bar_lists_commands_with_their_keys() {
    crate::keymap::install(crate::keymap::Preset::Idea, &Default::default());
    let mut app = blank_app(false);
    let titles =
        |app: &App| -> Vec<String> { app.command_menus().into_iter().map(|m| m.title).collect() };
    assert_eq!(titles(&app), ["文件", "编辑", "查找", "视图", "帮助"]);
    let item = |app: &App, menu: usize, title: &str| {
        let menus = app.command_menus();
        let mut items = menus[menu].items.iter().flatten();
        items
            .find(|i| i.title == title)
            .map(|i| (i.tag, i.key.clone()))
    };
    let save = Action::Save.title();
    assert_eq!(
        item(&app, 0, save).unwrap().1,
        Some(("s".to_owned(), crate::macos::MOD_COMMAND))
    );
    // 「视图」中的终端和 Git 日志随模块的开关出现。
    let (terminal, log) = (Action::ToggleTerminal.title(), Action::GitShowLog.title());
    assert!(item(&app, 3, terminal).is_none() && item(&app, 3, log).is_none());
    app.config.terminal_enabled = Some(true);
    assert!(item(&app, 3, terminal).is_some());

    let (tag, _) = item(&app, 3, Action::ShowCommands.title()).unwrap();
    app.run_command_menu(tag);
    assert!(app.overlays.picker.open);
}
