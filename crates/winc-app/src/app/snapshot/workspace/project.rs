//! 项目文件的测试：打开项目、目录变化写回、另存为、从会话按项目文件恢复、无效的文件。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

/// 规范化后的目录 `dir`。
fn canonical(dir: PathBuf) -> PathBuf {
    winc_config::files::canonicalize(&dir).unwrap()
}

/// 项目菜单中列出的命令。
fn project_menu(app: &mut App) -> Vec<MenuCommand> {
    app.open_context_menu(MenuTarget::Project, (10.0, 10.0));
    let menu = app.overlays.context_menu.take().unwrap();
    (menu.entries.into_iter())
        .filter_map(|entry| match entry {
            MenuEntry::Item(command, _) => Some(command),
            _ => None,
        })
        .collect()
}

/// 打开项目文件：第一个目录是打开的目录，其余为附加的目录，窗口用项目文件的名字；之后增减目录
/// 写回项目文件，注释、其他内容和显示名保留。
#[test]
fn a_project_file_opens_its_folders_and_records_changes() {
    let main = canonical(sample_folder("project-main"));
    let docs = canonical(sample_folder("project-docs"));
    let extra = canonical(sample_folder("project-extra"));
    let file = main.join("team.winc-project");
    // 重复的主目录在窗口中只显示一次，载入项目时不能改写文件。
    let text = r#"{
    // 团队项目
    "folders": [
        { "path": "." },
        { "path": "." },
        { "path": "../project-docs", "name": "文档" }
    ],
    "settings": {}
}
"#;
    std::fs::write(&file, text).unwrap();

    let mut app = app_with(&main, false);
    app.open_from_outside(&file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    assert_eq!(app.editor.root(), Some(main.as_path()));
    assert_eq!(app.extra_folders(), std::slice::from_ref(&docs));
    let workspace = app.editor.workspace.as_ref().unwrap();
    assert_eq!(workspace.project(), Some(file.as_path()));
    assert_eq!(
        workspace.rows()[workspace.row_of(&docs).unwrap()].label(),
        "文档"
    );
    assert_eq!(workspace.name, "team");
    assert!(
        app.editor
            .documents
            .iter()
            .all(|doc| doc.path.as_deref() != Some(&file))
    );

    // 只改变显示名，目录列表不变时也应更新，清空后恢复真实目录名。
    let mut project = app.project_of(&file).unwrap();
    project.names.clear();
    app.load_project(&project);
    let workspace = app.editor.workspace.as_ref().unwrap();
    let row = &workspace.rows()[workspace.row_of(&docs).unwrap()];
    assert_eq!(row.label(), "project-docs");
    app.load_project(&app.project_of(&file).unwrap());

    // 项目的默认名称取自项目文件，也可以起名或另存为。
    let menu = project_menu(&mut app);
    assert!(menu.contains(&MenuCommand::SaveProjectAs));
    // 窗口内打开（文件树、快速打开）时作为文本编辑。
    app.open_path(&file);
    let active = app.editor.active().and_then(|doc| doc.path.clone());
    assert_eq!(active.as_deref(), Some(file.as_path()));
    assert!(menu.contains(&MenuCommand::RenameGroup));

    app.add_folder(&extra);
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.starts_with("{\n    // 团队项目\n"), "{saved}");
    assert!(
        saved.contains("{ \"path\": \"../project-docs\", \"name\": \"文档\" },"),
        "{saved}"
    );
    assert!(
        saved.contains("{ \"path\": \"../project-extra\" }\n    ],\n    \"settings\": {}"),
        "{saved}"
    );
    // 现场和最近列表按项目文件记。
    let session = app.state.session_for(&file).unwrap();
    assert_eq!(session.project.as_deref(), Some(file.as_path()));
    assert_eq!(app.state.recent.first(), Some(&file));

    // 拖动附加顶层目录可重排顺序并写回项目文件，主目录位置与磁盘路径不变。
    let extra_row = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .row_of(&extra)
        .unwrap();
    let docs_row = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .row_of(&docs)
        .unwrap();
    let tree = app.layout.tree;
    let from_y = tree.y + (extra_row as f32 + 0.5) * winc_theme::TREE_ROW;
    let to_y = tree.y + (docs_row as f32 + 0.1) * winc_theme::TREE_ROW;
    let x = tree.x + 24.0;
    app.panels.tree.drag = Some(crate::app::TreeDrag::new(
        app.editor.workspace.as_ref().unwrap(),
        extra_row,
        (x, from_y),
    ));
    app.drag_tree_item(x, to_y);
    assert!(app.tree_dragging().unwrap().folder_insert.is_some());
    assert_eq!(app.tree_dragging().unwrap().target, None);
    app.release_tree_item();
    assert_eq!(app.editor.root(), Some(main.as_path()));
    assert_eq!(app.extra_folders(), [extra.clone(), docs.clone()]);
    let reordered = winc_config::read_project(&file).unwrap();
    let paths: Vec<_> = reordered
        .iter()
        .map(|f| winc_config::files::canonicalize(&f.path).unwrap())
        .collect();
    assert_eq!(paths, [main.clone(), extra.clone(), docs.clone()]);
    assert_eq!(reordered[2].name.as_deref(), Some("文档"));
    assert!(docs.is_dir() && extra.is_dir());

    // 移除到只剩打开的目录：名字仍是项目的。
    app.remove_folder(&docs);
    app.remove_folder(&extra);
    assert_eq!(app.editor.workspace.as_ref().unwrap().name, "team");
    let folders = winc_config::read_project(&file).unwrap();
    assert_eq!(folders.len(), 1);
    let _ = std::fs::remove_dir_all(&main);
    let _ = std::fs::remove_dir_all(&docs);
    let _ = std::fs::remove_dir_all(&extra);
}

/// 其他编辑器的项目文件只读：按其中的目录打开，以文件名为这一组的名字，增减目录不改写原文件；
/// 可以另存为 Winc 的项目文件。
#[test]
fn foreign_project_files_open_read_only() {
    let main = canonical(sample_folder("project-vscode-main"));
    let docs = canonical(sample_folder("project-vscode-docs"));
    let extra = canonical(sample_folder("project-vscode-extra"));
    let file = main.join("team.code-workspace");
    let text = "{\n  // VS Code\n  \"folders\": [{ \"path\": \".\", \"name\": \"App\" }, { \"path\": \"../project-vscode-docs\" }],\n  \"settings\": {}\n}\n";
    std::fs::write(&file, text).unwrap();
    let mut app = blank_app(false);
    app.open_from_outside(&file);
    assert_eq!(app.editor.root(), Some(main.as_path()));
    assert_eq!(app.extra_folders(), std::slice::from_ref(&docs));
    let workspace = app.editor.workspace.as_ref().unwrap();
    assert_eq!(workspace.project(), None);
    assert!(app.alias_project(&docs).is_none());
    assert_eq!(
        workspace.rows()[workspace.row_of(&main).unwrap()].label(),
        "App"
    );
    assert_eq!(workspace.name, "team");

    app.add_folder(&extra);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    let session = app.state.session_for(&main).unwrap();
    assert_eq!(session.folders, [docs.clone(), extra.clone()]);
    assert_eq!(session.project, None);
    app.save_project_as(main.join("team"));
    let saved = winc_config::read_project(&main.join("team.winc-project")).unwrap();
    assert_eq!(saved.len(), 3);
    assert_eq!(saved[0].name.as_deref(), Some("App"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    for dir in [&main, &docs, &extra] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// 项目文件列出的目录不可用时，打开项目和增减其他目录都不把它从文件中删除。
#[test]
fn unavailable_folders_stay_in_the_project_file() {
    let main = canonical(sample_folder("project-kept-main"));
    let extra = canonical(sample_folder("project-kept-extra"));
    let file = main.join("team.winc-project");
    let gone = "{ \"path\": \"../project-kept-gone\", \"name\": \"web\" }";
    let text = format!("{{\n    \"folders\": [{{ \"path\": \".\" }}, {gone}]\n}}\n");
    std::fs::write(&file, &text).unwrap();

    let mut app = blank_app(false);
    app.open_path(&main);
    app.open_from_outside(&file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);

    app.add_folder(&extra);
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains(gone), "{saved}");
    assert!(saved.contains("project-kept-extra"), "{saved}");
    for dir in [&main, &extra] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_folder_alias_only_changes_the_project_after_confirmation() {
    let main = canonical(sample_folder("alias-main"));
    let docs = canonical(sample_folder("alias-docs"));
    let file = main.join("alias.winc-project");
    let text = r#"{"folders":[{"path":"."},{"path":"../alias-docs","name":"文档"}]}"#;
    std::fs::write(&file, text).unwrap();
    let mut app = blank_app(false);
    app.open_from_outside(&file);
    app.open_context_menu(MenuTarget::Tree(Some(docs.clone())), (20.0, 20.0));
    app.run_menu_command(MenuCommand::EditFolderAlias);
    let type_name = |app: &mut App, value: &str| {
        app.panels
            .name_input
            .as_mut()
            .unwrap()
            .field
            .set_text(value);
    };
    type_name(&mut app, "取消");
    app.close_prompt();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    for (input, expected) in [(" 订单 ", Some("订单")), (" ", None)] {
        app.ask_folder_alias(&docs);
        type_name(&mut app, input);
        app.submit_prompt();
        let ws = app.editor.workspace.as_ref().unwrap();
        assert_eq!(ws.folder_alias(&docs), expected);
        assert_eq!(
            winc_config::read_project(&file).unwrap()[1].name.as_deref(),
            expected
        );
        assert!(docs.is_dir());
    }
    app.ask_folder_alias(&docs);
    type_name(&mut app, "取消");
    let tree = app.layout.tree;
    click(&mut app, (tree.x + 40.0, tree.y + 8.0));
    assert!(app.panels.name_input.is_none());
    assert_eq!(winc_config::read_project(&file).unwrap()[1].name, None);
    app.save_folder_alias(&file, &docs, None, "资料");
    app.save_folder_alias(&file, &main, None, "资料");
    let ws = app.editor.workspace.as_ref().unwrap();
    let label = |path: &Path| ws.rows()[ws.row_of(path).unwrap()].label();
    assert_ne!(label(&main), label(&docs));
    // 目标的目录相同但名称不同，另存时只携带原始别名。
    let file = main.join("copy.winc-project");
    std::fs::write(&file, text).unwrap();
    app.save_project_as(file.clone());
    let saved = winc_config::read_project(&file).unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().all(|f| f.name.as_deref() == Some("资料")));
    // 自动生成的同名提示也可能是另一个目录的自定义名称。
    let third = canonical(sample_folder("alias-third"));
    app.add_folder(&third);
    app.save_folder_alias(&file, &third, None, "资料 (alias-docs)");
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(
        ws.rows()[ws.row_of(&third).unwrap()].label(),
        "资料 (alias-docs)"
    );
    assert_ne!(
        ws.rows()[ws.row_of(&docs).unwrap()].label(),
        ws.rows()[ws.row_of(&third).unwrap()].label()
    );
    app.open_context_menu(MenuTarget::Tree(Some(docs.clone())), (20.0, 20.0));
    app.run_menu_command(MenuCommand::ResetFolderAlias);
    assert_eq!(winc_config::read_project(&file).unwrap()[1].name, None);
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.rows()[ws.row_of(&docs).unwrap()].label(), "alias-docs");
    app.open_path(&file);
    app.run(winc_editor::Command::Insert(" ".into()));
    assert!(app.editor.active().unwrap().is_dirty());
    let saved = std::fs::read_to_string(&file).unwrap();
    app.save_folder_alias(&file, &docs, None, "草稿");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
    assert_eq!(
        app.editor.workspace.as_ref().unwrap().folder_alias(&docs),
        None
    );
    let _ = std::fs::remove_dir_all(&main);
    let _ = std::fs::remove_dir_all(&third);
    let _ = std::fs::remove_dir_all(&docs);
}
