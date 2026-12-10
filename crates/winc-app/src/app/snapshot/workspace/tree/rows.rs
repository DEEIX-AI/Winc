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
