//! Markdown 写作命令的测试：源代码和可编辑的预览中设标题、切换列表和引用、插入块和链接，以及
//! `markdown.shortcuts` 关掉后源代码不再使用这些键。

use super::*;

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
/// 写作命令列表按级别数字筛选标题，快捷网格是前 11 项，回车写入所选级别的标记。
#[test]
fn slash_menu_numbers_select_every_heading_level() {
    use crate::app::preview::markdown::slash::{QUICK_COUNT, Slash};
    use crate::app::preview::markdown::suggest::Hit;
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = source_doc("md-slash-heading", "");
    app.track_suggest();
    app.run(winc_editor::Command::Insert("/".into()));
    app.track_suggest();
    let hits = &app.preview.markdown.suggest.hits;
    assert!(hits[..QUICK_COUNT].iter().all(|hit| match hit {
        Hit::Command(command) => command.is_quick(),
        _ => false,
    }));
    assert!(hits[..QUICK_COUNT].contains(&Hit::Command(Slash::Heading(6))));

    app.run(winc_editor::Command::Insert("6".into()));
    app.track_suggest();
    paint(&mut app);
    assert_eq!(
        app.preview.markdown.suggest.hits.first(),
        Some(&Hit::Command(Slash::Heading(6)))
    );
    assert!(app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert_eq!(marked(&app), "###### |");
    let _ = std::fs::remove_dir_all(&dir);
}
