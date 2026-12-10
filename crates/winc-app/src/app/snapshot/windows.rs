//! 单进程多窗口（`crate::winc`）的测试：关闭单个窗口、⌘Q 退出全部、切换到开着目录的窗口、
//! 窗口之间同步设置与被剪切的文件。
//!
//! 测试没有事件循环，每步之后手动执行一次应用层收尾
//! （`settle_for_test`）。

use super::*;
use crate::winc::{Request, Winc};

/// 两个窗口：第一个开着 `name` 目录里的 `src/main.rs`，第二个在开始页。
fn two_windows(
    name: &str,
) -> (
    Winc,
    crate::winc::WindowKey,
    crate::winc::WindowKey,
    PathBuf,
) {
    let dir = search_folder(name);
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(app_with(&dir.join("src/main.rs"), false));
    let b = winc.add_detached(blank_app(false));
    (winc, a, b, dir)
}

#[test]
fn closing_a_window_without_a_folder_asks_about_unsaved_files() {
    let (mut winc, a, b, dir) = two_windows("windows-close-untitled");
    let root = super::workspace::session::backup_root("windows-close-untitled");
    for key in [a, b] {
        winc.app(key).backup.root = Some(root.clone());
    }
    // 没开目录的窗口中有未保存的笔记：备份没有之后恢复的时机，关闭前必须询问。
    winc.app(b).new_file();
    winc.app(b).run(Command::Insert("笔记".into()));
    winc.app(b).request_close_window();
    assert!(winc.app(b).closing.prompt.is_some() && !winc.app(b).window.hidden);
    winc.app(b).answer_save_prompt(SaveChoice::Cancel);
    winc.settle_for_test();
    assert_eq!(winc.keys(), [a, b], "取消了就留着");

    // 开着目录的窗口仍然不询问：内容写入备份，以后打开该目录时恢复。
    winc.app(a).run(Command::Insert("// 还没存\n".into()));
    winc.app(a).request_close_window();
    assert!(winc.app(a).closing.prompt.is_none() && winc.app(a).window.hidden);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn quitting_one_window_quits_all_of_them() {
    let (mut winc, a, b, dir) = two_windows("windows-quit");
    winc.set_active(a);
    winc.app(a).request_quit();
    let (_, exit) = winc.settle_for_test();
    assert!(winc.app(b).closing.quit_requested, "其他窗口也请它退出");
    assert!(exit, "都退了才结束事件循环");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancelling_in_one_window_calls_the_whole_quit_off() {
    let (mut winc, a, b, dir) = two_windows("windows-quit-cancel");
    // 第二个窗口有不能热退出的修改：退出时要问。
    winc.app(b).config.hot_exit = Some(false);
    winc.app(b).new_file();
    winc.app(b).run(Command::Insert("x".into()));
    winc.set_active(b);

    winc.app(a).request_quit();
    let (_, exit) = winc.settle_for_test();
    assert!(
        !exit && winc.app(b).closing.prompt.is_some(),
        "第二个窗口在问"
    );
    assert!(winc.app(a).closing.quit_requested);

    winc.app(b).answer_save_prompt(SaveChoice::Cancel);
    let (_, exit) = winc.settle_for_test();
    assert!(!exit);
    assert!(
        !winc.app(a).closing.quit_requested,
        "取消了：已经同意退出的窗口照常开着"
    );
    assert!(!winc.app(b).closing.quit_requested);

    // 再退一次，这次不保存：都退了。
    winc.app(a).request_quit();
    winc.settle_for_test();
    winc.app(b).answer_save_prompt(SaveChoice::Discard);
    let (_, exit) = winc.settle_for_test();
    assert!(exit);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 一个窗口同意退出以后、另一个窗口还在询问时又做了修改：全部同意后重新询问它，不直接退出。
#[test]
fn a_window_edited_after_agreeing_to_quit_is_asked_again() {
    let (mut winc, a, b, dir) = two_windows("windows-quit-edited");
    for key in [a, b] {
        winc.app(key).config.hot_exit = Some(false);
    }
    winc.app(b).new_file();
    winc.app(b).run(Command::Insert("x".into()));
    winc.set_active(b);

    winc.app(a).request_quit();
    let (_, exit) = winc.settle_for_test();
    assert!(!exit && winc.app(a).closing.quit_requested);
    assert!(winc.app(b).closing.prompt.is_some());

    // 第二个窗口的询问是窗口内的，第一个窗口仍可编辑。
    winc.app(a).new_file();
    winc.app(a).run(Command::Insert("后来写的".into()));
    winc.app(b).answer_save_prompt(SaveChoice::Discard);
    let (_, exit) = winc.settle_for_test();
    assert!(!exit, "第一个窗口有了新的修改，不能直接退出");
    assert!(winc.app(a).closing.prompt.is_some());

    // 选了不保存、之后没有再修改：这次退出。
    winc.app(a).answer_save_prompt(SaveChoice::Discard);
    let (_, exit) = winc.settle_for_test();
    assert!(exit);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_written_back_keep_what_was_edited_in_the_file_meanwhile() {
    let (mut winc, a, b, dir) = two_windows("windows-config-edits");
    let path = dir.join("config.json");
    for key in [a, b] {
        winc.app(key).store.config_path = Some(path.clone());
    }
    // 程序运行期间，用户在 winc 之外手动修改了配置文件，之后在设置页中修改了另一项。
    std::fs::write(&path, r#"{"editor": {"size": 16}}"#).unwrap();
    winc.app(a).settings_toggle(Setting::WordWrap);
    winc.settle_for_test();

    let (config, _) = Config::load_from(&path);
    assert_eq!(
        (config.editor_size, config.word_wrap),
        (Some(16.0), Some(true))
    );
    // 手动修改的字号没有被覆盖，两个窗口都已应用。
    for key in [a, b] {
        assert_eq!(winc.app(key).config, config);
        assert_eq!(winc.app(key).fonts.code, 16.0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 在编辑器中保存配置文件后改动随即生效，并发给其他窗口；文件不是有效的 JSON 时设置不变。
#[test]
fn saving_the_settings_file_in_the_editor_applies_it() {
    let (mut winc, a, b, dir) = two_windows("windows-config-saved");
    let path = dir.join("config.json");
    for key in [a, b] {
        winc.app(key).store.config_path = Some(path.clone());
    }
    std::fs::write(&path, r#"{"editor": {"size": 16}}"#).unwrap();
    winc.app(a).open_path(&path);
    winc.app(a).run(Command::Insert("x".into()));
    winc.app(a).save_active();
    winc.settle_for_test();
    assert_eq!(winc.app(b).config.editor_size, None);
    let invalid = winc_i18n::t!("settings-config-reload-invalid");
    assert_eq!(winc.app(a).notices.text(), Some(invalid));

    winc.app(a).run(Command::Undo);
    winc.app(a).save_active();
    winc.settle_for_test();
    for key in [a, b] {
        assert_eq!(winc.app(key).config.editor_size, Some(16.0));
        assert_eq!(winc.app(key).fonts.code, 16.0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn other_windows_are_remembered_at_quit_and_reopened_at_launch() {
    let first = search_folder("windows-restore-a");
    let second = search_folder("windows-restore-b");
    let state_path = first.with_file_name("windows-restore-state.json");
    let _ = std::fs::remove_file(&state_path);
    let template = crate::winc::Template {
        config_path: None,
        state_path: Some(state_path.clone()),
        backup_root: None,
        themes: Arc::new(Themes::built_in()),
    };
    let mut winc = Winc::new(None, Some(template.clone()));
    let a = winc.add_detached(app_with(&first, false));
    let b = winc.add_detached(app_with(&second, false));
    winc.set_active(a);
    winc.remember_windows_for_test();
    let root = |winc: &mut Winc, key| winc.app(key).editor.root().map(Path::to_path_buf);
    let others = State::load_from(&state_path).others;
    assert_eq!(
        others,
        [root(&mut winc, b).unwrap()],
        "当前窗口的由它自己记在 `last`"
    );

    // 下次启动：第一个窗口在开始页上时，第一个目录开在它里面，不多留一个空窗口。
    let mut winc = Winc::new(None, Some(template));
    let a = winc.add_detached(blank_app(false));
    winc.restore_windows(&others);
    assert_eq!(root(&mut winc, a), others.first().cloned());
    assert!(winc.settle_for_test().0.is_empty());

    // 第一个窗口开着别的目录：其余的各开一个窗口，最后切回第一个窗口。
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(app_with(&first, false));
    winc.restore_windows(&others);
    let (requests, _) = winc.settle_for_test();
    assert_eq!(
        requests,
        [
            Request::RestoreWindow(others[0].clone()),
            Request::Focus(a, None)
        ]
    );
    let _ = std::fs::remove_dir_all(&first);
    let _ = std::fs::remove_dir_all(&second);
    let _ = std::fs::remove_file(&state_path);
}

#[test]
fn standalone_tabs_reopen_in_order_and_keep_the_requested_file_active() {
    let dir = search_folder("windows-restore-standalone");
    let state_path = dir.join("state.json");
    let a = dir.join("a.txt");
    let b = dir.join("src/main.rs");
    let new = dir.join("new.txt");
    std::fs::write(&a, "a").unwrap();
    std::fs::write(&new, "new").unwrap();
    let mut app = blank_app(false);
    app.open_path(&a);
    app.open_path(&b);
    assert!(app.editor.root().is_none());
    app.activate_tab(0);
    let template = crate::winc::Template {
        config_path: None,
        state_path: Some(state_path.clone()),
        backup_root: None,
        themes: Arc::new(Themes::built_in()),
    };
    let mut winc = Winc::new(None, Some(template));
    let window = winc.add_detached(app);
    winc.set_active(window);
    winc.remember_windows_for_test();
    let state = State::load_from(&state_path);
    assert!(state.last.is_none() && state.sessions.is_empty());

    let launch = |args: &crate::cli::Args, config: &Config| {
        let mut editor = Editor::default();
        let opened = crate::open_targets(&mut editor, args);
        assert!(opened.problems.is_empty());
        let session = crate::standalone_at_launch(&state, config, args, &editor, &opened);
        crate::app::restore_at_launch(&mut editor, session, None);
        editor
    };
    let config = Config::default();
    let args = crate::cli::Args::default();
    let editor = launch(&args, &config);
    assert_eq!(editor.active().unwrap().name(), "a.txt");

    let mut args = crate::cli::Args {
        targets: vec![crate::cli::Target::path(new)],
        ..Default::default()
    };
    let editor = launch(&args, &config);
    let names: Vec<_> = editor.documents.iter().map(|doc| doc.name()).collect();
    assert_eq!(names, ["a.txt", "main.rs", "new.txt"]);
    assert_eq!(editor.active().unwrap().name(), "new.txt");
    assert!(editor.root().is_none());

    args.targets[0] = crate::cli::Target::path(a);
    let editor = launch(&args, &config);
    // 打开的文件已在恢复的标签中：留在原来的位置，成为当前标签。
    let names: Vec<_> = editor.documents.iter().map(|doc| doc.name()).collect();
    assert_eq!(names, ["a.txt", "main.rs"]);
    assert_eq!(editor.active().unwrap().name(), "a.txt");

    args.wait = true;
    assert_eq!(launch(&args, &config).documents.len(), 1);
    args.wait = false;
    let disabled = Config {
        restore_folder: Some(false),
        ..Default::default()
    };
    assert_eq!(launch(&args, &disabled).documents.len(), 1);

    args.targets[0] = crate::cli::Target::path(dir.clone());
    let editor = launch(&args, &config);
    assert!(editor.root().is_some() && editor.documents.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：退出时另一个窗口正在问「关标签要不要保存」，它答完以后整个退出被当作取消。
#[test]
fn a_window_busy_with_another_question_is_asked_again_after_it() {
    let (mut winc, a, b, dir) = two_windows("windows-quit-busy");
    winc.app(b).config.hot_exit = Some(false);
    winc.app(b).new_file();
    winc.app(b).run(Command::Insert("x".into()));
    let tab = winc.app(b).editor.active.unwrap();
    winc.app(b).close_tab(tab);
    assert!(winc.app(b).closing.prompt.is_some(), "在问关标签要不要保存");

    winc.set_active(a);
    winc.app(a).request_quit();
    let (_, exit) = winc.settle_for_test();
    assert!(!exit && !winc.app(b).closing.quit_requested, "先等它问完");

    // 关标签那件事答完：再请它退出，标签已关、没有要问的，整个退出完成。
    winc.app(b).answer_save_prompt(SaveChoice::Discard);
    let (_, exit) = winc.settle_for_test();
    assert!(exit && winc.app(b).closing.quit_requested);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 开着热退出时，已写进备份的文档在退出时不再询问。
///
/// 回归：此前的实现只要有未保存的文档就要询问，macOS 上取消退出会让系统注销和关机随之中断。
/// 没写过备份的文档、关了热退出的文档仍然要问。
#[test]
fn unsaved_files_already_backed_up_do_not_need_asking_at_quit() {
    let dir = search_folder("windows-quit-backed-up");
    let root = super::workspace::session::backup_root("windows-quit-backed-up");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.backup.root = Some(root.clone());
    assert!(!app.asks_before_quit());

    app.run(Command::Insert("// 还没存\n".into()));
    assert!(app.asks_before_quit(), "还没写过备份");
    super::workspace::session::back_up_now(&mut app);
    assert!(
        !app.asks_before_quit(),
        "已写进备份，退出时再按当前内容写一次"
    );
    // 退出时按当前内容再写一次：备份之后又输入的内容也在里面。
    app.run(Command::Insert("// 又改了\n".into()));
    assert!(!app.asks_before_quit());
    app.prepare_exit();
    let folder = app.editor.workspace.as_ref().unwrap().root.clone();
    let backups = winc_editor::backup::Backups::new(&root, Some(&folder)).read_all();
    let text = backups[0].text().unwrap();
    assert!(text.starts_with("// 还没存\n// 又改了\n"), "{text:?}");

    app.config.hot_exit = Some(false);
    assert!(app.asks_before_quit());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

/// 「移到新窗口」把选中的标签整个交出去：本窗口不再有它们，也不记入最近关闭的标签；新窗口里
/// 是同一份内容，未保存的修改、撤销记录和光标都在，未命名的文档同样移过去。
#[test]
fn tabs_moved_to_a_new_window_keep_unsaved_changes_and_undo() {
    let (mut winc, a, _, dir) = two_windows("windows-tab-move");
    let app = winc.app(a);
    let main = app.editor.active().unwrap().id;
    app.select(0, 0);
    app.run(Command::Insert("// 还没存\n".into()));
    app.new_file();
    app.run(Command::Insert("草稿".into()));
    let draft = app.editor.active().unwrap().id;
    app.tabs.marked = vec![main, draft];
    app.open_context_menu(MenuTarget::Tab(draft), (0.0, 0.0));
    assert!(menu_commands(app).contains(&(MenuCommand::MoveToNewWindow, true)));
    app.run_menu_command(MenuCommand::MoveToNewWindow);

    let (requests, _) = winc.settle_for_test();
    let [Request::MoveToNewWindow(from, handoff)] = requests.as_slice() else {
        panic!("{requests:?}");
    };
    assert_eq!(*from, a);
    let source = winc.app(a);
    assert!(source.editor.document(main).is_none() && source.editor.document(draft).is_none());
    assert!(source.history.closed.is_empty());

    let c = winc.add_detached(blank_app(false));
    winc.app(c).adopt_documents(handoff.take());
    let app = winc.app(c);
    let texts: Vec<String> = (app.editor.tabs().iter())
        .map(|d| d.text_range(0, usize::MAX).unwrap())
        .collect();
    assert!(texts[0].starts_with("// 还没存\nfn main"), "{texts:?}");
    assert_eq!(texts[1], "草稿");
    assert_eq!(
        app.editor.tabs()[0].path.as_deref(),
        Some(dir.join("src/main.rs").as_path())
    );
    assert!(app.editor.tabs().iter().all(|d| d.is_dirty()));
    assert_eq!(
        app.editor
            .active()
            .map(|d| d.text_range(0, usize::MAX).unwrap()),
        Some("草稿".into())
    );
    app.run(Command::Undo);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap(),
        ""
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 尚未读取的标签（例如恢复后从未切到的）移到新窗口后由新窗口读取，不停在「正在读取」。
#[test]
fn an_unread_tab_moved_to_a_new_window_is_read_there() {
    let (mut winc, a, _, dir) = two_windows("windows-tab-move-unread");
    let path = dir.join("notes.txt");
    std::fs::write(&path, "笔记").unwrap();
    let app = winc.app(a);
    let index = app.editor.open_tab(&path);
    let id = app.editor.documents[index].id;
    assert!(app.editor.documents[index].is_pending());
    app.move_tabs_to_new_window(&[id]);

    let (requests, _) = winc.settle_for_test();
    let [Request::MoveToNewWindow(_, handoff)] = requests.as_slice() else {
        panic!("{requests:?}");
    };
    let c = winc.add_detached(blank_app(false));
    winc.app(c).adopt_documents(handoff.take());
    let doc = winc.app(c).editor.active().unwrap();
    assert!(!doc.is_pending());
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "笔记");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 对话框的关闭按钮与窗口的关闭按钮在同一侧：桌面把窗口按钮放在左端时，连接主机、克隆仓库
/// 等在表单对话框里的关闭按钮在卡片的左上角，标题让到它右边；在文件中查找的对话框同样。
#[cfg(not(target_os = "macos"))]
#[test]
fn dialogs_put_the_close_where_the_window_close_sits() {
    use crate::app::{WindowControl, WindowControls};
    use crate::layout::DialogPart;
    use crate::theme::SETTINGS_PAD;

    let dir = search_folder("dialog-close-side");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.sync_title_bar();
    app.relayout();

    // 默认窗口按钮都在右端：对话框的关闭按钮在卡片的右上角。
    app.open_connect_dialog("example.com", "22", false);
    let layout = app.dialog_layout();
    assert!(layout.close.x > layout.card.x + layout.card.w / 2.0);
    assert_eq!(
        layout.part_at(layout.close.x + 1.0, layout.close.y + 1.0),
        Some(DialogPart::Close)
    );
    app.close_form_dialog();

    app.open_clone_dialog();
    let layout = app.dialog_layout();
    assert!(layout.close.x > layout.card.x + layout.card.w / 2.0);
    app.close_form_dialog();

    let parts = app.search_dialog_parts();
    assert!(parts.close.x > parts.card.x + parts.card.w / 2.0);
    assert!(parts.bar.x <= parts.card.x + 1.0);

    // 桌面把窗口按钮放在左端：关闭按钮在卡片的左上角，标题让到它右边，点击仍命中关闭。
    app.window.buttons = WindowControls {
        left: WindowControl::ALL.to_vec(),
        right: Vec::new(),
    };

    app.open_connect_dialog("example.com", "22", false);
    let layout = app.dialog_layout();
    assert_eq!(layout.close.x, layout.card.x + 12.0);
    assert!(layout.header.x + SETTINGS_PAD > layout.close.right());
    assert_eq!(
        layout.part_at(layout.close.x + 1.0, layout.close.y + 1.0),
        Some(DialogPart::Close)
    );
    app.close_form_dialog();

    app.open_clone_dialog();
    let layout = app.dialog_layout();
    assert_eq!(layout.close.x, layout.card.x + 12.0);
    assert!(layout.header.x + SETTINGS_PAD > layout.close.right());
    app.close_form_dialog();

    let parts = app.search_dialog_parts();
    assert!(parts.close.x < parts.card.x + parts.card.w / 2.0);
    assert!(parts.bar.x > parts.close.x);
    assert!(parts.dock.x > parts.card.x + parts.card.w / 2.0);

    let _ = std::fs::remove_dir_all(&dir);
}
