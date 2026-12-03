//! 就地重命名的应用测试：各处出现同步编辑，确认、取消与撤销记录，状态栏提示。

use winc_core::Selection;
use winc_editor::Command;
use winit::keyboard::{Key, NamedKey};

use super::interactive::{attach, count, ready, slow_resolve, text};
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

/// 返回服务器收到的各次重命名请求中的新名称。
fn new_names(trace: &Path) -> Vec<String> {
    let frames = std::fs::read_to_string(trace).unwrap_or_default();
    (frames.lines())
        .filter_map(|line| {
            let json = winc_config::Json::parse(line)?;
            let params = json.get("params")?;
            Some(params.get("newName")?.as_str()?.to_owned())
        })
        .collect()
}

/// 返回不支持准备重命名和文档高亮的服务器脚本：重命名不经查询直接开始。
fn without_queries() -> String {
    SERVER
        .replace(
            r#""renameProvider":{"prepareProvider":true}"#,
            r#""renameProvider":true"#,
        )
        .replace(r#""documentHighlightProvider":true,"#, "")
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

/// 确认回车撤回临时修改，按原位置发出请求，服务器的修改是唯一的一个撤销单元。
#[test]
fn lsp_rename_enter_commits_as_one_undo_step() {
    let (mut app, dir, trace) = ready("lsp-rename-commit");
    add_references(&mut app);
    let original = text(&app);
    let (version, _) = history(&app);
    open_rename(&mut app);
    app.run(Command::Insert("renamed".into()));
    assert!(press(&mut app, NamedKey::Enter));
    // 等待应答期间仍显示临时文本，状态栏说明正在重命名。
    assert_eq!(app.lsp_rename_state(), Some(true));
    assert_eq!(app.status_text().as_deref(), Some(t!("lsp-renaming")));
    assert_eq!(text(&app), original.replace("main", "renamed"));
    // 等待应答期间的输入被拒绝，服务器的修改仍然应用。
    app.run(Command::Insert("z".into()));
    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    app.run(Command::Insert("z".into()));
    wait_for(&mut app, |app| !app.lsp_renaming());
    // 服务器只修改第一行；临时修改没有留下撤销或重做记录。
    assert!(text(&app).starts_with("fn renamed("));
    assert!(!text(&app).contains('z'));
    assert!(text(&app).contains("    main();"));
    assert_eq!(new_names(&trace), ["renamed"]);
    let frames = std::fs::read_to_string(&trace).unwrap();
    let request = frames.lines().find(|l| l.contains("textDocument/rename"));
    assert!(
        request
            .unwrap()
            .contains(r#""position":{"line":0,"character":3}"#)
    );
    assert!(!history(&app).1);
    app.run(Command::Undo);
    assert_eq!(text(&app), original);
    assert_eq!(history(&app), (version, true));
    app.run(Command::Redo);
    assert!(text(&app).starts_with("fn renamed("));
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

/// 确认光标移出名称、点击名称以外的位置时确认重命名，点击名称内只移动光标。
#[test]
fn lsp_rename_commits_when_the_caret_leaves_the_name() {
    let (mut app, dir, trace) = ready("lsp-rename-leave");
    open_rename(&mut app);
    app.run(Command::Insert("port".into()));
    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    assert_eq!(app.lsp_rename_state(), Some(true));
    wait_for(&mut app, |app| text(app).starts_with("fn renamed("));
    assert_eq!(new_names(&trace), ["port"]);

    open_rename(&mut app);
    app.run(Command::Insert("dock".into()));
    paint(&mut app);
    let (x, y) = app.anchor_point(5).unwrap();
    let middle = y + app.fonts.line_height / 2.0;
    app.pointer.mouse = (x + 1.0, middle);
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert!(app.lsp_renaming());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection, Selection::point(5));
    let (x, y) = app.anchor_point(doc.text().line_start(1) + 4).unwrap();
    app.pointer.mouse = (x + 1.0, y + app.fonts.line_height / 2.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert_eq!(app.lsp_rename_state(), Some(true));
    wait_for(&mut app, |_| new_names(&trace).len() == 2);
    assert_eq!(new_names(&trace), ["port", "dock"]);
    finish_server_fixture(app, dir);
}

/// 确认名称未变或为空时结束重命名而不发出请求，文档没有修改。
#[test]
fn lsp_rename_without_a_new_name_sends_nothing() {
    let (mut app, dir, trace) = ready("lsp-rename-unchanged");
    let original = text(&app);
    open_rename(&mut app);
    assert!(press(&mut app, NamedKey::Enter));
    open_rename(&mut app);
    app.run(Command::Backspace { word: false });
    assert!(text(&app).starts_with("fn () {"));
    assert!(press(&mut app, NamedKey::Enter));
    open_rename(&mut app);
    app.run(Command::Insert("main".into()));
    app.run(Command::Newline);
    assert!(!app.lsp_renaming());
    assert_eq!(text(&app), original);
    assert!(!app.editor.active().unwrap().is_dirty());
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

/// 确认 Vim 模式下重命名期间按键照常输入名称、使用竖线光标，`Esc` 取消后回到普通模式。
#[test]
fn lsp_rename_types_like_insert_mode_under_vim() {
    let (mut app, dir, _) = ready("lsp-rename-vim");
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    app.vim_sync();
    let original = text(&app);
    open_rename(&mut app);
    app.vim_sync();
    assert_eq!(app.vim_mode(), None);
    assert!(app.vim_caret().is_none());
    assert_eq!(app.status_text().as_deref(), Some(t!("lsp-rename-hint")));
    app.run(Command::Insert("x".into()));
    assert!(text(&app).starts_with("fn x() {"));
    assert!(press(&mut app, NamedKey::Escape));
    assert_eq!(text(&app), original);
    app.vim_sync();
    assert_eq!(app.vim_mode(), Some(winc_vim::Mode::Normal));
    finish_server_fixture(app, dir);
}

/// 确认重命名期间其他途径对文档的修改得到保留：撤回的只是重命名自身的临时修改。
#[test]
fn lsp_rename_keeps_a_command_from_elsewhere() {
    let (mut app, dir, trace) = ready("lsp-rename-external");
    let original = text(&app);
    open_rename(&mut app);
    app.run(Command::Insert("x".into()));
    let doc = app.editor.active_mut().unwrap();
    doc.execute(Command::DocEnd { extend: false }, 10, 4);
    doc.execute(Command::Insert("// tail".into()), 10, 4);
    app.check_lsp_rename();
    assert!(!app.lsp_renaming());
    assert_eq!(text(&app), original.clone() + "// tail");
    app.run(Command::Undo);
    assert_eq!(text(&app), original);
    assert_eq!(count(&trace, "textDocument/rename"), 0);
    finish_server_fixture(app, dir);
}

/// 确认补全候选的附加修改在重命名期间到达时得到保留，重命名随之结束。
#[test]
fn lsp_rename_keeps_completion_edits_arriving_meanwhile() {
    let (app, dir, key, _) = server_app("lsp-rename-resolve", false);
    winc_backend::testing::write_script(&key.program, &slow_resolve());
    let mut app = attach(app, key);
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.run(Command::Insert("l".into()));
    super::interactive::idle(&mut app);
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Tab)));
    assert!(text(&app).starts_with("fn mainland("));
    // 解析的应答在 0.5 秒后到达，此时正在重命名。
    open_rename(&mut app);
    app.run(Command::Insert("x".into()));
    assert!(text(&app).starts_with("fn xland("));
    wait_for(&mut app, |app| text(app).starts_with("// imported\n"));
    app.check_lsp_rename();
    assert!(!app.lsp_renaming());
    assert!(text(&app).starts_with("// imported\nfn mainland("));
    app.cancel_lsp_rename();
    assert!(text(&app).starts_with("// imported\nfn mainland("));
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

/// 确认服务器在重命名期间要求修改该文档时被拒绝，文档不变。
#[test]
fn lsp_rename_refuses_workspace_edits_meanwhile() {
    // 名称中的 `lsp-stale-edit` 使测试服务器在执行命令 0.5 秒后才发来编辑请求。
    let (app, dir, key, trace) = server_app("lsp-stale-edit-rename", false);
    winc_backend::testing::write_script(&key.program, &without_queries());
    let mut app = attach(app, key);
    let original = text(&app);
    app.show_lsp_actions();
    wait_for(&mut app, |app| app.overlays.context_menu.is_some());
    app.run_menu_command(MenuCommand::LspApplyAction(0));
    wait_for(&mut app, |_| count(&trace, "workspace/executeCommand") == 1);
    // 服务器在睡眠期间不读取请求：重命名不经查询直接开始。
    app.jump_to(0, 7, 0);
    open_rename(&mut app);
    app.run(Command::Insert("x".into()));
    wait_for(&mut app, |_| {
        std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .contains(r#""id":"apply-1","result":{"applied":false"#)
    });
    assert!(app.lsp_renaming());
    assert!(press(&mut app, NamedKey::Escape));
    assert_eq!(text(&app), original);
    finish_server_fixture(app, dir);
}

/// 确认隐式确认重命名的编辑命令只确认，不在临时文本上执行。
#[test]
fn lsp_rename_commits_without_running_the_committing_edit() {
    let (mut app, dir, _) = ready("lsp-rename-implicit");
    open_rename(&mut app);
    app.run(Command::Insert("port".into()));
    app.run(Command::ToggleComment);
    wait_for(&mut app, |app| text(app).starts_with("fn renamed("));
    assert!(!text(&app).contains("//"));
    finish_server_fixture(app, dir);
}

/// 确认服务器迟迟不应答时保持「正在重命名」且文档不可编辑，按 `Esc` 取消后文本回到原样。
///
/// 重命名的时限较长（`WORKSPACE_REQUEST_TIMEOUT`），等待期间由用户决定是否取消。
#[test]
fn lsp_rename_without_a_response_can_be_cancelled() {
    let (app, dir, key, _) = server_app("lsp-rename-silent", false);
    let script = SERVER.replace(
        r#"reply "{\"changes\":{\"$uri\":$edit,\"$other\":$edit}}""#,
        ":",
    );
    assert_ne!(script, SERVER);
    winc_backend::testing::write_script(&key.program, &script);
    let mut app = attach(app, key);
    let original = text(&app);
    open_rename(&mut app);
    app.run(Command::Insert("port".into()));
    assert!(press(&mut app, NamedKey::Enter));
    let waiting = text(&app);
    std::thread::sleep(Duration::from_millis(300));
    app.poll_lsp(None);
    assert_eq!(app.status_text().as_deref(), Some(t!("lsp-renaming")));
    app.run(Command::Insert("x".into()));
    assert_eq!(text(&app), waiting);
    assert!(press(&mut app, NamedKey::Escape));
    assert_eq!(text(&app), original);
    assert!(!app.editor.active().unwrap().is_dirty());
    assert!(!app.lsp_renaming());
    finish_server_fixture(app, dir);
}

/// 确认重命名期间复制、剪切只作用于主选区：空选区复制名称、剪切不起作用，剪切选中的文字在各处
/// 同步删除。
#[test]
fn lsp_rename_copies_and_cuts_only_the_name() {
    let (mut app, dir, _) = ready("lsp-rename-copy");
    add_references(&mut app);
    let original = text(&app);
    open_rename(&mut app);
    app.run(Command::SelectAll);
    app.copy(false);
    assert_eq!(app.clipboard_text().as_deref(), Some("main"));
    app.run(Command::MoveRight {
        word: false,
        extend: false,
    });
    app.set_clipboard(String::new(), false);
    app.copy(false);
    assert_eq!(app.clipboard_text().as_deref(), Some("main"));
    app.copy(true);
    assert_eq!(text(&app), original);
    assert!(app.lsp_renaming());
    app.run(Command::MoveLeft {
        word: false,
        extend: true,
    });
    app.copy(true);
    assert_eq!(app.clipboard_text().as_deref(), Some("n"));
    assert_eq!(text(&app), original.replace("main", "mai"));
    assert!(press(&mut app, NamedKey::Escape));
    finish_server_fixture(app, dir);
}

/// 确认服务器不支持准备重命名和文档高亮时，以光标处的名称开始，只编辑名称本身。
#[test]
fn lsp_rename_falls_back_to_the_name_at_the_caret() {
    let (app, dir, key, trace) = server_app("lsp-rename-plain", false);
    let script = SERVER
        .replace(
            r#""renameProvider":{"prepareProvider":true}"#,
            r#""renameProvider":true"#,
        )
        .replace(r#""documentHighlightProvider":true,"#, "");
    winc_backend::testing::write_script(&key.program, &script);
    let mut app = attach(app, key);
    add_references(&mut app);
    open_rename(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection, Selection::new(3, 7));
    assert!(doc.extra_selections().is_empty());
    app.run(Command::Insert("port".into()));
    assert!(text(&app).starts_with("fn port() {\n    println!(\"hello\");\n    main();"));
    assert!(press(&mut app, NamedKey::Enter));
    wait_for(&mut app, |_| !new_names(&trace).is_empty());
    assert_eq!(count(&trace, "textDocument/prepareRename"), 0);
    assert_eq!(count(&trace, "textDocument/documentHighlight"), 0);
    finish_server_fixture(app, dir);
}

/// 确认锁定的文档不进入重命名，在状态栏说明原因，也不向服务器查询。
#[test]
fn lsp_rename_refuses_locked_documents() {
    let (mut app, dir, trace) = ready("lsp-rename-locked");
    app.editor.active_mut().unwrap().set_locked(true);
    app.show_lsp_rename();
    assert!(!app.lsp_renaming());
    assert_eq!(
        app.status_text().as_deref(),
        Some(t!("editor-readonly-locked"))
    );
    assert_eq!(count(&trace, "textDocument/prepareRename"), 0);
    finish_server_fixture(app, dir);
}
