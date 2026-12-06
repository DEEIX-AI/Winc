//! 源代码中链接的测试：识别、打开本地文件和维基链接、跳到标题、悬停和右键菜单。

use super::*;
use winc_preview::markdown::syntax::WIKI;
use winit::keyboard::ModifiersState;

/// 把光标放在当前文档中 `text` 第一次出现处之后 1 个字符的位置。
fn caret_in(app: &mut App, text: &str) {
    let all = app.editor.active().unwrap();
    let all = all.text_range(0, usize::MAX).unwrap();
    let at = all.find(text).unwrap();
    let pos = all[..at].chars().count() + 1;
    app.select(pos, pos);
}

fn active_name(app: &App) -> String {
    app.editor.active().unwrap().name().into_owned()
}

fn link_modifiers() -> ModifiersState {
    if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    }
}

/// 把鼠标移到当前视口中 `text` 首次出现处之后 1 个字符的位置，不改变光标和滚动。
fn hover_in(app: &mut App, text: &str) -> usize {
    let doc = app.editor.active().unwrap();
    let all = doc.text_range(0, usize::MAX).unwrap();
    let at = all.find(text).unwrap();
    let pos = all[..at].chars().count() + 1;
    let line = doc.text().line_of(pos);
    let y =
        app.layout.text.y + ((line as f64 - doc.scroll_line) as f32 + 0.5) * app.fonts.line_height;
    let x = (0..600)
        .map(|i| app.layout.text.x + i as f32)
        .find(|&x| app.pos_at(x, y) == Some(pos))
        .expect("这一行上有这个位置");
    app.on_mouse_move(x + 1.0, y);
    pos
}

#[test]
fn code_links_without_lsp_follow_modifier_changes_without_mouse_motion() {
    let dir = sample_folder("code-links-without-lsp");
    let path = dir.join("code.py");
    std::fs::write(
        &path,
        "def calculate_total(price):\n    return price + 42\n",
    )
    .unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    let pos = hover_in(&mut app, "calculate_total");
    assert_eq!(app.pointer.link, None);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);

    // 静止鼠标原地按下、松开修饰键时立即切换下划线和手形指针。
    app.modifiers_changed(link_modifiers().into());
    let link = app.pointer.link.as_ref().expect("代码名字有下划线");
    assert_eq!(
        (link.from, link.to),
        (pos - 1, pos - 1 + "calculate_total".len())
    );
    assert_eq!(link.url, None);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);

    app.modifiers_changed(ModifiersState::empty().into());
    assert_eq!(app.pointer.link, None);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn code_links_skip_non_names_and_work_after_deep_scroll() {
    let dir = sample_folder("code-links-deep-scroll");
    let path = dir.join("long.py");
    let mut source = String::new();
    for i in 0..320 {
        source.push_str(&format!("pad_{i} = {i}\n"));
    }
    source.push_str(concat!(
        "# comment_name\n",
        "message = \"string_name\\n\"\n",
        "doc = \"\"\"\nmultiline_name\n\"\"\"\n",
        "def calculate_total(price):\n    return price + 9999\n",
    ));
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    app.editor.active_mut().unwrap().scroll_line = 318.0;
    paint(&mut app);
    app.modifiers_changed(link_modifiers().into());

    for word in [
        "comment_name",
        "string_name",
        "\\n",
        "multiline_name",
        "return",
        "9999",
    ] {
        hover_in(&mut app, word);
        assert_eq!(app.pointer.link, None, "{word}");
        assert_eq!(app.pointer.cursor_icon, CursorIcon::Text, "{word}");
    }
    hover_in(&mut app, "calculate_total");
    assert_eq!(app.pointer.link.as_ref().unwrap().url, None);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn definition_links_respect_code_vs_non_code_languages() {
    let dir = sample_folder("code-vs-non-code-links");
    let mut app = app_with(&dir, false);
    // 纯文本、文档、数据、日志、表格中的普通词不加下划线；Markdown 显式链接仍可用。
    for (name, source) in [
        ("plain.txt", "ordinary_word\n"),
        ("notes.md", "ordinary_word [label](note.md) [[note]]\n"),
        ("document.tex", "ordinary_word\n"),
        ("data.json", "{\"ordinary_word\": true}\n"),
        ("data.log", "INFO ordinary_word\n"),
        ("data.csv", "ordinary_word,value\n"),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, source).unwrap();
        app.open_path(&path);
        paint(&mut app);
        hover_in(&mut app, "ordinary_word");
        app.modifiers_changed(link_modifiers().into());
        assert_eq!(app.pointer.link, None, "{name}");
        assert_eq!(app.pointer.cursor_icon, CursorIcon::Text, "{name}");
    }

    app.open_path(&dir.join("notes.md"));
    paint(&mut app);
    app.modifiers_changed(link_modifiers().into());
    for (word, url) in [
        ("label", "note.md".to_owned()),
        ("[[note", format!("{WIKI}note")),
    ] {
        hover_in(&mut app, word);
        assert_eq!(app.pointer.link.as_ref().unwrap().url, Some(url));
        assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);
    }

    // 声明式代码与可嵌脚本的模板语言仍支持按名字跳转。
    for (name, source) in [
        ("style.css", ".custom_name { color: red; }\n"),
        ("query.sql", "SELECT custom_name FROM records;\n"),
        ("config.hcl", "locals { custom_name = 1 }\n"),
        ("page.html", "<script>const custom_name = 1;</script>\n"),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, source).unwrap();
        app.modifiers_changed(ModifiersState::empty().into());
        app.open_path(&path);
        paint(&mut app);
        hover_in(&mut app, "custom_name");
        app.modifiers_changed(link_modifiers().into());
        assert_eq!(app.pointer.link.as_ref().expect(name).url, None, "{name}");
        assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer, "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 建一个笔记目录并打开 `index.md`：同名的 `note.md` 一个在 `near` 中，一个在 `far/deep` 中。
fn notes(name: &str) -> (App, PathBuf) {
    let dir = winc_config::files::canonicalize(sample_folder(name)).unwrap();
    for folder in ["near", "far/deep"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join("note.md"), "# 笔记\n").unwrap();
    }
    std::fs::write(dir.join("near/data.csv"), "a,b\n").unwrap();
    std::fs::write(dir.join("near/v1.2 notes.md"), "# 说明\n").unwrap();
    let index = concat!(
        "# 开头\n\n见 https://winc.si/zh-cn/ 和 [数据](data.csv)。\n\n",
        "[[note]] [[data.csv|表]] [[missing]] [到结尾](#结尾)\n\n",
        "```\n# 不是标题\n```\n\n## 结尾\n",
    );
    std::fs::write(dir.join("near/index.md"), index).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("near/index.md"));
    (app, dir)
}

#[test]
fn links_in_markdown_source_open_from_the_caret() {
    let (mut app, dir) = notes("source-links");
    let url_at = |app: &mut App, text: &str| {
        caret_in(app, text);
        app.link_at_caret().and_then(|link| link.url)
    };
    // 网址只识别，不在测试中打开浏览器。
    let url = "https://winc.si/zh-cn/";
    assert_eq!(url_at(&mut app, "https://").as_deref(), Some(url));
    assert_eq!(
        url_at(&mut app, "[[data.csv"),
        Some(format!("{WIKI}data.csv"))
    );
    assert_eq!(url_at(&mut app, "见 "), None);

    // 相对路径的文件在编辑区中打开。
    caret_in(&mut app, "[数据]");
    assert!(app.open_link_at_caret());
    assert_eq!(active_name(&app), "data.csv");

    // 维基链接按文件名查找，同名时取离当前文档近的；没有扩展名时按 `.md`。
    app.open_path(&dir.join("near/index.md"));
    caret_in(&mut app, "[[note");
    assert!(app.open_link_at_caret());
    let opened = app.editor.active().unwrap().path.clone();
    assert_eq!(opened, Some(dir.join("near/note.md")));

    // 名字中有 `.` 而没有扩展名：按补上 `.md` 的名字找到。
    let dotted = app.wiki_target("v1.2 notes");
    assert_eq!(dotted, Some(dir.join("near/v1.2 notes.md")));

    // 找不到的文件只提示，不新建。
    app.open_path(&dir.join("near/index.md"));
    caret_in(&mut app, "[[missing");
    assert!(app.open_link_at_caret());
    assert_eq!(active_name(&app), "index.md");
    assert!(app.status.message.is_some());
    assert!(!dir.join("near/missing.md").exists());

    // 预览中同样按名字检查：找不到的标为失效。
    use crate::app::preview::markdown::links::Broken;
    let broken = app.check_markdown_link(&format!("{WIKI}missing"));
    assert_eq!(broken, Some(Broken::File));
    assert_eq!(app.check_markdown_link(&format!("{WIKI}note")), None);

    // `#标题` 跳到源代码中的标题行，代码块中的 `#` 除外。
    caret_in(&mut app, "[到结尾]");
    assert!(app.open_link_at_caret());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (10, 0));

    // 下一行是 `=`、`-` 的标题同样计数。
    let setext = dir.join("near/setext.md");
    std::fs::write(
        &setext,
        "标题\n===\n\n正文\n\n第二节\n---\n\n[跳](#第二节)\n",
    )
    .unwrap();
    app.open_path(&setext);
    caret_in(&mut app, "[跳]");
    assert!(app.open_link_at_caret());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 5);
    app.open_path(&dir.join("near/index.md"));

    // 不在链接上：命令提示，`open_link_at_caret` 返回假。
    caret_in(&mut app, "见 ");
    assert!(!app.open_link_at_caret());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_new_link_tabs_retraces_the_markdown_links() {
    let (mut app, dir) = notes("link-tab-chain");
    let near = dir.join("near");
    std::fs::write(near.join("note.md"), "[数据](data.csv)").unwrap();
    // 两次跳转时，来源都不是标签栏最后一个。
    app.open_path(&near.join("v1.2 notes.md"));
    app.open_path(&near.join("index.md"));
    caret_in(&mut app, "[[note");
    assert!(app.open_link_at_caret());
    assert_eq!(active_name(&app), "note.md");

    app.open_path(&dir.join("far/deep/note.md"));
    app.open_path(&near.join("note.md"));
    caret_in(&mut app, "[数据]");
    assert!(app.open_link_at_caret());
    assert_eq!(active_name(&app), "data.csv");
    app.close_tab(app.editor.active.unwrap());
    assert_eq!(
        app.editor.active().unwrap().path,
        Some(near.join("note.md"))
    );
    app.close_tab(app.editor.active.unwrap());
    assert_eq!(active_name(&app), "index.md");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn following_a_link_to_an_existing_tab_keeps_its_close_behavior() {
    let (mut app, dir) = notes("link-tab-existing");
    let near = dir.join("near");
    app.open_path(&near.join("note.md"));
    app.open_path(&near.join("data.csv"));
    app.open_path(&near.join("index.md"));
    caret_in(&mut app, "[数据]");
    assert!(app.open_link_at_caret());
    assert_eq!(active_name(&app), "data.csv");
    app.close_tab(app.editor.active.unwrap());
    assert_eq!(active_name(&app), "note.md");
    let _ = std::fs::remove_dir_all(dir);
}

/// 按住修饰键时鼠标下的链接记下来（绘制下划线），单击打开；不按修饰键时单击只放置光标。
#[test]
fn clicking_with_the_modifier_opens_the_link_under_the_mouse() {
    let (mut app, dir) = notes("source-link-click");
    paint(&mut app);
    caret_in(&mut app, "[[note");
    let pos = app.editor.active().unwrap().selection.head;
    // 文字区域中落在 `pos` 上的一点。
    let y = app.layout.text.y + 4.5 * app.fonts.line_height;
    let x = (0..600)
        .map(|i| app.layout.text.x + i as f32)
        .find(|&x| app.pos_at(x, y) == Some(pos))
        .expect("这一行上有这个位置");
    app.select(0, 0);

    app.on_mouse_move(x + 1.0, y);
    assert_eq!(app.pointer.link, None);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(active_name(&app), "index.md");

    app.modifiers_changed(link_modifiers().into());
    let link = app.pointer.link.clone().expect("鼠标在链接上");
    assert_eq!(link.url, Some(format!("{WIKI}note")));
    paint(&mut app);
    // 与上一次单击隔开，避免记为双击。
    app.pointer.last_click = None;
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    let opened = app.editor.active().unwrap().path.clone();
    assert_eq!(opened, Some(dir.join("near/note.md")));
    let _ = std::fs::remove_dir_all(&dir);
}
