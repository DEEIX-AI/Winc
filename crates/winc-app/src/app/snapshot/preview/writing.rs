//! Markdown 写作命令的测试：源代码和可编辑的预览中设标题、切换列表和引用、插入块和链接，以及
//! `markdown.shortcuts` 关掉后源代码不再使用这些键。

use super::*;
use crate::keymap::{Action, Context};

/// 打开内容为 `text` 的 Markdown 文件，只看源代码。
fn source_doc(name: &str, text: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("NOTES.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    (app, dir)
}

/// 返回在光标处插入 `|`（有选区时在两端插入 `[`、`]`）后的文档文字。
fn marked(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    let rope = doc.text().rope().unwrap();
    let (a, b) = (
        rope.char_to_byte(doc.selection.from()),
        rope.char_to_byte(doc.selection.to()),
    );
    let mut text = rope.to_string();
    if a == b {
        text.insert(a, '|');
    } else {
        text.insert(b, ']');
        text.insert(a, '[');
    }
    text
}

/// 选中第一处 `needle`。
fn select(app: &mut App, needle: &str) {
    let at = doc_text(app).find(needle).unwrap();
    let doc = app.editor.active_mut().unwrap();
    let rope = doc.text().rope().unwrap();
    let (a, b) = (rope.byte_to_char(at), rope.byte_to_char(at + needle.len()));
    doc.selection = winc_core::Selection::new(a, b);
}

/// 在可编辑的预览中选中第一处 `needle`，显示格式工具栏并重绘。
fn select_with_toolbar(app: &mut App, needle: &str) {
    select(app, needle);
    app.start_live_editing();
    app.offer_selection_toolbar();
    paint(app);
}

#[test]
fn writing_commands_edit_the_markdown_source() {
    let (mut app, dir) = source_doc("md-writing", "标题\n\n一\n二\n\n正文\n");
    assert_eq!(app.key_context(), Context::Markdown);
    put_caret(&mut app, "题", false);
    assert!(app.run_action(Action::MarkdownHeading2));
    assert_eq!(marked(&app), "## 标|题\n\n一\n二\n\n正文\n");
    // 同一级再按一次改回正文，一次撤销回到原样。
    assert!(app.run_action(Action::MarkdownHeading2));
    assert_eq!(marked(&app), "标|题\n\n一\n二\n\n正文\n");
    app.run(winc_editor::Command::Undo);
    app.run(winc_editor::Command::Undo);
    assert_eq!(doc_text(&app), "标题\n\n一\n二\n\n正文\n");

    // 选中两行：改成有序列表，再改成引用。
    select(&mut app, "一\n二");
    assert!(app.run_action(Action::MarkdownOrderedList));
    assert_eq!(marked(&app), "标题\n\n[1. 一\n2. 二]\n\n正文\n");
    assert!(app.run_action(Action::MarkdownQuote));
    assert_eq!(marked(&app), "标题\n\n[> 1. 一\n> 2. 二]\n\n正文\n");

    // 有字的一行上插入代码块和表格：插在下面，光标在可以继续写的地方。
    put_caret(&mut app, "正文", true);
    assert!(app.run_action(Action::MarkdownCodeBlock));
    assert!(marked(&app).ends_with("正文\n\n```|\n\n```\n"));
    app.run(winc_editor::Command::Undo);
    put_caret(&mut app, "正文", true);
    assert!(app.run_action(Action::MarkdownTable));
    assert!(marked(&app).ends_with("正文\n\n| | |  |\n| --- | --- |\n|  |  |\n"));

    // 选中文字插入链接：剪贴板里是网址时作为地址。
    app.run(winc_editor::Command::Undo);
    app.clipboard.copied = Some("https://winc.si".into());
    select(&mut app, "正文");
    assert!(app.run_action(Action::MarkdownLink));
    assert!(marked(&app).ends_with("[正文](https://winc.si)|\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 切换任务勾选框（#1193）：光标所在的一行依次加上、勾选、取消勾选，光标跟着正文；选中的各行
/// 逐行切换，一次撤销。
#[test]
fn the_task_command_toggles_checkboxes_line_by_line() {
    let (mut app, dir) = source_doc("md-writing-task", "你好\n");
    put_caret(&mut app, "你", true);
    for expected in ["- [ ] 你|好\n", "- [x] 你|好\n", "- [ ] 你|好\n"] {
        assert!(app.run_action(Action::MarkdownToggleTask));
        assert_eq!(marked(&app), expected);
    }

    let text = "正文\n- [X] 完成\n尾行\n";
    app.run(winc_editor::Command::SelectAll);
    app.run(winc_editor::Command::Insert(text.into()));
    select(&mut app, "正文\n- [X] 完成");
    assert!(app.run_action(Action::MarkdownToggleTask));
    assert_eq!(doc_text(&app), "- [ ] 正文\n- [ ] 完成\n尾行\n");
    app.run(winc_editor::Command::Undo);
    assert_eq!(doc_text(&app), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 拖动把手或使用右键菜单调整图片大小时，只改写该图片的原文，光标位置和显示方式不变。
#[test]
fn images_resize_by_dragging_the_handle_or_from_the_menu() {
    use winit::event::MouseButton;
    let dir = sample_folder("md-image-resize");
    let png = winc_editor::paste::encode_png(400, 200, &[90; 400 * 200 * 4]).unwrap();
    std::fs::write(dir.join("wide.png"), png).unwrap();
    let path = dir.join("LIVE.md");
    let text = "<p align=\"center\">\n  <img src=\"wide.png\" alt=\"logo\" width=\"128\" />\n</p>\n\n\
        前文\n\n<p align=\"center\">\n  <a href=\"https://winc.si\"><img src=\"wide.png\" \
        alt=\"下载\" width=\"300\"></a>\n</p>\n\n![图](wide.png)\n\n后文\n";
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let [_, button, _] = app.hits.markdown_images[..] else {
        panic!("画出了三张可调整的图片");
    };
    assert_eq!(button.rect.w, 300.0);

    // 居中的图片两侧同时改变：把手左移 80，宽度减少 160。
    let handle = button.handle().unwrap();
    let (x, y) = (handle.x + handle.w / 2.0, handle.y + handle.h / 2.0);
    app.on_mouse_move(x, y);
    paint(&mut app);
    shoot_if_asked(&mut app, "md-image-handle");
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x - 80.0, y);
    paint(&mut app);
    shoot_if_asked(&mut app, "md-image-resizing");
    app.on_mouse_up(MouseButton::Left);
    let changed = "<img src=\"wide.png\" alt=\"下载\" width=\"140\">";
    assert!(doc_text(&app).contains(changed), "{}", doc_text(&app));
    assert!(doc_text(&app).contains("alt=\"logo\" width=\"128\""));
    settle(&mut app);
    assert!(!app.live_caret_shown());
    assert_eq!(app.hits.markdown_images[1].rect.w, 140.0);

    // 右键菜单写入百分比宽度，「原始大小」恢复 Markdown 写法，每次占一步撤销。
    let image = app.hits.markdown_images[2].rect;
    let center = (image.x + image.w / 2.0, image.y + image.h / 2.0);
    right_click(&mut app, center);
    use crate::app::input::context_menu::MenuCommand;
    assert!(menu_commands(&app).contains(&(MenuCommand::ImageWidth(50), true)));
    app.run_menu_command(MenuCommand::ImageWidth(50));
    assert!(doc_text(&app).contains("<img src=\"wide.png\" alt=\"图\" width=\"50%\">"));
    settle(&mut app);
    right_click(&mut app, center);
    app.run_menu_command(MenuCommand::ImageWidth(0));
    assert!(doc_text(&app).contains("\n![图](wide.png)\n"));
    app.run(winc_editor::Command::Undo);
    assert!(doc_text(&app).contains("width=\"50%\""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pasted_standalone_image_can_be_centered_and_aligned_left() {
    use crate::app::input::context_menu::MenuCommand;
    let (mut app, dir) = source_doc("md-paste-centered", "");
    app.config.markdown_center_pasted_images = Some(true);
    let png = winc_editor::paste::encode_png(100, 50, &[90; 100 * 50 * 4]).unwrap();
    app.paste_image(png);
    let centered = r#"<p align="center"><img src="image.png" alt="image"></p>"#;
    assert_eq!(doc_text(&app), centered);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let rect = app.hits.markdown_images[0].rect;
    right_click(&mut app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::ImageCenter(false), true)));
    app.run_menu_command(MenuCommand::ImageCenter(false));
    assert_eq!(doc_text(&app), centered.replace("center", "left"));
    app.run(winc_editor::Command::Undo);
    assert_eq!(doc_text(&app), centered);
    let _ = std::fs::remove_dir_all(dir);
}

/// 粘贴的图片按设置的目录和名字保存，链接写成相对文档的路径。
#[test]
fn pasted_images_follow_the_folder_and_name_settings() {
    use crate::layout::Setting;

    let (mut app, dir) = source_doc("md-paste-image", "");
    app.paste_image(b"one".to_vec());
    assert_eq!(marked(&app), "![[image]](image.png)");
    assert!(dir.join("image.png").is_file());

    // 在设置的「粘贴图片」一组中填写目录和名字。
    for (setting, text) in [
        (Setting::MarkdownImageFolder, "${filename}.assets"),
        (Setting::MarkdownImageName, "${filename}-shot"),
    ] {
        app.settings_start_editing(setting);
        app.edit_field(|f| {
            f.set_text(text);
            true
        });
        app.settings_commit_field();
    }
    put_caret(&mut app, "png)", true);
    app.run(winc_editor::Command::Insert("\n".into()));
    app.paste_image(b"two".to_vec());
    let pasted = "![image](image.png)\n![[NOTES-shot]](NOTES.assets/NOTES-shot.png)";
    assert_eq!(marked(&app), pasted);
    let saved = dir.join("NOTES.assets/NOTES-shot.png");
    assert_eq!(std::fs::read(saved).unwrap(), b"two");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SSH 工作区中，界面线程不能等待远端文件操作，仍能粘贴图片并插入相对链接。
#[test]
fn pasting_images_into_remote_markdown_saves_files_and_inserts_links() {
    use winc_backend::{host_path, remote, virtual_path};

    #[cfg(unix)]
    let _connections = super::super::remote::remote_test();

    let dir = sample_folder("md-paste-remote");
    let source = sample_folder("md-paste-remote-source");
    let doc = dir.join("NOTES.md");
    let image = source.join("copy.png");
    std::fs::write(&doc, "").unwrap();
    std::fs::write(&image, b"copied").unwrap();
    let (requests, to_server) = std::io::pipe().unwrap();
    let (replies, from_server) = std::io::pipe().unwrap();
    let server = std::thread::spawn(move || {
        let _ = remote::serve(requests, from_server);
    });
    let target = winc_backend::Target::new("md-paste-remote").unwrap();
    remote::register(
        target.clone(),
        remote::Connection::over(replies, to_server).unwrap(),
    );
    #[cfg(not(unix))]
    remote::forbid_blocking();

    let mut app = blank_app(false);
    app.open_folder(&virtual_path(&target, &host_path::wire(&dir)));
    app.open_path(&virtual_path(&target, &host_path::wire(&doc)));
    let png = winc_editor::paste::encode_png(1, 1, &[4, 124, 255, 255]).unwrap();
    app.paste_image(png.clone());
    assert_eq!(marked(&app), "![[image]](image.png)");
    assert_eq!(std::fs::read(dir.join("image.png")).unwrap(), png);

    app.config.markdown_image_folder = Some("${filename}.assets".into());
    put_caret(&mut app, "png)", true);
    app.run(winc_editor::Command::Insert("\n".into()));
    app.copy_entry(&virtual_path(&target, &host_path::wire(&image)));
    assert!(app.run_action(Action::Paste));
    assert_eq!(
        marked(&app),
        "![image](image.png)\n![[copy]](NOTES.assets/copy.png)"
    );
    assert_eq!(
        std::fs::read(dir.join("NOTES.assets/copy.png")).unwrap(),
        b"copied"
    );

    row_of(&app, "NOTES.assets");

    remote::disconnect(&target);
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&source);
}

/// 在 `](` 之后输入时列出目录里的文件：按输入筛选，图片只列图片；回车写入相对路径并补上 `)`，
/// Esc 关掉后同一个地址里不再列出。
#[test]
fn link_paths_are_suggested_while_typing() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = source_doc("md-suggest", "");
    std::fs::create_dir_all(dir.join("docs/img")).unwrap();
    std::fs::write(dir.join("docs/guide.md"), "# 指南\n").unwrap();
    std::fs::write(dir.join("docs/img/shot.png"), b"png").unwrap();
    // 文件是测试里新建的：先让文件表重新建起来。
    app.overlays.picker.stale = true;
    app.track_suggest();
    let typed = |app: &mut App, text: &str| {
        app.run(winc_editor::Command::Insert(text.into()));
        app.track_suggest();
    };
    use crate::app::preview::markdown::suggest::Hit;
    let listed = |app: &App| -> Vec<String> {
        let hits = &app.preview.markdown.suggest.hits;
        (hits.iter())
            .map(|hit| match hit {
                Hit::File(path, _) | Hit::Entry(path, ..) => path.clone(),
                Hit::Heading(_, _, slug) => format!("#{slug}"),
                Hit::Command(command) => format!("/{}", command.label()),
                Hit::LanguageServer(row) => row.label.clone(),
            })
            .collect()
    };

    typed(&mut app, "见 [指南](gui");
    assert_eq!(listed(&app), ["docs/guide.md"]);
    paint(&mut app);
    shoot_if_asked(&mut app, "md-suggest");
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(marked(&app), "见 [指南](docs/guide.md)|");

    // 图片只列图片。列表绘制之前按键交给编辑区。
    typed(&mut app, "\n![](");
    assert_eq!(listed(&app), ["docs/img/shot.png"]);
    assert!(!app.suggest_key(&Key::Named(NamedKey::Escape)));
    paint(&mut app);
    // 带修饰键的按键不接管：⇧Tab、⇧↩ 交给编辑区。
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(!app.suggest_key(&Key::Named(NamedKey::Tab)));
    app.pointer.modifiers = Default::default();
    // Esc 关掉以后，在这个地址里继续输入也不再列出。
    assert!(app.suggest_key(&Key::Named(NamedKey::Escape)));
    typed(&mut app, "d");
    assert!(app.preview.markdown.suggest.at.is_none());
    assert!(!app.suggest_key(&Key::Named(NamedKey::Enter)));
    // 只是把光标移进已有的地址里不列出。
    typed(&mut app, ")");
    put_caret(&mut app, "guide", true);
    app.track_suggest();
    assert!(app.preview.markdown.suggest.at.is_none());

    // 地址以 `#` 开头时列出本文的标题，写入锚点。
    typed(&mut app, "\n\n## 安装步骤\n\n见 [安装](#安装");
    assert_eq!(listed(&app), ["#安装步骤"]);
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert!(
        marked(&app).contains("见 [安装](#安装步骤)|"),
        "{}",
        marked(&app)
    );

    // 输入改变后选中回到第一项。
    typed(&mut app, "\n[](");
    assert!(listed(&app).len() > 1);
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::ArrowDown)));
    assert_eq!(app.preview.markdown.suggest.selected, 1);
    typed(&mut app, "d");
    assert_eq!(app.preview.markdown.suggest.selected, 0);

    // 换到别的标签再回来：没有输入，不再列出。
    let notes = app.editor.active().unwrap().path.clone().unwrap();
    app.open_path(&dir.join("short.rs"));
    app.editor.load_active();
    app.track_suggest();
    app.open_path(&notes);
    app.track_suggest();
    assert!(app.preview.markdown.suggest.at.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：地址含 `/` 时列出所指目录中的各项，目录在前；选中目录后继续列出其中的各项。相对地址
/// 从文档所在的目录起算，名字中的空格写成 `%20`。
#[test]
fn link_paths_complete_folder_by_folder() {
    use crate::app::preview::markdown::suggest::Hit;
    use winit::keyboard::{Key, NamedKey};
    let (mut app, dir) = source_doc("md-suggest-folder", "");
    std::fs::create_dir_all(dir.join("docs/img")).unwrap();
    std::fs::create_dir_all(dir.join("my notes")).unwrap();
    std::fs::write(dir.join("docs/guide.md"), "# 指南\n").unwrap();
    std::fs::write(dir.join("docs/img/shot.png"), b"png").unwrap();
    std::fs::write(dir.join("my notes/a b.md"), "").unwrap();
    // 目录在后台读好后才有结果：测试中读取在当前线程完成，再看一次即按其中的各项筛选。
    let track = |app: &mut App| {
        app.track_suggest();
        app.track_suggest();
    };
    let typed = |app: &mut App, text: &str| {
        app.run(winc_editor::Command::Insert(text.into()));
        track(app);
    };
    let listed = |app: &App| -> Vec<String> {
        (app.preview.markdown.suggest.hits.iter())
            .map(|hit| match hit {
                Hit::Entry(name, _, true) => format!("{name}/"),
                Hit::Entry(name, _, false) => name.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    };
    let enter = |app: &mut App| {
        paint(app);
        assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
        track(app);
    };

    app.track_suggest();
    typed(&mut app, "见 [指南](./");
    let root = listed(&app);
    assert_eq!(root[..3], ["docs/", "my notes/", "src/"], "{root:?}");
    assert!(root.contains(&"Cargo.toml".to_owned()), "{root:?}");
    assert!(!root.contains(&"NOTES.md".to_owned()), "{root:?}");
    paint(&mut app);
    shoot_if_asked(&mut app, "md-suggest-folder");
    enter(&mut app);
    assert_eq!(marked(&app), "见 [指南](./docs/|");
    assert_eq!(listed(&app), ["img/", "guide.md"]);
    typed(&mut app, "G");
    assert_eq!(listed(&app), ["guide.md"]);
    enter(&mut app);
    assert_eq!(marked(&app), "见 [指南](./docs/guide.md)|");
    assert!(app.preview.markdown.suggest.at.is_none());

    // 图片只列出目录和图片。
    typed(&mut app, "\n![](docs/");
    assert_eq!(listed(&app), ["img/"]);
    // 名字中的空格写成 `%20`，之后的地址仍按目录补全。
    typed(&mut app, ")\n[](./my");
    assert_eq!(listed(&app), ["my notes/"]);
    enter(&mut app);
    assert!(
        marked(&app).ends_with("[](./my%20notes/|"),
        "{}",
        marked(&app)
    );
    assert_eq!(listed(&app), ["a b.md"]);
    enter(&mut app);
    assert!(marked(&app).ends_with("[](./my%20notes/a%20b.md)|"));

    // 子目录中的文档：`./` 列出文档所在的目录（不含文档自己），`../` 列出上一级。
    app.open_path(&dir.join("docs/guide.md"));
    app.editor.load_active();
    put_caret(&mut app, "指南", true);
    track(&mut app);
    typed(&mut app, "\n\n[](./");
    assert_eq!(listed(&app), ["img/"]);
    typed(&mut app, ")\n[](../do");
    assert_eq!(listed(&app), ["docs/", "Dockerfile"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：打字机模式下在文末编辑时，光标所在行居中的滚动位置超过普通的上限；自动保存后文件监视
/// 报告变化，限制滚动范围时滚回上限，编辑区上下跳动。
#[test]
fn typewriter_scroll_past_the_end_survives_file_changes() {
    let text: String = (0..80).map(|i| format!("第 {i} 段\n\n")).collect();
    let (mut app, dir) = source_doc("md-typewriter-end", &text);
    assert!(app.run_action(Action::MarkdownTypewriterMode));
    app.scroll.keyed = true;
    put_caret(&mut app, "第 79 段", true);
    app.ensure_caret_visible();
    app.scroll.glide = None;
    let scroll = app.editor.active().unwrap().scroll_line;
    assert!(scroll > app.max_scroll_line(), "文末的行居中");

    let path = dir.join("NOTES.md");
    app.apply_changes(winc_editor::Changes {
        paths: vec![path],
        rescan: false,
        git: false,
        repository: false,
    });
    assert_eq!(app.editor.active().unwrap().scroll_line, scroll);
    // 滚轮向上滚一行同样不先滚回上限。
    let id = app.editor.active().unwrap().id;
    app.scroll_editor_by_pixels(id, 0.0, app.fonts.line_height);
    let wheeled = app.editor.active().unwrap().scroll_line;
    assert!((wheeled - (scroll - 1.0)).abs() < 1e-6, "{wheeled}");

    // 关闭打字机模式后按普通的上限限制。
    assert!(app.run_action(Action::MarkdownTypewriterMode));
    app.clamp_scroll();
    assert_eq!(
        app.editor.active().unwrap().scroll_line,
        app.max_scroll_line()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 点标题左边的箭头收起下面的一节，再点一次展开；收起时光标在这一节里的移到标题末尾。
#[test]
fn headings_fold_their_sections_in_the_preview() {
    let (mut app, dir) = live_doc(
        "md-fold",
        "# 甲\n\n第一段\n\n## 子\n\n第二段\n\n# 乙\n\n第三段\n",
    );
    let shown = |app: &App| crate::app::preview::markdown::laid::full_text(app).unwrap();
    let full = app.preview.markdown.height;
    assert!(shown(&app).contains("第一段"));
    // 光标放进要收起的一节里，再收起：光标回到标题末尾，这一节不再显示。
    put_caret(&mut app, "第二段", true);
    app.start_live_editing();
    app.toggle_heading_fold("甲");
    settle(&mut app);
    assert_eq!(app.live_caret_source(), doc_text(&app).find("\n"));
    let text = shown(&app);
    assert!(!text.contains("第一段") && !text.contains("第二段") && text.contains("第三段"));
    assert!(app.preview.markdown.height < full);

    // 鼠标停在标题上时显示箭头，单击展开。
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let area = app.preview.markdown.area;
    let top = area.y - app.preview.markdown.scroll() + laid.pad + laid.tops[0];
    app.on_mouse_move(area.x + area.w / 2.0, top + 4.0);
    paint(&mut app);
    shoot_if_asked(&mut app, "md-fold");
    let (arrow, ..) = (app.hits.markdown_links.iter())
        .find(|(_, url, _)| url.ends_with("fold:甲"))
        .unwrap()
        .clone();
    super::click(&mut app, (arrow.x + arrow.w / 2.0, arrow.y + arrow.h / 2.0));
    settle(&mut app);
    assert!(shown(&app).contains("第一段"));

    // 分栏时左边的光标在标题「乙」上：箭头与标出光标所在行的竖条同一列，竖条不再另画。
    app.set_preview_mode(PreviewMode::Split);
    app.focus = crate::app::Focus::Editor;
    put_caret(&mut app, "# 乙", true);
    settle(&mut app);
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let area = app.preview.markdown.area;
    let heading = laid.sections.iter().rposition(|s| s.is_some()).unwrap();
    let top = area.y - app.preview.markdown.scroll() + laid.pad + laid.tops[heading];
    app.on_mouse_move(area.x + area.w / 2.0, top + 4.0);
    paint(&mut app);
    shoot_if_asked(&mut app, "md-fold-split");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：HTML 块中前一张图片无法加载时，调整的仍是右键点击的图片。
#[test]
fn resizing_picks_the_clicked_image_when_an_earlier_one_fails() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = sample_folder("md-image-resize-failed");
    let png = winc_editor::paste::encode_png(200, 80, &[90; 200 * 80 * 4]).unwrap();
    std::fs::write(dir.join("logo.png"), png).unwrap();
    let path = dir.join("LIVE.md");
    let text = "<p align=\"center\">\n  <img src=\"missing.png\" alt=\"无\">\n  \
        <img src=\"logo.png\" alt=\"标志\">\n</p>\n\n后文\n";
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let [image] = app.hits.markdown_images[..] else {
        panic!("只画出了读得出的那张");
    };
    let center = (image.rect.x + 20.0, image.rect.y + 20.0);
    right_click(&mut app, center);
    app.run_menu_command(MenuCommand::ImageWidth(50));
    let changed =
        "<img src=\"missing.png\" alt=\"无\">\n  <img src=\"logo.png\" alt=\"标志\" width=\"50%\">";
    assert!(doc_text(&app).contains(changed), "{}", doc_text(&app));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 指向收起的一节中标题的链接不标为失效，跳转时展开该节。
#[test]
fn links_into_folded_sections_unfold_them() {
    let text = "# 总\n\n见[子](#子)\n\n## 节\n\n### 子\n\n内容\n\n## 后\n\n尾\n";
    let (mut app, dir) = live_doc("md-fold-anchor", text);
    app.toggle_heading_fold("节");
    settle(&mut app);
    assert!(crate::app::preview::markdown::laid::anchor_box(&app, "子").is_none());
    assert_eq!(app.check_markdown_link("#子"), None);
    app.jump_to_anchor("子");
    settle(&mut app);
    let id = app.editor.active().unwrap().id;
    assert!(!app.preview.markdown.folds.contains_key(&id));
    assert!(crate::app::preview::markdown::laid::anchor_box(&app, "子").is_some());
    // 在标题列表中点收起的一节里的标题同样展开。
    app.toggle_heading_fold("节");
    settle(&mut app);
    assert_eq!(app.hits.markdown_toc_blocks.len(), 4);
    app.press_toc(crate::app::preview::markdown::TocTarget::Heading(2));
    settle(&mut app);
    assert!(!app.preview.markdown.folds.contains_key(&id));
    assert!(crate::app::preview::markdown::laid::anchor_box(&app, "子").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：源代码中写作命令的列表覆盖在文字上方，鼠标位于列表上时显示箭头。
#[test]
fn the_text_cursor_leaves_the_slash_list_in_the_source() {
    use winit::window::CursorIcon;
    let (mut app, dir) = source_doc("md-slash-cursor", "");
    app.track_suggest();
    app.run(winc_editor::Command::Insert("/".into()));
    app.track_suggest();
    paint(&mut app);
    let card = app.hits.suggest_card.expect("列出写作命令");
    app.on_mouse_move(card.x + card.w / 2.0, card.y + card.h / 2.0);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：源代码中写作命令的列表覆盖在文字上方，在列表上右键不弹出编辑区的菜单，光标不动，
/// 列表保持打开。
#[test]
fn right_clicks_on_the_slash_list_reach_no_menu() {
    let (mut app, dir) = source_doc("md-slash-menu", "");
    app.track_suggest();
    app.run(winc_editor::Command::Insert("/".into()));
    app.track_suggest();
    paint(&mut app);
    let card = app.hits.suggest_card.expect("列出写作命令");
    let caret = app.editor.active().unwrap().selection;
    right_click(&mut app, (card.x + card.w / 2.0, card.y + card.h / 2.0));
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(app.editor.active().unwrap().selection, caret);
    paint(&mut app);
    assert!(app.hits.suggest_card.is_some(), "列表保持打开");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：连续点击格式工具栏的按钮时，选区随标记的增删和字形的变化改变宽度，工具栏跟着选区的
/// 中点左右移动。
#[test]
fn the_format_toolbar_stays_put_while_its_buttons_are_clicked() {
    use crate::app::preview::markdown::toolbar::Tool;
    let (mut app, dir) = live_doc("md-toolbar-steady", "前文\n\n这是一段要强调的文字。\n");
    select_with_toolbar(&mut app, "强调");
    let card = app.hits.selection_card.unwrap();
    let tools = [
        Tool::Bold,
        Tool::Bold,
        Tool::Code,
        Tool::Highlight,
        Tool::Bold,
    ];
    for tool in tools {
        let (button, _) = *(app.hits.selection_tools.iter())
            .find(|(_, t)| *t == tool)
            .unwrap();
        super::click(
            &mut app,
            (button.x + button.w / 2.0, button.y + button.h / 2.0),
        );
        paint(&mut app);
        let now = app.hits.selection_card.expect("点击后仍显示工具栏");
        assert_eq!(
            now.x,
            card.x,
            "点击 {tool:?} 后工具栏移动：{}",
            doc_text(&app)
        );
    }
    // 重新选中文字后不再沿用固定的位置，按新的选区放置。
    select_with_toolbar(&mut app, "前文");
    assert!(app.hits.selection_card.is_some());
    let toolbar = app.preview.markdown.toolbar.unwrap();
    assert_eq!(toolbar.left, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 在上方、下方插入行：源码中开出新行，光标移过去；可编辑的预览中不接手，`⇧↩`、`⌘↩` 仍由预览
/// 处理（段内换行、勾选任务项）。
#[test]
fn inserting_lines_works_in_the_source_and_leaves_the_preview_keys_alone() {
    let (mut app, dir) = source_doc("md-open-line", "甲乙\n丙\n");
    put_caret(&mut app, "甲", true);
    assert!(app.run_action(Action::InsertLineBelow));
    assert!(app.run_action(Action::InsertLineAbove));
    assert_eq!(marked(&app), "甲乙\n|\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);

    let (mut app, dir) = live_doc("md-open-line-live", "甲乙\n");
    put_caret(&mut app, "甲", true);
    app.start_live_editing();
    assert!(!app.run_action(Action::InsertLineBelow));
    assert!(!app.run_action(Action::InsertLineAbove));
    assert_eq!(doc_text(&app), "甲乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归（#901）：单独按修饰键和复制键不收起格式工具栏，一些划词工具在选中文字后模拟按下复制键；
/// 其他按键收起。
#[test]
fn modifier_and_copy_keys_keep_the_format_toolbar() {
    use crate::keymap::{KeyCode, Mods, Os, Stroke};
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-toolbar-keys", "这是一段要强调的文字。\n");
    select_with_toolbar(&mut app, "强调");
    let cmd = if Os::CURRENT == Os::Mac {
        Mods::META
    } else {
        Mods::CTRL
    };
    let stroke = |mods, c| {
        Some(Stroke {
            mods,
            key: KeyCode::Char(c),
        })
    };
    let cases = [
        (Key::Named(NamedKey::Shift), None, true),
        (Key::Character("c".into()), stroke(cmd, 'c'), true),
        (Key::Character("x".into()), stroke(cmd, 'x'), false),
        (Key::Character("a".into()), stroke(Mods::NONE, 'a'), false),
    ];
    for (key, stroke, keeps) in cases {
        assert_eq!(app.keeps_selection_toolbar(&key, stroke), keeps, "{key:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 粘贴为纯文本：选中文字后粘贴网址不写成链接，原样插入；整行复制的内容仍插入到当前行上方，
/// 同普通的粘贴。源代码的右键菜单里「粘贴」下面就是它，写着它的快捷键。
///
/// 回归：整行复制以换行符结尾的文件的最后一行，曾多带一个换行符，粘贴后多出一个空行。
#[test]
fn pasting_as_plain_text_skips_the_markdown_rewriting() {
    use crate::app::PopupRow;
    use crate::app::input::context_menu::MenuCommand;

    let (mut app, dir) = source_doc("md-paste-plain", "说明\n甲\n乙\n");
    select(&mut app, "说明");
    app.clipboard.copied = Some("https://winc.si".into());
    assert!(app.run_action(Action::MarkdownPastePlain));
    assert_eq!(doc_text(&app), "https://winc.si\n甲\n乙\n");

    // 整行复制「乙」，光标放到「甲」上：插入到「甲」上方。
    put_caret(&mut app, "乙", false);
    app.copy(false);
    // 「乙」是最后一行、文件以换行符结尾：复制的就是「乙」一行，不多一个空行。
    assert_eq!(app.clipboard.copied.as_deref(), Some("乙\n"));
    put_caret(&mut app, "甲", false);
    assert!(app.run_action(Action::MarkdownPastePlain));
    assert_eq!(doc_text(&app), "https://winc.si\n乙\n甲\n乙\n");

    // 右键菜单：「粘贴」之后是「粘贴为纯文本」，带快捷键。
    let (text, lh) = (app.layout.text, app.fonts.line_height);
    right_click(&mut app, (text.x + 20.0, text.y + lh / 2.0));
    let commands: Vec<MenuCommand> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    let paste = commands
        .iter()
        .position(|&c| c == MenuCommand::Paste)
        .unwrap();
    assert_eq!(commands.get(paste + 1), Some(&MenuCommand::PastePlain));
    let plain = app.menu_label(MenuCommand::PastePlain).title;
    let key = (app.popup().unwrap().levels[0].rows.iter()).find_map(|r| match r {
        PopupRow::Item { label, key, .. } if label.title == plain => Some(key.clone()),
        _ => None,
    });
    assert!(key.is_some_and(|k| !k.is_empty()), "菜单上没有写快捷键");
    let _ = std::fs::remove_dir_all(&dir);
}
