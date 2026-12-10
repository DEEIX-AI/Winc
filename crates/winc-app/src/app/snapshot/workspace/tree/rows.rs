//! 文件树各行的测试：合并的目录、过长的名称和悬停时的展开。

use super::*;

#[test]
fn new_entry_row_follows_the_selection_and_reports_errors() {
    let dir = sample_folder("new-row-dir");
    let mut app = app_with(&dir.join("a.txt"), false);
    paint(&mut app);

    // 选中目录 `src`：输入行插在 `src` 的子树第一行，缩进比 `src` 深一级。
    let src = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().selected = Some(src);
    app.run_tree_tool(TreeTool::NewFile);
    assert_eq!(app.name_input_row(), Some((src + 1, 1)));
    assert_eq!(
        app.name_input_rect().unwrap().y,
        app.layout.tree.y + (src as f32 + 1.0) * TREE_ROW
    );

    // 名称输入框的起点与普通行的名称相同：缩进 + 箭头 + 图标 + 间隔，并随横向滚动偏移。
    let name_x = |app: &App, depth: usize| {
        let tree = app.layout.tree;
        tree.x + 48.0 + depth as f32 * TREE_INDENT - app.panels.tree.scroll_x
    };
    paint(&mut app);
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().field.view.area.x,
        name_x(&app, 1)
    );
    app.panels.tree.scroll_x = 12.0;
    paint(&mut app);
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().field.view.area.x,
        name_x(&app, 1)
    );
    app.panels.tree.scroll_x = 0.0;

    // 收起的目录：先展开，输入行落在子行的第一行；展开走动画流程（离屏测试中直接到位）。
    app.close_name_input();
    let target = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().selected = Some(target);
    app.editor.workspace.as_mut().unwrap().toggle(target);
    assert!(!app.editor.workspace.as_ref().unwrap().rows()[target].expanded);
    app.run_tree_tool(TreeTool::NewFolder);
    assert!(app.editor.workspace.as_ref().unwrap().rows()[target].expanded);
    assert_eq!(
        app.name_input_row().map(|(index, _)| index),
        Some(target + 1)
    );

    // 名称已存在：输入行保留，原因显示在右侧，磁盘上不做修改。
    app.edit_field(|f| f.insert("main.rs"));
    app.submit_name_input();
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().error.as_deref(),
        Some("已存在同名项")
    );
    assert_eq!(app.focus, Focus::Prompt);

    // 换用新名称再提交，即可创建成功。
    app.edit_field(|f| {
        f.select_all();
        f.insert("helper.rs")
    });
    app.submit_name_input();
    assert!(dir.join("src/helper.rs").exists());
    assert!(app.panels.name_input.is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn clicks_during_a_folder_animation_land_on_the_row_you_see() {
    let dir = search_folder("tree-motion-hit");
    let mut app = app_with(&dir, false);
    let src = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().toggle(src);
    paint(&mut app);
    let removed: Vec<_> = app.editor.workspace.as_ref().unwrap().rows()[src + 1..src + 3].to_vec();

    // 收起 `src` 的动画刚开始：两个子行仍画在原位，`src` 后面的那一项（数据中是第 `src + 1` 行）
    // 画在这两个子行下方。
    app.editor.workspace.as_mut().unwrap().toggle(src);
    app.panels.tree.motion = Some(crate::app::TreeMotion {
        parent: src,
        count: 2,
        expanding: false,
        removed,
        clock: Clock::new(TREE_ANIMATION),
    });
    let slot_y = |v: usize| app.layout.tree.y + v as f32 * TREE_ROW + TREE_ROW / 2.0;
    assert_eq!(app.tree_row_at(slot_y(src + 3)), Some(src + 1));
    // 正在收起的子行已经不在文件树数据中，不会被点中。
    assert_eq!(app.tree_row_at(slot_y(src + 1)), None);
    assert_eq!(app.tree_row_at(slot_y(src)), Some(src));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn another_input_taking_focus_finishes_the_name_being_typed() {
    let dir = search_folder("name-input-focus");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join("src/main.rs"));

    // 输入名称后再按 ⌃G：名称先提交，跳转条使用自己的输入框，输入不会进入名称。
    app.editor.workspace.as_mut().unwrap().selected = None;
    app.start_new_entry(false);
    app.edit_field(|f| f.insert("notes.md"));
    app.open_goto();
    assert!(root.join("notes.md").is_file());
    assert!(app.panels.name_input.is_none());
    app.edit_field(|f| f.insert("2"));
    assert_eq!(app.bars.goto_input.as_ref().unwrap().text(), "2");
    app.close_prompt();

    // 没有输入任何内容就回车：输入行收起，焦点回到文件树，而不是停在已经消失的输入框上。
    app.start_new_entry(false);
    app.submit_name_input();
    assert!(app.panels.name_input.is_none());
    assert_eq!(app.focus, Focus::Tree);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn pressing_elsewhere_while_naming_commits_and_focuses_what_was_pressed() {
    let dir = sample_folder("name-input-press");
    let mut app = app_with(&dir.join("short.rs"), false);
    crate::app::snapshot::terminal::show_terminal(&mut app, "hello");
    paint(&mut app);
    for (from, name, focus) in [
        ("a.txt", "b.txt", Focus::Terminal),
        ("b.txt", "c.txt", Focus::Editor),
        ("c.txt", "d.txt", Focus::Tree),
    ] {
        let from = dir.join(from);
        app.start_rename(&from);
        app.edit_field(|f| {
            f.set_text(name);
            false
        });
        paint(&mut app);
        let l = app.layout;
        let at = match focus {
            Focus::Terminal => (
                l.terminal.x + l.terminal.w / 2.0,
                l.terminal.y + l.terminal.h / 2.0,
            ),
            Focus::Editor => (l.text.x + l.text.w / 2.0, l.text.y + l.text.h / 2.0),
            _ => (l.tree.x + 40.0, l.tree.y + 10.0),
        };
        click(&mut app, at);
        assert_eq!(app.focus, focus, "{name}");
        assert!(app.panels.name_input.is_none(), "{name}");
        assert!(dir.join(name).exists(), "{name}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_command_that_moves_focus_finishes_the_inputs_it_left() {
    use crate::keymap::Action;

    let dir = sample_folder("name-input-command");
    let mut app = app_with(&dir.join("short.rs"), false);
    crate::app::snapshot::terminal::show_terminal(&mut app, "hello");
    paint(&mut app);

    app.start_new_entry(false);
    app.run_action(Action::FocusTerminal1);
    assert!(app.panels.name_input.is_none());
    // 焦点被还给已经收尾的输入框：回到文件树。
    app.set_focus(Focus::Prompt);
    assert_eq!(app.focus, Focus::Tree);

    app.open_terminal_rename(0);
    app.run_action(Action::NewFile);
    assert!(app.terminal.rename.is_none());
    assert_eq!(app.focus, Focus::Editor);
    app.set_focus(Focus::TerminalRename);
    assert_eq!(app.focus, Focus::Terminal);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn clicking_a_merged_folder_selects_that_level() {
    let (mut app, root, row) = compact_app("compact-click");
    let main = root.join("src/main");
    let y = app.tree_row_top(row) + TREE_ROW / 2.0;
    let x = segment_x(&app, row, &main);
    let count = app.editor.workspace.as_ref().unwrap().rows().len();

    // 单击选中点中的那一级，同时收起这一行；新建的内容放进这一级。
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.segment(), Some(main.as_path()));
    assert_eq!(ws.target_dir(), main);
    assert!(ws.rows().len() < count);
    assert_eq!(app.shortcut_target(), Some(main.clone()));
    paint(&mut app);

    // 点在图标上选中这一行本身。
    app.on_mouse_move(app.layout.tree.x + 12.0, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.segment(), None);
    assert_eq!(ws.target_dir(), root.join("src/main/java"));
}

#[test]
fn renaming_a_merged_folder_changes_only_that_level() {
    let (mut app, root, row) = compact_app("compact-rename");
    let main = root.join("src/main");

    app.start_rename(&main);
    let entry = app.panels.name_input.as_mut().unwrap();
    assert_eq!(entry.field.text(), "main");
    entry.field.set_text("core");
    app.submit_name_input();
    assert!(root.join("src/core/java/a").is_dir());
    assert_eq!(
        app.editor.workspace.as_ref().unwrap().rows()[row].label(),
        "src/core/java"
    );
}

#[test]
fn dragging_onto_a_merged_row_drops_into_the_folder_under_the_pointer() {
    let (mut app, root, _) = compact_app("compact-drop");
    std::fs::write(root.join("note.txt"), "").unwrap();
    app.editor.workspace.as_mut().unwrap().refresh();
    paint(&mut app);
    let row = row_of(&app, "java");
    let main = root.join("src/main");
    let java = root.join("src/main/java");
    let file = row_of(&app, "note.txt");
    let (x, y) = tree_row_center(&app, file);
    let top = app.tree_row_top(row) + TREE_ROW / 2.0;

    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    // 鼠标在中间的一级上：放进那一级；在最后一级或名称以外：放进这一行本身。
    app.on_mouse_move(segment_x(&app, row, &main), top);
    assert_eq!(app.tree_dragging().unwrap().target, Some(main.clone()));
    paint(&mut app);
    app.on_mouse_move(segment_x(&app, row, &java), top);
    assert_eq!(app.tree_dragging().unwrap().target, Some(java.clone()));
    app.on_mouse_move(app.layout.tree.right() - 8.0, top);
    assert_eq!(app.tree_dragging().unwrap().target, Some(java));

    // 移到中间的一级松开，确认后文件进入那一级。
    app.on_mouse_move(segment_x(&app, row, &main), top);
    app.on_mouse_up(MouseButton::Left);
    app.confirm_move(&[root.join("note.txt")], &main, false);
    assert!(main.join("note.txt").is_file());
}

#[test]
fn dragging_past_the_sidebar_reaches_merged_folders_that_do_not_fit() {
    let dir = sample_folder("compact-drop-overflow");
    let root = dir.join("project");
    let names = [
        "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
    ];
    let deep: PathBuf = names.iter().collect();
    std::fs::create_dir_all(root.join(&deep).join("x")).unwrap();
    std::fs::create_dir_all(root.join(&deep).join("y")).unwrap();
    std::fs::write(root.join("note.txt"), "").unwrap();
    let mut app = app_with(&root, true);
    app.panels.sidebar.width = 230.0;
    let root = app.editor.root().unwrap().to_path_buf();
    let row = row_of(&app, "alpha");
    app.editor.workspace.as_mut().unwrap().toggle(row);
    paint(&mut app);
    let golf = root.join("alpha/bravo/charlie/delta/echo/foxtrot/golf");
    let file = row_of(&app, "note.txt");
    let (x, y) = tree_row_center(&app, file);
    let top = app.tree_row_top(row) + TREE_ROW / 2.0;

    // 拖到放不下名称的一行上：编辑区上方继续绘制完整名称。
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(app.layout.tree.right() - 4.0, top);
    paint(&mut app);
    let (rect, index) = app.panels.tree.overflow.unwrap();
    assert_eq!(index, row);

    // 继续移到那一段上的某一级：放进那一级。
    let at = segment_x(&app, row, &golf);
    assert!(at > rect.x && at < rect.right(), "{at} {rect:?}");
    app.on_mouse_move(at, top);
    assert_eq!(app.tree_dragging().unwrap().target, Some(golf.clone()));
    paint(&mut app);
    assert!(app.panels.tree.overflow.is_some());

    // 移开到编辑区：不再有放置目标。
    app.on_mouse_move(rect.right() + 40.0, top);
    paint(&mut app);
    app.on_mouse_move(rect.right() + 41.0, top);
    assert_eq!(app.tree_dragging().unwrap().target, None);
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn tree_sort_order_setting_resorts_open_file_tree_and_resets_to_name() {
    use std::time::{Duration, SystemTime};
    use winc_config::TreeSortOrder;

    let dir = sample_folder("tree-sort-order-setting");
    let root = dir.join("project");
    std::fs::create_dir_all(root.join("folder")).unwrap();
    std::fs::write(root.join("a.txt"), "a").unwrap();
    std::fs::write(root.join("b.txt"), "b").unwrap();
    std::fs::write(root.join("c.txt"), "c").unwrap();
    let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    for (name, offset) in [("a.txt", 10), ("b.txt", 30), ("c.txt", 20)] {
        std::fs::File::options()
            .write(true)
            .open(root.join(name))
            .unwrap()
            .set_modified(base + Duration::from_secs(offset))
            .unwrap();
    }

    let mut app = app_with(&root, false);
    let names = |app: &App| -> Vec<String> {
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .map(|e| e.name.clone())
            .collect()
    };
    assert_eq!(names(&app), ["folder", "a.txt", "b.txt", "c.txt"]);

    // 打开设置页的排序方式菜单并切换到「修改时间」：立即重排文件树并写入配置。
    assert_eq!(Setting::TreeSortOrder.page(), SettingsPage::Files);
    app.open_settings();
    app.settings_show_page(SettingsPage::Files);
    paint(&mut app);
    app.settings_open_menu(Setting::TreeSortOrder);
    assert!(app.menu_checked(MenuCommand::TreeSortOrder(0)));
    app.run_menu_command(MenuCommand::TreeSortOrder(1));
    assert_eq!(app.config.tree_sort_order, Some(TreeSortOrder::Modified));
    assert_eq!(names(&app), ["folder", "b.txt", "c.txt", "a.txt"]);

    // 恢复默认设置：退回按名称排序。
    app.settings_reset(Setting::TreeSortOrder);
    assert_eq!(app.config.tree_sort_order, None);
    assert_eq!(names(&app), ["folder", "a.txt", "b.txt", "c.txt"]);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 排除的条目：设置页填写的规则替换默认名单，保存项目的 `.winc/config.json` 后追加其中的
/// 规则；文件树和快速打开随即重新列出，恢复默认后回到默认名单。
#[test]
fn excluded_files_follow_the_setting_and_the_project_config() {
    let dir = sample_folder("files-exclude");
    let root = dir.join("project");
    for file in [
        ".git/HEAD",
        "build/out.txt",
        "src/main.rs",
        ".winc/config.json",
    ] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "{}").unwrap();
    }
    let mut app = app_with(&root, false);
    let root = app.editor.root().unwrap().to_path_buf();
    let listed = |app: &mut App| {
        let ws = app.editor.workspace.as_ref().unwrap();
        let rows: Vec<String> = ws.rows().iter().map(|e| e.name.clone()).collect();
        app.open_picker();
        app.overlays.picker.input.set_text("");
        app.picker_refresh();
        let picker = &app.overlays.picker;
        let mut files: Vec<String> = (picker.hits.iter())
            .map(|&i| picker.index.file(i).unwrap().path.to_owned())
            .collect();
        files.sort();
        app.close_picker();
        (rows, files)
    };
    let (rows, files) = listed(&mut app);
    assert_eq!(rows, [".winc", "build", "src"]);
    assert_eq!(files, [".winc/config.json", "build/out.txt", "src/main.rs"]);

    app.open_settings();
    app.settings_show_page(SettingsPage::Files);
    app.settings_start_editing(Setting::FilesExclude);
    app.edit_field(|f| {
        f.select_all();
        f.insert("build, .winc")
    });
    app.settings_commit_field();
    let patterns = ["build", ".winc"].map(String::from);
    assert_eq!(app.config.files_exclude.as_deref(), Some(&patterns[..]));
    let (rows, files) = listed(&mut app);
    assert_eq!(rows, [".git", "src"]);
    assert_eq!(files, [".git/HEAD", "src/main.rs"]);

    app.close_settings();
    app.open_path(&root.join(".winc/config.json"));
    let config = app.editor.active().unwrap().id;
    app.run_action(crate::keymap::Action::SelectAll);
    let text = r#"{ "files": { "exclude": ["src"] } }"#;
    app.run(winc_editor::Command::Insert(text.to_owned()));
    assert!(app.save_document(config, None));
    // 打开过的配置文件仍作为最近打开的文件列出。
    let (rows, files) = listed(&mut app);
    assert_eq!(rows, [".git"]);
    assert_eq!(files, [".git/HEAD", ".winc/config.json"]);

    app.settings_reset(Setting::FilesExclude);
    assert_eq!(app.config.files_exclude, None);
    let (rows, files) = listed(&mut app);
    // 打开配置文件时展开了 `.winc`。
    assert_eq!(rows, [".winc", "config.json", "build"]);
    assert_eq!(files, [".winc/config.json", "build/out.txt"]);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 打开「显示文件详情」后，文件树在后台读出各文件的大小和修改时间，鼠标停在文件上时提示；目录
/// 没有提示。关闭后不再提示，也不再要求读出。
#[test]
fn the_file_details_setting_shows_size_and_time_on_hover() {
    let dir = sample_folder("tree-details-setting");
    let root = dir.join("project");
    std::fs::create_dir_all(root.join("folder")).unwrap();
    std::fs::write(root.join("a.txt"), "abc").unwrap();
    let mut app = app_with(&root, false);
    let row = |app: &App, name: &str| {
        let ws = app.editor.workspace.as_ref().unwrap();
        ws.rows().iter().position(|e| e.name == name).unwrap()
    };
    let file = row(&app, "a.txt");
    assert_eq!(app.tree_details_of(file), None);

    app.settings_toggle(Setting::TreeDetails);
    assert_eq!(app.config.tree_show_details, Some(true));
    // 文件树的行要计时，提示才会弹出。
    assert!(crate::app::Hover::TreeRow(file).has_tooltip());
    let tip = app.tree_details_of(file).unwrap();
    assert!(
        tip.starts_with("3 B · ") && tip.ends_with(char::is_numeric),
        "{tip}"
    );
    assert_eq!(app.tree_details_of(row(&app, "folder")), None);

    app.settings_toggle(Setting::TreeDetails);
    assert_eq!(app.tree_details_of(file), None);
    assert!(!app.editor.workspace.as_ref().unwrap().listing().details);
    let _ = std::fs::remove_dir_all(&dir);
}
