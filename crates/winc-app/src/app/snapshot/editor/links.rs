//! 源代码中链接的测试：识别、打开本地文件和维基链接、跳到标题、悬停和右键菜单。

use super::*;
use crate::keymap::Action;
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

/// 按显示行、显示列定位；空白处也用同一份字体与视口几何换算。
fn text_point(app: &App, row: usize, cell: usize) -> (f32, f32) {
    let doc = app.editor.active().unwrap();
    (
        app.layout.text.x + app.text_pad() - doc.scroll_x + (cell as f32 + 0.5) * app.metrics.cell,
        app.layout.text.y + ((row as f64 - doc.scroll_line) as f32 + 0.5) * app.fonts.line_height,
    )
}

fn hover_pos(app: &mut App, pos: usize) {
    let doc = app.editor.active().unwrap();
    let (line, col) = doc.text().pos_to_line_col(pos);
    let cell = doc.col_to_cell(line, col, app.editor.active_tab_width());
    let (x, y) = text_point(app, doc.row_of(line), cell);
    app.on_mouse_move(x, y);
}

#[track_caller]
fn assert_link(app: &App, range: Option<(usize, usize)>) {
    assert_eq!(app.pointer.link.as_ref().map(|l| (l.from, l.to)), range);
    assert_eq!(
        app.pointer.cursor_icon,
        if range.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Text
        }
    );
}

#[test]
fn code_links_follow_modifier_changes_without_mouse_motion() {
    let dir = sample_folder("code-links-modifiers");
    let path = dir.join("code.py");
    let source = "def calculate_total(price):\n    # comment_name\n    return \"string_name\\n\", price, 42\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    hover_pos(&mut app, 5);
    let mouse = app.pointer.mouse;
    assert_link(&app, None);
    app.modifiers_changed(command_modifiers().into());
    assert_eq!(app.pointer.mouse, mouse);
    assert_link(&app, Some((4, 19)));
    app.modifiers_changed(ModifiersState::empty().into());
    assert_eq!(app.pointer.mouse, mouse);
    assert_link(&app, None);
    app.modifiers_changed(command_modifiers().into());
    for word in ["def", "comment_name", "return", "string_name", "\\n", "42"] {
        hover_pos(&mut app, source.find(word).unwrap() + 1);
        assert_link(&app, None);
    }
    for (row, cell) in [(0, 27), (0, 29), (4, 1)] {
        let (x, y) = text_point(&app, row, cell);
        app.on_mouse_move(x, y);
        assert_link(&app, None);
    }
    hover_pos(&mut app, 18);
    assert_link(&app, Some((4, 19)));

    // 软换行下制表符右半格与续行虚拟缩进空白不触发下划线，字形上正常触发。
    let wrap_path = dir.join("wrap.py");
    std::fs::write(&wrap_path, "\tvalue\n").unwrap();
    app.open_path(&wrap_path);
    app.config.word_wrap = Some(true);
    paint(&mut app);
    let (x, y) = text_point(&app, 0, 3);
    app.on_mouse_move(x, y);
    assert_link(&app, None);
    let (x, y) = text_point(&app, 0, 4);
    app.on_mouse_move(x, y);
    assert_link(&app, Some((1, 6)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn definition_links_respect_languages_and_embedded_names() {
    let dir = sample_folder("code-links-languages");
    let mut app = app_with(&dir, false);
    for (name, source, range) in [
        ("code.py", "ordinary_word\n", Some((0, 13))),
        ("plain.txt", "ordinary_word\n", None),
        (
            "notes.md",
            "ordinary_word [label](note.md) [[note]]\n",
            None,
        ),
        ("document.tex", "ordinary_word\n", None),
        ("data.json", "{\"ordinary_word\": true}\n", None),
        ("data.log", "INFO ordinary_word\n", None),
        ("data.csv", "ordinary_word,value\n", None),
        (
            "style.css",
            ".ordinary_word { color: red; }\n",
            Some((1, 14)),
        ),
        (
            "query.sql",
            "SELECT ordinary_word FROM records;\n",
            Some((7, 20)),
        ),
        (
            "config.hcl",
            "locals { ordinary_word = 1 }\n",
            Some((9, 22)),
        ),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, source).unwrap();
        app.open_path(&path);
        paint(&mut app);
        hover_pos(&mut app, source.find("ordinary_word").unwrap() + 1);
        app.modifiers_changed(command_modifiers().into());
        assert_link(&app, range);
    }
    app.open_path(&dir.join("notes.md"));
    paint(&mut app);
    for (pos, url) in [(16, "note.md".to_owned()), (33, format!("{WIKI}note"))] {
        hover_pos(&mut app, pos);
        assert_eq!(app.pointer.link.as_ref().unwrap().url, Some(url));
        assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);
    }

    // 标记本身没有定义链接；脚本按 JavaScript 切词（含 `$total`），样式保留 CSS 连字符。
    let source = concat!(
        "<div class=\"box\">ordinary_word</div>\n<script>\n",
        "const tax = 1;\nconst $total = price-tax;\nconst out = $total;\n</script>\n",
        "<style>.custom-name { color: red; }</style>\n",
    );
    let tax_decl = source.find("tax = 1").unwrap();
    let tax_use = source.find("price-tax").unwrap() + 6;
    let total_decl = source.find("$total =").unwrap();
    let total_use = source.rfind("$total").unwrap();
    let css_name = source.find("custom-name").unwrap();
    for name in ["page.html", "component.vue"] {
        let path = dir.join(name);
        std::fs::write(&path, source).unwrap();
        let mut app = app_with(&path, false);
        paint(&mut app);
        app.modifiers_changed(command_modifiers().into());
        for word in ["<div", "class", "ordinary_word"] {
            hover_pos(&mut app, source.find(word).unwrap() + 1);
            assert_link(&app, None);
        }
        hover_pos(&mut app, css_name + 1);
        assert_link(&app, Some((css_name, css_name + 11)));
        for (at, want_link, want_decl) in [
            (tax_use + 1, (tax_use, tax_use + 3), tax_decl..tax_decl + 3),
            (
                total_use + 2,
                (total_use, total_use + 6),
                total_decl..total_decl + 6,
            ),
        ] {
            hover_pos(&mut app, at);
            assert_link(&app, Some(want_link));
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
            let doc = app.editor.active().unwrap();
            assert_eq!(doc.path.as_ref(), Some(&path));
            assert_eq!(doc.selection.range(), want_decl);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn code_links_refresh_after_highlighting_scrolling_and_editing() {
    let dir = sample_folder("code-links-refresh");
    let path = dir.join("long.py");
    let mut source = format!(
        "doc = \"\"\"\n{}ghost_name\n\"\"\"\n",
        "inside_string\n".repeat(20_000)
    );
    let from = source.len();
    source.push_str(&format!(
        "first_name = 1\nsecond_name = 2\n{}",
        "\n".repeat(80)
    ));
    std::fs::write(&path, &source).unwrap();
    let mut app = app_with(&path, false);
    // 离屏窗口的环境前提：指针已进入窗口，真实窗口由 CursorMoved 事件设置。
    app.pointer.cursor_inside = true;
    // 将三引号字符串中的 `ghost_name` 滚到视口首行：精确高亮未就绪时不因近似态闪手形。
    app.editor.active_mut().unwrap().scroll_line = 20_001.0;
    paint_once(&mut app);
    hover_pos(&mut app, from - 14);
    app.modifiers_changed(command_modifiers().into());
    assert_link(&app, None);
    hover_pos(&mut app, from + 1);
    assert_link(&app, None);
    let mouse = app.pointer.mouse;
    // 每帧的绘制与悬停入口自然推进状态，不手动复位高亮标志。
    for _ in 0..6 {
        paint_once(&mut app);
        app.refresh_hover();
    }
    assert_eq!(app.pointer.mouse, mouse);
    assert_link(&app, Some((from, from + 10)));
    app.select(from, from);
    app.run(Command::Insert("my_".into()));
    paint_once(&mut app);
    app.refresh_hover();
    assert_eq!(app.pointer.mouse, mouse);
    assert_link(&app, Some((from, from + 13)));
    // 直接驱动文档滚动（不依赖滚轮缩放手势的 150 ms 计时窗口），核对静止鼠标下的链接更新。
    for (delta, range) in [
        (1.0, Some((from + 18, from + 29))),
        (1.0, None),
        (-1.0, Some((from + 18, from + 29))),
    ] {
        app.editor.active_mut().unwrap().scroll_line += delta;
        paint_once(&mut app);
        app.refresh_hover();
        assert_eq!(app.pointer.mouse, mouse);
        assert_link(&app, range);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn code_links_work_in_an_unfocused_split_pane() {
    let dir = sample_folder("code-links-split");
    let path = dir.join("left.py");
    std::fs::write(&path, "left_value = 1\n").unwrap();
    std::fs::write(dir.join("right.py"), "def helper():\n    return 1\n").unwrap();
    let mut app = app_with(&path, false);
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("right.py"));
    let right = app.editor.panes.focused;
    let doc = app.editor.active().unwrap().id;
    app.focus_pane(left);
    paint(&mut app);
    let (x, y) = app.with_pane(right, |app| text_point(app, 0, 5));
    app.on_mouse_move(x, y);
    app.modifiers_changed(command_modifiers().into());
    assert_link(&app, Some((4, 10)));
    assert_eq!(app.pointer.link.as_ref().unwrap().doc, doc);
    assert_eq!(app.editor.panes.focused, left);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tree_drag_option_release_restores_the_forbidden_cursor() {
    let dir = sample_folder("code-links-tree-drag");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let (x, y) = tree_row_center(&app, row_of(&app, "a.txt"));
    let (_, target_y) = tree_row_center(&app, row_of(&app, "short.rs"));
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, target_y);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::NotAllowed);
    let mouse = app.pointer.mouse;
    app.modifiers_changed(ModifiersState::ALT.into());
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    app.modifiers_changed(ModifiersState::empty().into());
    assert_eq!(app.pointer.mouse, mouse);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::NotAllowed);
    app.on_mouse_up(MouseButton::Left);
    assert!(dir.join("a.txt").is_file());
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

/// 按住修饰键时单击打开链接，不按修饰键时只放置光标。
#[test]
fn clicking_with_the_modifier_opens_the_link_under_the_mouse() {
    let (mut app, dir) = notes("source-link-click");
    paint(&mut app);
    caret_in(&mut app, "[[note");
    let pos = app.editor.active().unwrap().selection.head;
    app.select(0, 0);
    hover_pos(&mut app, pos);
    assert_link(&app, None);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(active_name(&app), "index.md");

    // 换到另一行的链接再单击，自然避开双击，不改写连击状态。
    caret_in(&mut app, "[数据]");
    let pos = app.editor.active().unwrap().selection.head;
    hover_pos(&mut app, pos);
    app.modifiers_changed(command_modifiers().into());
    assert_eq!(
        app.pointer.link.as_ref().unwrap().url.as_deref(),
        Some("data.csv")
    );
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    let opened = app.editor.active().unwrap().path.clone();
    assert_eq!(opened, Some(dir.join("near/data.csv")));

    // 相邻 Markdown 链接边界：第一个 `)` 右半格悬停高亮 `a.py`，原地单击也打开 `a.py`。
    std::fs::write(dir.join("near/a.py"), "a = 1\n").unwrap();
    std::fs::write(dir.join("near/b.py"), "b = 2\n").unwrap();
    let adj = dir.join("near/adj.md");
    std::fs::write(&adj, "[A](a.py)[B](b.py)\n").unwrap();
    app.open_path(&adj);
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    let x = app.layout.text.x + app.text_pad() - doc.scroll_x + 8.8 * app.metrics.cell;
    let y = app.layout.text.y + 0.5 * app.fonts.line_height;
    app.on_mouse_move(x, y);
    assert_eq!(
        app.pointer.link.as_ref().unwrap().url.as_deref(),
        Some("a.py")
    );
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(active_name(&app), "a.py");
    let _ = std::fs::remove_dir_all(dir);
}
