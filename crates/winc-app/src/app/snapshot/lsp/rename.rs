//! 就地重命名的应用测试：各处出现同步编辑，确认、取消与撤销记录，状态栏提示。

use winc_core::Selection;
use winc_editor::Command;
use winit::keyboard::{Key, NamedKey};

use super::interactive::{attach, count, ready, text};
use super::*;

/// 在第三、四行写入两处对 `main` 的引用，光标回到第一行的名称之后。
fn add_references(app: &mut App) {
    app.jump_to(2, 0, 0);
    app.run(Command::Insert(
        "    main();\n    let entry = main;\n".into(),
    ));
    app.jump_to(0, 7, 0);
}

/// 通过实际命令开始重命名，等到服务器给出各处出现后进入编辑。
fn open_rename(app: &mut App) {
    app.show_lsp_rename();
    wait_for(app, App::lsp_renaming);
}

/// 在编辑区按下 `key`，返回重命名是否处理了该键。
fn press(app: &mut App, key: NamedKey) -> bool {
    app.lsp_rename_key(&Key::Named(key))
}

/// 返回当前文档的撤销版本号与是否有可重做的修改。
fn history(app: &App) -> (u64, bool) {
    let doc = app.editor.active().unwrap();
    (doc.history.version(), doc.history.redo_origin().is_some())
}

/// 确认名称整体选中，输入、删除与粘贴在各处同步进行，编辑限制在名称之内。
#[test]
fn lsp_rename_edits_every_occurrence_in_place() {
    let (mut app, dir, trace) = ready("lsp-rename-linked");
    add_references(&mut app);
    let original = text(&app);
    open_rename(&mut app);
    assert_eq!(count(&trace, "textDocument/documentHighlight"), 1);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection, Selection::new(3, 7));
    assert_eq!(doc.extra_selections().len(), 2);
    let marks = app.lsp_rename_marks(doc).unwrap();
    let line = |n: usize| doc.text().line_start(n);
    let expected = [3..7, line(2) + 4..line(2) + 8, line(3) + 16..line(3) + 20];
    assert_eq!(marks.ranges, expected);
    assert_eq!((marks.primary, &marks.lines[..]), (0, &[0, 2, 3][..]));

    app.run(Command::Insert("port".into()));
    assert_eq!(text(&app), original.replace("main", "port"));
    app.run(Command::Backspace { word: false });
    app.run(Command::Paste("ts".into()));
    assert_eq!(text(&app), original.replace("main", "ports"));
    // 光标移到名称开头后退格不删除名称之外的字符；换行与制表符不进入名称。
    app.run(Command::MoveLeft {
        word: true,
        extend: false,
    });
    assert!(app.lsp_renaming());
    app.run(Command::Backspace { word: false });
    app.run(Command::Insert("\t".into()));
    app.run(Command::Paste("a\nb".into()));
    assert!(press(&mut app, NamedKey::Tab));
    assert_eq!(text(&app), original.replace("main", "ports"));
    app.run(Command::Insert("_".into()));
    assert_eq!(text(&app), original.replace("main", "_ports"));
    let heads: Vec<usize> = (app.editor.active().unwrap().selections().0)
        .iter()
        .map(|s| s.head)
        .collect();
    let doc = app.editor.active().unwrap();
    let line = |n: usize| doc.text().line_start(n);
    assert_eq!(heads, [4, line(2) + 5, line(3) + 17]);
    // 名称内的撤销只撤回临时修改。
    app.run(Command::Undo);
    assert_eq!(text(&app), original.replace("main", "ports"));
    assert!(press(&mut app, NamedKey::Escape));
    assert_eq!(text(&app), original);
    finish_server_fixture(app, dir);
}

/// 确认 `Esc` 恢复原文和开始前的选区，不发出请求，也不留下撤销记录。
#[test]
fn lsp_rename_escape_restores_without_history() {
    let (mut app, dir, trace) = ready("lsp-rename-cancel");
    add_references(&mut app);
    let original = text(&app);
    // 开始前有两个光标：取消后全部恢复。
    let doc = app.editor.active_mut().unwrap();
    doc.set_selections(vec![Selection::point(1), Selection::point(7)], 1);
    let before = (history(&app), app.editor.active().unwrap().selections());
    open_rename(&mut app);
    app.run(Command::Insert("x".into()));
    app.run(Command::Insert("y".into()));
    assert!(press(&mut app, NamedKey::Escape));
    assert!(!app.lsp_renaming());
    assert_eq!(text(&app), original);
    let after = (history(&app), app.editor.active().unwrap().selections());
    assert_eq!(after, before);
    // 撤销的是重命名之前写入的引用。
    app.run(Command::Undo);
    assert_eq!(text(&app), "fn main() {\n    println!(\"hello\");\n}\n");
    assert_eq!(count(&trace, "textDocument/rename"), 0);
    finish_server_fixture(app, dir);
}

/// 确认服务器拒绝重命名时文本保持原样，并提示无法应用修改。
#[test]
fn lsp_rename_failure_keeps_the_original_text() {
    let (app, dir, key, _) = server_app("lsp-rename-error", false);
    let error = r#"id=${body#*'"id":'}; id=${id%%,*}; send "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32602,\"message\":\"invalid name\"}}""#;
    let script = SERVER.replace(
        r#"reply "{\"changes\":{\"$uri\":$edit,\"$other\":$edit}}""#,
        error,
    );
    assert_ne!(script, SERVER);
    winc_backend::testing::write_script(&key.program, &script);
    let mut app = attach(app, key);
    let original = text(&app);
    open_rename(&mut app);
    app.run(Command::Insert("1x".into()));
    app.commit_lsp_rename();
    let failed = |app: &App| {
        (app.jumps.name_hint.as_ref()).is_some_and(|hint| hint.text == t!("lsp-edit-failed"))
    };
    wait_for(&mut app, failed);
    assert_eq!(text(&app), original);
    assert!(!app.editor.active().unwrap().is_dirty());
    finish_server_fixture(app, dir);
}

/// 确认重命名期间从磁盘重新读取的内容得到保留，重命名随之结束。
#[test]
fn lsp_rename_keeps_content_reloaded_from_disk() {
    let (mut app, dir, _) = ready("lsp-rename-reload");
    open_rename(&mut app);
    let disk = "fn main() {\n    reloaded();\n}\n";
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(dir.join("short.rs"), disk).unwrap();
    app.check_disk();
    wait_for(&mut app, |app| text(app) == disk);
    app.check_lsp_rename();
    assert!(!app.lsp_renaming());
    app.cancel_lsp_rename();
    assert_eq!(text(&app), disk);
    finish_server_fixture(app, dir);
}
