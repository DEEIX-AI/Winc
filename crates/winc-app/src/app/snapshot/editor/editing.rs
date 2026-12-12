//! 编辑区行为的测试：剪贴板、自动保存、`.editorconfig`、状态栏的缩进与编码、滚动条标记、
//! 书签、CSV 列对齐、自动换行。

use super::*;
use crate::keymap::Action;

#[test]
fn auto_save_writes_on_switching_tabs_and_leaving_the_window() {
    let dir = winc_config::files::canonicalize(sample_folder("auto-save")).unwrap();
    let mut app = app_with(&dir, false);
    let (a, b) = (dir.join("a.txt"), dir.join("short.rs"));
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    let original = read(&a);

    // 未开启自动保存：切换标签不保存。
    app.open_path(&a);
    app.run(Command::Insert("x".into()));
    app.open_path(&b);
    assert_eq!(read(&a), original);
    let a_index = app
        .editor
        .documents
        .iter()
        .position(|d| d.path.as_deref() == Some(&*a));

    // 开启自动保存：切换离开时保存，且不在状态栏提示。
    app.config.auto_save = Some(winc_config::AutoSave::OnFocusChange);
    app.status.message = None;
    app.activate_tab(a_index.unwrap());
    app.run(Command::Insert("y".into()));
    app.open_path(&b);
    assert!(read(&a).starts_with("xy"), "{}", read(&a));
    assert!(app.status.message.is_none());
    assert!(
        app.editor
            .documents
            .iter()
            .all(|d| !d.is_dirty() || d.path.as_deref() == Some(&*b))
    );

    // 窗口失去焦点：保存所有有修改的文档。
    app.run(Command::Insert("z".into()));
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert!(read(&b).starts_with('z'));

    // 磁盘文件已被其他程序修改（修改时间设为当前时间之后 5 秒，保证晚于文档记录的时间）：
    // 自动保存不覆盖，留待用户决定。
    app.open_path(&b);
    app.run(Command::Insert("w".into()));
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::write(&b, "theirs\n").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert_eq!(read(&b), "theirs\n");
    assert!(app.editor.active().unwrap().is_dirty());

    // 磁盘上的文件被其他程序删除后，自动保存不写回文件，只提示一次如何重新创建；再次失去焦点
    // 不再提示。用户手动保存时仍然新建文件。
    std::fs::remove_file(&b).unwrap();
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert!(!b.exists());
    assert!(app.editor.active().unwrap().is_dirty());
    let notice = app.notices.take_text().unwrap();
    assert!(notice.contains("已从磁盘上删除"), "{notice}");
    app.auto_save(&ids);
    assert!(app.notices.is_empty());
    assert!(app.run_action(crate::keymap::Action::Save));
    assert!(b.exists());

    // 从未保存的新文档不自动保存：该文档没有路径，且自动保存不会弹出「另存为」。
    app.new_file();
    app.run(Command::Insert("new".into()));
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert!(app.editor.active().unwrap().is_dirty());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 正在询问要不要保存时不自动保存：否则选「不保存」之前修改已经写入磁盘。
#[test]
fn auto_save_waits_while_the_close_prompt_is_open() {
    use std::time::Instant;
    use winc_config::AutoSave;
    let dir = winc_config::files::canonicalize(sample_folder("auto-save-prompt")).unwrap();
    let mut app = app_with(&dir, false);
    let a = dir.join("a.txt");
    let before = std::fs::read_to_string(&a).unwrap();
    app.config.auto_save = Some(AutoSave::OnFocusChange);
    app.open_path(&a);
    app.focus = Focus::Editor;
    app.run(Command::Insert("x".into()));
    let now = Instant::now();
    app.auto_save_tick(now);
    app.close_tab(0);
    assert!(app.closing_pending());
    app.focus = Focus::Terminal;
    app.auto_save_tick(now);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 保存被系统拒绝（目录和文件都不可写）：提示条上有「以管理员身份重试…」，写成后文档算已保存。
///
/// 测试中写入进程不请求授权、直接写入，这里先放开文件的权限，代替管理员身份。
#[cfg(unix)]
#[test]
fn a_save_the_system_refuses_can_be_retried_as_administrator() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let dir = sample_folder("save-as-admin");
    let locked = dir.join("locked");
    std::fs::create_dir(&locked).unwrap();
    let file = locked.join("hosts");
    std::fs::write(&file, "old\n").unwrap();
    let mut app = app_with(&file, false);
    let id = app.editor.active().unwrap().id;
    // 只有组可写：文件不算只读，但本人写不进；目录也写不进，不能新建再改名。
    mode(&file, 0o464);
    mode(&locked, 0o555);
    // 以 root 运行时系统不拒绝，没有可测的。
    if std::fs::OpenOptions::new().write(true).open(&file).is_err() {
        app.run(Command::Insert("new ".into()));
        assert!(!app.save_document(id, None));
        assert_eq!(
            app.notices.action().cloned(),
            Some(NoticeAction::SaveAsAdmin(id))
        );

        mode(&file, 0o664);
        app.run_top_notice_action();
        assert!(!app.editor.document(id).unwrap().is_dirty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new old\n");
        assert!(app.notices.is_empty(), "{:?}", app.notices.text());
    }
    mode(&locked, 0o755);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 以管理员身份保存之前同样检查外部修改：文件已被其他程序改过时不写，提示冲突。
#[test]
fn saving_as_administrator_keeps_outside_changes() {
    let dir = sample_folder("save-as-admin-conflict");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "old\n").unwrap();
    let mut app = app_with(&file, false);
    let id = app.editor.active().unwrap().id;
    app.run(Command::Insert("mine ".into()));
    std::fs::write(&file, "theirs, and longer\n").unwrap();
    app.save_as_admin(id);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "theirs, and longer\n"
    );
    assert!(app.editor.document(id).unwrap().is_dirty());
    let notice = app.notices.text().map(str::to_owned).unwrap_or_default();
    assert!(notice.contains("文件已被其他程序修改"), "{notice}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 内嵌代码里的注释按那段代码的语言写。
#[test]
fn comments_follow_the_embedded_language() {
    let dir = sample_folder("comment-embedded");
    let vue = "<template>\n  <div>{{ a }}</div>\n</template>\n<script>\nconst a = 1;\n</script>\n\
               <style>\n.a { color: red; }\n</style>\n";
    std::fs::write(dir.join("App.vue"), vue).unwrap();
    std::fs::write(
        dir.join("Page.astro"),
        "---\nconst a = 1;\n---\n<div>{a}</div>\n",
    )
    .unwrap();
    std::fs::write(dir.join("notes.md"), "说明\n\n```rust\nlet a = 1;\n```\n").unwrap();
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap()
    };
    // 在第 `line` 行切换注释，返回该行。
    let toggle = |app: &mut App, line: usize| {
        let doc = app.editor.active_mut().unwrap();
        let pos = doc.text().line_col_to_pos(line, 0);
        doc.selection = winc_core::Selection::point(pos);
        app.run_action(Action::ToggleComment);
        text(app).lines().nth(line).unwrap().to_owned()
    };

    let mut app = app_with(&dir.join("App.vue"), false);
    paint(&mut app);
    assert_eq!(toggle(&mut app, 4), "// const a = 1;");
    assert_eq!(toggle(&mut app, 4), "const a = 1;");
    assert_eq!(toggle(&mut app, 7), "/* .a { color: red; } */");
    assert!(toggle(&mut app, 1).contains("<!-- <div>"), "{}", text(&app));

    // Astro 的 frontmatter 是 TypeScript，注释写 `//`；模板仍是 HTML 注释。
    app.open_path(&dir.join("Page.astro"));
    paint(&mut app);
    assert_eq!(toggle(&mut app, 1), "// const a = 1;");
    assert_eq!(toggle(&mut app, 1), "const a = 1;");
    assert!(
        toggle(&mut app, 3).starts_with("<!-- <div>"),
        "{}",
        text(&app)
    );

    app.open_path(&dir.join("notes.md"));
    paint(&mut app);
    assert_eq!(toggle(&mut app, 3), "// let a = 1;");
    assert_eq!(toggle(&mut app, 0), "<!-- 说明 -->");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn editorconfig_sets_indentation_and_tidies_on_save() {
    let dir = winc_config::files::canonicalize(sample_folder("editorconfig")).unwrap();
    std::fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*]\nindent_style = space\nindent_size = 2\nend_of_line = lf\n\
         trim_trailing_whitespace = true\ninsert_final_newline = true\n[*.md]\n\
         trim_trailing_whitespace = false\n",
    )
    .unwrap();
    // 文件内容为四格缩进和 CRLF 行尾：缩进采用 `.editorconfig` 的设置，行尾在保存时才统一。
    let path = dir.join("app.py");
    std::fs::write(&path, "def run():\r\n    return 1   \r\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&path);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.indent(), winc_core::Indent::Spaces(2));
    assert_eq!(app.editor.active_tab_width(), 2);

    // ⌘S：删除行尾空白，行尾统一为 LF，并补上末尾换行符（`insert_final_newline`）。
    // ⌘Z 一次撤销全部清理。
    let end = app.editor.active().unwrap().text().end_pos();
    app.select(end, end);
    app.run(Command::Insert("x = 2  ".into()));
    app.save_active();
    let read = || std::fs::read_to_string(&path).unwrap();
    assert_eq!(read(), "def run():\n    return 1\nx = 2\n");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.line_ending, winc_core::LineEnding::Lf);
    assert!(!doc.is_dirty());
    app.run(Command::Undo);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "def run():\r\n    return 1   \r\nx = 2  "
    );

    // 自动保存：光标所在行可能正在输入，不删除该行的行尾空白。
    app.config.auto_save = Some(winc_config::AutoSave::OnFocusChange);
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert_eq!(read(), "def run():\n    return 1\nx = 2  \n");

    // Markdown 中行尾两个空格表示换行；`.editorconfig` 对 `*.md` 关闭了
    // `trim_trailing_whitespace`，因此保留。
    let md = dir.join("notes.md");
    std::fs::write(&md, "a  \nb").unwrap();
    app.open_path(&md);
    app.run(Command::Insert("#".into()));
    app.save_active();
    assert_eq!(std::fs::read_to_string(&md).unwrap(), "#a  \nb\n");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bookmarks_jump_list_and_survive_closing_and_restarting() {
    let dir = search_folder("bookmarks");
    let main = dir.join("src/main.rs");
    let mut app = app_with(&main, false);
    let line_of = |app: &App| {
        let doc = app.editor.active().unwrap();
        doc.text().line_of(doc.selection.head)
    };
    let go = |app: &mut App, line: usize| {
        let at = app.editor.active().unwrap().text().line_start(line);
        app.select(at, at);
    };

    // 没有书签时无法跳转，状态栏给出提示。
    app.run_action(Action::NextBookmark);
    assert_eq!(app.status.message.as_deref(), Some("此文件中暂无书签"));

    // 在第 1、3 行（从 0 起）添加书签；第 2 行切换两次，即添加后又移除。
    go(&mut app, 3);
    app.run_action(Action::ToggleBookmark);
    go(&mut app, 1);
    app.run_action(Action::ToggleBookmark);
    go(&mut app, 2);
    app.run_action(Action::ToggleBookmark);
    app.run_action(Action::ToggleBookmark);
    assert_eq!(app.editor.active().unwrap().bookmark_lines(), [1, 3]);

    // 跳到下一个、上一个书签；越过末尾或开头时回绕到另一端。
    go(&mut app, 0);
    app.run_action(Action::NextBookmark);
    assert_eq!(line_of(&app), 1);
    app.run_action(Action::NextBookmark);
    assert_eq!(line_of(&app), 3);
    app.run_action(Action::NextBookmark);
    assert_eq!(line_of(&app), 1);
    app.run_action(Action::PreviousBookmark);
    assert_eq!(line_of(&app), 3);

    // 列出书签：卡片中有两行，回车跳转到选中的书签。
    app.run_action(Action::ListBookmarks);
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.hits.len(), 2);
    paint(&mut app);
    app.overlays.picker.selected = 0;
    app.places_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(line_of(&app), 1);

    // 卡片标题行的「在底部显示」：书签放进底部面板，之后增删的书签随之列出，回车跳到选中的
    // 书签。
    app.run_action(Action::ListBookmarks);
    paint(&mut app);
    let (dock, _) = app.hits.picker_parts[0];
    click(&mut app, (dock.x + dock.w / 2.0, dock.y + dock.h / 2.0));
    assert!(!app.overlays.picker.open && app.docked_search_shown());
    let kind = crate::app::editor::definition::PlacesKind::Bookmarks;
    assert_eq!(app.search_dialog.pinned, Some(kind));
    assert_eq!(app.search_dialog.hits.len(), 2);
    go(&mut app, 0);
    app.run_action(Action::ToggleBookmark);
    app.poll_search_dialog(std::time::Instant::now());
    assert_eq!(app.search_dialog.hits.len(), 3);
    app.search_dialog_select(2);
    app.search_dialog_accept();
    assert_eq!(line_of(&app), 3);
    go(&mut app, 0);
    app.run_action(Action::ToggleBookmark);

    // 关闭标签后重新打开：书签仍在。
    app.close_tab(0);
    app.open_path(&main);
    assert_eq!(app.editor.active().unwrap().bookmark_lines(), [1, 3]);

    // 退出后重新打开该目录：书签仍在，未打开文件的书签也保留。
    app.save_session();
    let session = app.state.last_session().cloned().unwrap();
    assert_eq!(session.bookmarks.len(), 1);
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    crate::app::restore_at_launch(&mut editor, Some(&session), None);
    assert_eq!(editor.active().unwrap().bookmark_lines(), [1, 3]);

    app.run_action(Action::ClearBookmarks);
    assert!(app.editor.active().unwrap().bookmark_lines().is_empty());
    assert_eq!(app.status.message.as_deref(), Some("已清除 2 个书签"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn other_encodings_can_be_reopened_and_saved_from_the_status_bar() {
    use winc_editor::Encoding;
    use winc_editor::encoding::{CHOICES, label};

    let dir = std::env::temp_dir().join(format!("winc-encoding-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("readme.txt");
    let text = "这是一份用 GBK 写的说明文件，里面都是中文。\n";
    let gbk_encoding = CHOICES
        .iter()
        .find(|(_, label)| label.contains("GBK"))
        .unwrap()
        .0;
    let gbk = gbk_encoding.encode(text).unwrap();
    std::fs::write(&file, &gbk).unwrap();
    let mut app = app_with(&file, false);
    let index = |e: Encoding| CHOICES.iter().position(|(c, _)| *c == e).unwrap();
    let id = app.editor.active().unwrap().id;

    // 检测为简体中文，状态栏显示 GB18030：猜测为 GBK 时按其超集 GB18030 记录，
    // 保存时四字节的字符也能写回；该项可点击。
    paint(&mut app);
    assert_eq!(label(app.editor.active().unwrap().encoding), "GB18030");
    assert!(
        app.hits
            .status
            .iter()
            .any(|&(_, i)| i == StatusItem::Encoding)
    );

    // 按 Big5 重新打开：解码结果与原文不同；再按 GBK 重新打开：恢复原文，且文档可编辑。
    let big5 = CHOICES
        .iter()
        .position(|(_, l)| l.contains("Big5"))
        .unwrap();
    app.run_status_command(MenuCommand::ReopenEncoding(big5), id);
    let doc = app.editor.active().unwrap();
    assert_ne!(doc.text().rope().unwrap().to_string(), text);
    let gbk_index = index(gbk_encoding);
    app.run_status_command(MenuCommand::ReopenEncoding(gbk_index), id);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().rope().unwrap().to_string(), text);
    assert!(!doc.readonly);

    // 文档有未保存的修改时，重新打开需要先确认；测试中没有确认框，因此文档保持不变。
    app.run(Command::Insert("x".into()));
    app.run_status_command(MenuCommand::ReopenEncoding(gbk_index), id);
    assert!(app.editor.active().unwrap().is_dirty());

    // 以 UTF-8 编码保存：立即写入，文件变为 UTF-8。
    app.run_status_command(MenuCommand::SaveEncoding(index(Encoding::Utf8)), id);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.encoding, Encoding::Utf8);
    assert!(!doc.is_dirty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("x{text}"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zero_width_find_advances_after_replace_and_selects_carets() {
    let dir = sample_folder("zero-width-find");
    let path = dir.join("anchors.txt");
    std::fs::write(&path, "test\n1231\nsafas").unwrap();
    let mut app = app_with(&path, false);
    app.open_search(true);
    app.bars.search.query = "$".into();
    app.bars.search.regex = true;
    app.bars.search.replacement = "!".into();
    app.search_changed();
    assert_eq!(app.bars.search.current, Some(0));
    app.find_next(false);
    assert_eq!(app.bars.search.current, Some(1));
    app.find_next(true);
    assert_eq!(app.bars.search.current, Some(0));

    app.replace_current();
    assert_eq!(app.bars.search.current, Some(1));
    assert!(app.select_all_matches());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().substring(0, 100), "test!\n1231\nsafas");
    let (points, _) = doc.selections();
    assert_eq!(points, [5, 10, 16].map(winc_core::Selection::point));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 回归：大文件的长行开启自动换行后，行首读取的截断处落在多字节字符中间（比上限少几个字节）
/// 时，后续各段仍能正确绘制。
#[test]
fn wrapped_long_lines_cut_inside_a_character_draw_every_part() {
    let dir = sample_folder("word-wrap-cut");
    let path = dir.join("cjk.sql");
    // 开头 1 个 ASCII 字符之后全是 3 字节的汉字：行首的读取上限落在某个汉字中间。
    let line = format!("a{}\n", "中".repeat(70_000));
    let count = winc_editor::LARGE_FILE as usize / line.len() + 2;
    std::fs::write(&path, line.repeat(count)).unwrap();
    let mut app = app_with(&path, false);
    app.run_action(Action::ToggleWordWrap);
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(doc.is_large() && doc.is_wrapping());
    let rows = doc.rows_of(0);
    app.editor.active_mut().unwrap().scroll_line = (rows - 2) as f64;
    paint(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：显示行号超过 2²⁴（`f32` 无法逐一表示）时，相邻的行仍各占一行，行号不重叠。
#[test]
fn lines_past_sixteen_million_rows_each_take_their_own_row() {
    let dir = sample_folder("rows-past-f32");
    let path = dir.join("lines.txt");
    let lines = (1usize << 24) + 100_000;
    std::fs::write(&path, "\n".repeat(lines)).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    // 从一个奇数行开始显示：按 `f32` 换算时奇数行并入相邻的偶数行。
    app.editor.active_mut().unwrap().scroll_line = ((1 << 24) + 50_001) as f64;
    paint(&mut app);

    let (gutter, text, lh) = (app.layout.gutter, app.layout.text, app.fonts.line_height);
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let width = image.width as usize;
    let px = |v: f32| (v * SCALE) as usize;
    // 行号栏中每一行都画有行号。
    for row in 0..8 {
        let top = text.y + row as f32 * lh;
        let background = image.pixels[px(top + 1.0) * width + px(gutter.x + 1.0)];
        let ink = (px(top + 1.0)..px(top + lh - 1.0))
            .flat_map(|y| &image.pixels[y * width + px(gutter.x)..y * width + px(gutter.right())])
            .filter(|&&p| p != background)
            .count();
        assert!(ink > 0, "第 {row} 行没有行号");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 「字符转为 Unicode 转义」「Unicode 转义转为字符」：没有选区时转换整个文件，可以撤销。
#[test]
fn json_in_a_log_line_is_pretty_printed_and_minified_at_the_caret() {
    let dir = sample_folder("json-in-log");
    let file = dir.join("server.log");
    let line = r#"12:00 INFO request={"id":7,"tags":["a"]} took 3ms"#;
    std::fs::write(&file, format!("{line}\n")).unwrap();
    let mut app = app_with(&file, false);
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    let caret = line.find("\"id").unwrap();
    app.select(caret, caret);

    // 缩进跟随文档（4 个空格）；转换后选中新的内容，压缩后还原为原文。
    assert!(app.run_action(Action::PrettyPrintJson));
    let pretty =
        "12:00 INFO request={\n    \"id\": 7,\n    \"tags\": [\n        \"a\"\n    ]\n} took 3ms\n";
    assert_eq!(text(&app), pretty);
    assert!(app.run_action(Action::MinifyJson));
    assert_eq!(text(&app), format!("{line}\n"));
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), pretty);

    // 无效的 JSON 不修改，在状态栏说明位置；光标处没有 JSON 时同样提示。
    std::fs::write(&file, "x = {\"a\":1,}\n").unwrap();
    let mut app = app_with(&file, false);
    app.select(5, 5);
    assert!(app.run_action(Action::PrettyPrintJson));
    assert_eq!(text(&app), "x = {\"a\":1,}\n");
    assert_eq!(
        app.status.message.as_deref(),
        Some("无法美化 JSON：第 1 行第 12 列不符合 JSON 语法")
    );
    app.select(0, 0);
    assert!(app.run_action(Action::MinifyJson));
    assert_eq!(app.status.message.as_deref(), Some("未找到 JSON"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unicode_escapes_convert_both_ways() {
    let dir = sample_folder("unicode-escapes");
    let file = dir.join("messages.properties");
    std::fs::write(&file, "greeting=你好\nemoji=😀\n").unwrap();
    let mut app = app_with(&file, false);
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };

    assert!(app.run_action(Action::EscapeUnicode));
    assert_eq!(
        text(&app),
        "greeting=\\u4F60\\u597D\nemoji=\\uD83D\\uDE00\n"
    );
    assert!(app.run_action(Action::UnescapeUnicode));
    assert_eq!(text(&app), "greeting=你好\nemoji=😀\n");
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        text(&app),
        "greeting=\\u4F60\\u597D\nemoji=\\uD83D\\uDE00\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn control_characters_render_hit_test_wrap_and_toggle() {
    let mut app = blank_app(false);
    app.editor.new_untitled();
    // 包含 issue #1532 提及的 VT、FS、STX、ENQ、ACK 与 DEL。
    let text = "a\x0b\x1c\x02\x05\x06\x7fb\n";
    app.run(Command::Insert(text.into()));
    app.relayout();

    let count_ink = |app: &mut App, from_cell: f32, to_cell: f32| {
        paint(app);
        let frame = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let t = app.layout.text;
        let x0 = t.x + app.text_pad() + from_cell * app.metrics.cell;
        let x1 = t.x + app.text_pad() + to_cell * app.metrics.cell;
        let region = Rect::new(x0, t.y, (x1 - x0).max(1.0), app.fonts.line_height);
        let editor_bg = app.palette.editor_bg;
        let scale = app.frame.renderer.as_ref().unwrap().scale();
        let px0 = (region.x * scale).floor().max(0.0) as u32;
        let px1 = (region.right() * scale).ceil().min(frame.width as f32) as u32;
        let py0 = (region.y * scale).floor().max(0.0) as u32;
        let py1 = (region.bottom() * scale).ceil().min(frame.height as f32) as u32;
        let mut ink = 0usize;
        for py in py0..py1 {
            for px in px0..px1 {
                let p = frame.pixels[(py * frame.width + px) as usize];
                if !near(p, editor_bg) {
                    ink += 1;
                }
            }
        }
        ink
    };

    // 默认开启显示控制字符：`a`(1) + `VT`(2) + `FS`(2) + `STX`(3) + `ENQ`(3) + `ACK`(3) +
    // `DEL`(3) + `b`(1) = 18 列；光标放在第二行，使首行保持纯编辑区底色，仅统计标签像素。
    app.select(text.len(), text.len());
    assert!(app.switch_on(Setting::RenderControlCharacters));
    assert_eq!(app.editor.active().unwrap().col_to_cell(0, 8, 4), 18);
    // `VT`（第 1..3 列）和 `STX`（第 5..8 列）区域均有可见像素。
    assert!(count_ink(&mut app, 1.0, 3.0) > 20, "VT 标签应绘制可见像素");
    assert!(count_ink(&mut app, 5.0, 8.0) > 20, "STX 标签应绘制可见像素");

    // 点击命中与显示列一致：点击 `STX` 左侧落在该字符前（列 3），右侧落在其后（列 4）。
    let t = app.layout.text;
    let y = t.y + app.fonts.line_height / 2.0;
    let x_of = |app: &App, cells: f32| t.x + app.text_pad() + cells * app.metrics.cell;
    assert_eq!(app.pos_at(x_of(&app, 5.2), y), Some(3));
    assert_eq!(app.pos_at(x_of(&app, 7.8), y), Some(4));

    // 自动换行时按控制字符标签计宽：18 列按 10 列折行会分成多段。
    assert!(app.editor.active_mut().unwrap().ensure_wrap(Some(10), 4));
    assert!(app.editor.active().unwrap().rows_of(0) > 1);

    // 关闭 `editor.renderControlCharacters`：控制字符不再占宽也不再绘制，折行与列宽立即刷新。
    app.settings_toggle(Setting::RenderControlCharacters);
    assert_eq!(app.config.render_control_characters, Some(false));
    assert!(!app.editor.active().unwrap().render_controls());
    assert_eq!(app.editor.active().unwrap().col_to_cell(0, 8, 4), 2);
    assert_eq!(app.editor.active().unwrap().rows_of(0), 1);
    assert_eq!(
        count_ink(&mut app, 3.0, 17.0),
        0,
        "关闭后控制字符原位置不应留有像素"
    );
}
