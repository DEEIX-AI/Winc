//! 格式化与修复的测试：⇧⌥F、右键菜单、保存时格式化、项目自带的工具。
//!
//! 测试使用冒充格式化工具的小脚本，不依赖机器上安装了哪些工具。

use super::*;
use winc_editor::format::{Formatter, Task};

/// 创建测试项目目录：包含 `src/main.rs`、`app.js`，以及存放冒充工具的 `bin` 目录。
///
/// `bin` 目录不在 `PATH` 中。
fn format_folder(name: &str) -> PathBuf {
    let dir = sample_folder(name);
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n  run();\n  stop();\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("app.js"), "let a = 1\n").unwrap();
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    dir
}

/// 在 `dir` 中写入冒充格式化工具的 `#!/bin/sh` 脚本，设为可执行并返回脚本路径。
///
/// `body` 为脚本主体。
fn fake_tool(dir: &Path, name: &str, body: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    winc_backend::testing::write_script(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

/// 预先运行一次 `tool`。
///
/// 新生成的程序第一次运行时 macOS 需要检查；测试并行执行或机器繁忙时，这一检查可能耗时数秒，
/// 超过保存时格式化的超时（`SAVE_TIMEOUT`，3 秒）。真正的格式化工具不是刚生成的，不受此影响。
fn warm_up(tool: &Path) {
    let _ = std::process::Command::new(tool)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// 将一个把两格缩进改为四格的冒充格式化工具设为 Rust 的格式化命令。
///
/// 该工具是幂等的：对已格式化的内容再次运行，结果不变。
fn use_reindent(app: &mut App, dir: &Path) {
    let tool = fake_tool(&dir.join("bin"), "reindent", r"sed 's/^  \([^ ]\)/    \1/'");
    warm_up(&tool);
    app.config
        .format_commands
        .insert("rust".to_owned(), format!("'{}'", tool.display()));
}

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap()
}

#[test]
fn a_tab_closed_while_its_tool_is_chosen_is_not_formatted() {
    let dir = format_folder("format-closed-while-planning");
    let mut app = app_with(&dir, false);
    let file = dir.join("src/main.rs");
    app.open_path(&file);
    let id = app.editor.active().unwrap().id;
    let rust = winc_syntax::find("rust").unwrap();
    let plan = winc_editor::format::Plan::new(rust, &file, None, Some("cat")).unwrap();
    app.plan_formatting(id, plan);
    // 选择工具期间同样算作正在格式化：自动保存等到格式化结束。
    assert!(app.is_formatting(id));

    app.cancel_format(id);
    assert!(!app.is_formatting(id));
    app.poll_formatting();
    assert_eq!(app.formatting_count(), 0);
}

#[test]
fn formatting_replaces_the_text_as_one_undo_step() {
    let dir = format_folder("format-apply");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    use_reindent(&mut app, &dir);
    let before = text(&app);
    let stop = before.find("stop").unwrap();
    app.select(stop, stop + 4);

    app.format_active();
    app.wait_formatting();
    let after = text(&app);
    assert_eq!(after, "fn main() {\n    run();\n    stop();\n}\n");
    assert_eq!(
        app.status.message.as_deref(),
        Some("已使用 reindent 格式化，更改了 2 行")
    );
    // 选区仍然落在原来的词上。
    let s = app.editor.active().unwrap().selection;
    assert_eq!(&after[s.from()..s.to()], "stop");
    assert!(app.notices.is_empty());

    // ⌘Z 一次即可还原。
    app.run(Command::Undo);
    assert_eq!(text(&app), before);

    // 内容已经是格式化后的结果：不做修改，文档也不标记为已修改。
    app.run(Command::Redo);
    app.save_active();
    app.format_active();
    app.wait_formatting();
    assert_eq!(app.status.message.as_deref(), Some("格式正确，无需更改"));
    assert!(!app.editor.active().unwrap().is_dirty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn edits_made_while_formatting_win() {
    let dir = format_folder("format-stale");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    let tool = fake_tool(&dir.join("bin"), "slow", "sleep 0.3; sed 's/^  /    /'");
    app.config
        .format_commands
        .insert("rust".to_owned(), format!("'{}'", tool.display()));

    app.format_active();
    // 重复触发不会再启动第二个任务。
    app.format_active();
    assert_eq!(app.formatting_count(), 1);
    app.select(0, 0);
    app.run(Command::Insert("x".into()));
    let typed = text(&app);
    app.wait_formatting();
    assert_eq!(text(&app), typed);
    assert_eq!(
        app.status.message.as_deref(),
        Some("文件在格式化期间被修改，未应用结果")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failures_explain_themselves_and_leave_the_text_alone() {
    let dir = format_folder("format-fail");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    let before = text(&app);
    let tool = fake_tool(
        &dir.join("bin"),
        "broken",
        "echo 'error: expected expression' >&2; echo ' --> <stdin>:2:3' >&2; exit 1",
    );
    app.config
        .format_commands
        .insert("rust".to_owned(), format!("'{}'", tool.display()));

    app.format_active();
    app.wait_formatting();
    assert_eq!(text(&app), before);
    assert_eq!(
        app.notices.text(),
        Some("无法格式化：expected expression（2:3）")
    );

    // 点击提示条上的「查看输出」：在只读标签中打开完整输出，提示条收起。
    paint(&mut app);
    let button = app.hits.notices[0].button.expect("提示条上有按钮");
    app.on_mouse_move(button.x + 4.0, button.y + 4.0);
    assert!(matches!(app.pointer.hover, Hover::NoticeButton(_)));
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.notices.is_empty());
    let output = app.editor.active().unwrap();
    assert_eq!(output.name(), "格式化输出");
    let shown = text(&app);
    assert!(
        shown.contains("< main.rs") && shown.contains(" --> <stdin>:2:3"),
        "{shown}"
    );
    // 输出标签为只读：⌘S 不弹出「另存为」、不写盘，只在状态栏提示。
    app.run(Command::Insert("x".into()));
    assert_eq!(text(&app), shown);
    app.save_active();
    assert_eq!(app.status.message.as_deref(), Some("此标签页为只读"));
    app.open_path(&dir.join("src/main.rs"));

    // 看不出用哪种工具、候选工具都没安装：提示可安装哪些工具，「安装方法」打开安装说明。
    app.open_path(&dir.join("app.js"));
    app.format_active();
    app.wait_formatting();
    assert_eq!(
        app.notices.text(),
        Some("无法格式化：未安装 JavaScript 格式化工具（Prettier、Biome 或 Oxfmt）")
    );
    assert!(matches!(
        &app.notices.action().cloned(),
        Some(NoticeAction::Install { tools, .. }) if tools == &["prettier", "biome", "oxfmt"]
    ));
    app.run_top_notice_action();
    assert_eq!(app.editor.active().unwrap().name(), "安装格式化工具");
    assert!(text(&app).contains("npm install --global @biomejs/biome"));

    // 这种语言没有自动使用的工具：提示条上的「去设置」打开设置的格式化一页。
    std::fs::write(dir.join("Makefile"), "all:\n\ttrue\n").unwrap();
    app.open_path(&dir.join("Makefile"));
    app.format_active();
    app.wait_formatting();
    assert_eq!(
        app.notices.text(),
        Some("无法格式化：Makefile 无可自动使用的格式化工具，请在设置中指定命令")
    );
    assert_eq!(
        app.notices.action().cloned(),
        Some(NoticeAction::FormatSettings)
    );
    app.run_top_notice_action();
    assert!(app.settings.open);
    assert_eq!(app.settings.selected.page(), SettingsPage::Format);
    app.close_settings();

    // 安装了排在候选列表后面的 Biome：改用 Biome。
    let biome = fake_tool(&dir.join("bin"), "biome", "tr a-z A-Z");
    warm_up(&biome);
    let path = std::env::join_paths([dir.join("bin"), "/usr/bin".into(), "/bin".into()]).unwrap();
    app.format.formatter = Formatter::with_vars(vec![("PATH".into(), path)]);
    app.open_path(&dir.join("app.js"));
    app.format_active();
    app.wait_formatting();
    assert_eq!(text(&app), "LET A = 1\n");
    assert_eq!(
        app.status.message.as_deref(),
        Some("已使用 biome 格式化，更改了 1 行")
    );
    app.run(Command::Undo);

    // 命令中的相对路径指向不存在的程序：直接提示找不到，无需先询问是否允许运行。
    app.config
        .format_commands
        .insert("javascript".to_owned(), "./scripts/fmt.sh".to_owned());
    app.format_active();
    assert_eq!(app.notices.text(), Some("无法格式化：未找到「fmt.sh」"));
    assert_eq!(app.formatting_count(), 0);

    // 无法识别语言的文件和只读文档，同样提示原因。
    app.open_path(&dir.join("a.txt"));
    app.format_active();
    assert_eq!(app.notices.text(), Some("无法格式化：无法识别文件的语言"));
    app.open_path(&dir.join("src/main.rs"));
    app.editor.active_mut().unwrap().readonly = true;
    app.format_active();
    assert!(app.notices.text().unwrap().starts_with("无法格式化："));
    assert_eq!(app.formatting_count(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn project_tools_run_only_after_asking() {
    let dir = format_folder("format-project");
    std::fs::write(dir.join(".prettierrc"), "{}").unwrap();
    fake_tool(&dir.join("node_modules/.bin"), "prettier", "sed 's/$/;/'");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("app.js"));

    // 尚未询问用户：不运行项目中的工具（测试中无法弹出确认框），并提示原因。
    app.format_active();
    assert_eq!(app.formatting_count(), 0);
    assert_eq!(
        app.notices.text(),
        Some("无法格式化：需要先确认是否允许运行项目中的「prettier」")
    );
    assert_eq!(text(&app), "let a = 1\n");

    // 用户选择了「运行」：记录该选择并继续格式化。
    let root = app.editor.root().unwrap().to_path_buf();
    let id = app.editor.active().unwrap().id;
    app.answer_tool_choice(ToolAnswer {
        task: Task::Format,
        id,
        save: false,
        range: None,
        folder: root.clone(),
        command: None,
        run: Some(true),
    });
    app.wait_formatting();
    assert_eq!(text(&app), "let a = 1;\n");
    assert_eq!(app.state.tool_choice(&root), Some(true));

    // 用户选择「使用系统中安装的」：到 `PATH` 中查找；找不到时说明项目使用的是哪种工具。
    app.state.set_tool_choice(&root, false);
    app.notices.clear();
    app.format_active();
    app.wait_formatting();
    assert_eq!(
        app.notices.text(),
        Some("无法格式化：项目使用 Prettier（.prettierrc），但未找到「prettier」")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_formats_first_and_always_saves() {
    let dir = format_folder("format-save");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    use_reindent(&mut app, &dir);
    let on_disk = || std::fs::read_to_string(dir.join("src/main.rs")).unwrap();

    // 未开启「保存时格式化」：直接保存。
    app.select(0, 0);
    app.run(Command::Insert("// a\n".into()));
    app.save_active();
    assert_eq!(app.formatting_count(), 0);
    assert!(on_disk().starts_with("// a\nfn main() {\n  run();"));

    // 开启后：先格式化再保存。
    app.config.format_on_save = Some(true);
    app.run(Command::Insert("// b\n".into()));
    app.save_active();
    assert_eq!(app.formatting_count(), 1);
    app.wait_formatting();
    assert!(
        on_disk().contains("\n    run();"),
        "{:?}",
        app.status.message
    );
    assert!(!app.editor.active().unwrap().is_dirty());
    assert_eq!(
        app.status.message.as_deref(),
        Some("已保存 main.rs，使用 reindent 格式化了 2 行")
    );

    // 「保存但不格式化」（#1204）：这一次不格式化，也不按 `.editorconfig` 删行尾空白，原样写出。
    let config = dir.join(".editorconfig");
    std::fs::write(
        &config,
        "root = true\n[*]\ntrim_trailing_whitespace = true\n",
    )
    .unwrap();
    app.run(Command::Insert("// raw  \n".into()));
    app.run_action(crate::keymap::Action::SaveWithoutFormatting);
    assert_eq!(app.formatting_count(), 0);
    assert!(on_disk().contains("// raw  \n"), "{}", on_disk());
    assert!(!app.editor.active().unwrap().is_dirty());
    std::fs::remove_file(&config).unwrap();
    app.run(Command::Undo);

    // 格式化失败仍然保存，只在状态栏提示，不弹出提示条。
    let broken = fake_tool(&dir.join("bin"), "broken", "echo 'bad input' >&2; exit 2");
    warm_up(&broken);
    app.config
        .format_commands
        .insert("rust".to_owned(), format!("'{}'", broken.display()));
    app.run(Command::Insert("// c\n".into()));
    app.save_active();
    app.wait_formatting();
    assert!(on_disk().starts_with("// a\n// b\n// c\n"));
    assert_eq!(
        app.status.message.as_deref(),
        Some("已保存 main.rs，未格式化：bad input")
    );
    assert!(app.notices.is_empty());

    // 被排除的语言，以及项目中无法判断使用哪种工具且候选工具都未安装的语言：直接保存，
    // 不给任何提示。
    app.config.format_on_save_exclude = vec!["rust".to_owned()];
    app.run(Command::Insert("// d\n".into()));
    app.save_active();
    assert_eq!(app.formatting_count(), 0);
    assert_eq!(app.status.message.as_deref(), Some("已保存 main.rs"));
    app.open_path(&dir.join("app.js"));
    app.run(Command::Insert("x".into()));
    app.save_active();
    app.wait_formatting();
    assert_eq!(app.status.message.as_deref(), Some("已保存 app.js"));
    assert!(app.notices.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_from_the_close_prompt_formats_too() {
    let dir = format_folder("format-close-save");
    std::fs::write(dir.join("src/lib.rs"), "fn a() {\n  b();\n}\n").unwrap();
    let mut app = app_with(&dir, false);
    use_reindent(&mut app, &dir);
    app.config.format_on_save = Some(true);
    let on_disk = |name: &str| std::fs::read_to_string(dir.join("src").join(name)).unwrap();

    // 两个有修改的文件一起关闭，在提示框上点「保存」：逐个格式化并保存，全部保存完成后才关闭。
    app.open_path(&dir.join("src/main.rs"));
    app.run(Command::Insert("// x\n".into()));
    app.open_path(&dir.join("src/lib.rs"));
    app.run(Command::Insert("// y\n".into()));
    let ids: Vec<_> = app.editor.documents.iter().map(|d| d.id).collect();
    app.close_tabs(ids);
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Save);
    assert_eq!(app.formatting_count(), 1);
    // 正在为关闭而格式化时再次请求关闭，不会再次弹出确认。
    app.request_quit();
    assert!(app.closing.prompt.is_none() && !app.closing.quit_requested);

    app.wait_formatting();
    assert_eq!(app.formatting_count(), 1, "第一个存好了，接着格式化第二个");
    assert_eq!(app.editor.documents.len(), 2, "都存好以前不关");
    app.wait_formatting();
    assert!(app.editor.documents.is_empty());
    assert_eq!(
        on_disk("main.rs"),
        "// x\nfn main() {\n    run();\n    stop();\n}\n"
    );
    assert_eq!(on_disk("lib.rs"), "// y\nfn a() {\n    b();\n}\n");

    // 格式化失败仍然保存并继续关闭；退出时行为相同。
    let broken = fake_tool(&dir.join("bin"), "broken", "echo nope >&2; exit 1");
    warm_up(&broken);
    app.config
        .format_commands
        .insert("rust".to_owned(), format!("'{}'", broken.display()));
    app.open_path(&dir.join("src/main.rs"));
    app.run(Command::Insert("// z\n".into()));
    app.request_quit();
    app.answer_save_prompt(SaveChoice::Save);
    app.wait_formatting();
    assert!(app.closing.quit_requested);
    // 再次打开时光标回到上次关闭时的位置（第二行开头），新的一行写在那里。
    assert!(on_disk("main.rs").starts_with("// x\n// z\n"));

    let _ = std::fs::remove_dir_all(&dir);
}
