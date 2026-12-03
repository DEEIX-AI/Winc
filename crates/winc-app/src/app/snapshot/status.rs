//! 状态栏的测试：路径（面包屑）及其目录菜单的分段悬停与点击、目录内容的排序与勾选、菜单图标，
//! 以及新版本的提示。

use winc_editor::EntryKind;

use super::*;
use crate::app::status::breadcrumb::{FolderEntry, folder_entries};

#[test]
fn every_crumb_opens_the_folder_it_names() {
    let dir = search_folder("breadcrumb");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let main = root.join("src/main.rs");
    app.open_path(&main);
    paint(&mut app);

    // 路径由目录名、`src`、`main.rs` 三段组成，每段都可点击。
    let crumbs = app.crumbs();
    let names: Vec<&str> = crumbs.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names[1..], ["src", "main.rs"]);
    assert_eq!(crumbs[0].path.as_deref(), Some(root.as_path()));
    assert_eq!(crumbs[2].path.as_deref(), Some(main.as_path()));
    assert_eq!(app.hits.crumbs.len(), 3);

    // 鼠标位于某一段内时悬停该段；位于两段之间的箭头上时没有悬停项。
    let (src, _) = app.hits.crumbs[1];
    let y = src.y + src.h / 2.0;
    app.on_mouse_move(src.x + 4.0, y);
    assert_eq!(app.pointer.hover, Hover::Crumb(1));
    app.on_mouse_move(src.x - 4.0, y);
    assert_eq!(app.pointer.hover, Hover::None);

    // 测试中没有窗口（等同没有系统菜单）：点击后菜单画在窗口中，该段保持按下的样子，Esc 关掉。
    app.on_mouse_move(src.x + 4.0, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.popup().is_some());
    assert_eq!(
        app.overlays.menu_button,
        Some(crate::app::MenuButton::Crumb(1))
    );
    app.popup_logical_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Escape,
    ));
    assert_eq!(app.overlays.menu_button, None);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(main.as_path())
    );

    // 目录名这一段列出根目录的内容：与文件树一样不列出 `.git`；目录在前，与文件之间用分隔线隔开；
    // 各组内按名字自然排序且不区分大小写；通往当前文件的 `src` 打勾。
    let summary = |entries: Vec<FolderEntry>| -> Vec<String> {
        entries
            .into_iter()
            .map(|e| match e {
                FolderEntry::Item {
                    name,
                    kind,
                    checked,
                    ..
                } => {
                    let slash = if kind == EntryKind::Dir { "/" } else { "" };
                    let tick = if checked { " ✓" } else { "" };
                    format!("{name}{slash}{tick}")
                }
                FolderEntry::Separator => "—".to_owned(),
                FolderEntry::Note(text) => format!("（{text}）"),
            })
            .collect()
    };
    assert_eq!(
        summary(folder_entries(&root, &main)),
        [
            "empty/",
            "src/ ✓",
            "—",
            "a.txt",
            "Cargo.toml",
            "data.bin",
            "Dockerfile",
            "img_CubLwUlc3Adg-NoCRm7Qz2Kp.txt",
            "img_WNoiTOenBOrb4lcV1xYt8.json",
            "short.rs",
        ]
    );
    // `src` 段与 `main.rs` 段列出的都是 `src` 的内容，当前文件打勾。
    assert_eq!(
        summary(folder_entries(&root.join("src"), &main)),
        ["config.rs", "main.rs ✓"]
    );
    assert_eq!(
        summary(folder_entries(&root.join("empty"), &main)),
        ["（空目录）"]
    );
    let gone = folder_entries(&root.join("gone"), &main);
    assert!(matches!(&gone[..], [FolderEntry::Note(text)] if text.starts_with("无法读取：")));

    // 未命名的文档没有路径，只显示名字，不可点击。
    app.new_file();
    paint(&mut app);
    assert_eq!(app.crumbs().len(), 1);
    assert!(app.crumbs()[0].path.is_none());
    assert!(app.hits.crumbs.is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn diff_crumbs_open_the_compared_files_folder() {
    use crate::app::input::context_menu::PopupRow;
    use winc_editor::diff_view::{DiffSide, DiffView};

    let dir = search_folder("breadcrumb-diff");
    let mut app = app_with(&dir, false);
    let root = &app.editor.workspace.as_ref().unwrap().root;
    let path = root.join("src/main.rs");
    let neighbor = root.join("src/config.rs");
    let root_file = root.join("a.txt");
    let language = winc_syntax::detect("main.rs");
    for (old, new) in [
        (Some(root_file.clone()), Some(path.clone())),
        (Some(path.clone()), None),
    ] {
        let view = DiffView::new(
            DiffSide::new("old", "old\n", old, language),
            DiffSide::new("new", "new\n", new, language),
        );
        app.editor.show_diff("main.rs", view);
        assert!(app.editor.active().unwrap().path.is_none());
        paint(&mut app);

        let (rect, _) = *app.hits.crumbs.last().unwrap();
        click(&mut app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
        let menu = app.popup().expect("差异文件的路径应当打开目录菜单");
        let rows = &menu.levels[0].rows;
        assert!(rows.iter().any(
            |row| matches!(row, PopupRow::Entry { path: entry, checked: true, .. } if entry == &path)
        ));
        assert!(rows.iter().any(
            |row| matches!(row, PopupRow::Entry { path, dir: false, .. } if path == &neighbor)
        ));
        app.dismiss_popup();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn config_files_show_and_copy_the_key_under_the_caret() {
    let dir = std::env::temp_dir().join(format!("winc-keypath-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("package.json");
    std::fs::write(
        &file,
        "{\n  \"scripts\": {\n    \"build\": \"tsc\"\n  }\n}\n",
    )
    .unwrap();
    let mut app = app_with(&file, false);

    let at = app.editor.active().unwrap().text().line_start(2) + 15;
    app.select(at, at);
    paint(&mut app);
    assert_eq!(app.key_path().as_deref(), Some("scripts.build"));
    app.run_action(crate::keymap::Action::CopyKeyPath);
    assert_eq!(app.clipboard.copied.as_deref(), Some("scripts.build"));

    // 光标移出键所在的位置后，没有可显示的键路径。
    app.select(0, 0);
    assert_eq!(app.key_path(), None);
    app.run_action(crate::keymap::Action::CopyKeyPath);
    assert_eq!(
        app.status.message.as_deref(),
        Some("光标不在 JSON、YAML 或 TOML 的键中")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：工作区内的长路径占满状态栏左侧，消息被截短或不显示。
#[test]
fn long_crumbs_fold_to_keep_the_message() {
    // 目录名较短、层数较多：路径总长不超过 Windows 的 260 个字符。窗口取 800 宽，路径放不下。
    let dir = sample_folder("crumbs-fold");
    let deep: PathBuf = (1..=8).map(|n| format!("directory-{n}")).collect();
    std::fs::create_dir_all(dir.join(&deep)).unwrap();
    let file = dir.join(&deep).join("settings.rs");
    std::fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = app_with(&dir, false);
    let narrow = offscreen(&app, (800.0, 420.0), SCALE);
    app.frame.renderer = Some(narrow);
    app.measure_fonts();
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join(&deep).join("settings.rs"));
    paint(&mut app);
    assert_eq!(app.crumbs().len(), 10);
    let last = app.crumbs().len() - 1;
    // 显示的段（下标）和最后一段的右边缘。
    let shown = |app: &App| {
        let indices: Vec<usize> = app.hits.crumbs.iter().map(|&(_, i)| i).collect();
        let (file, _) = *app.hits.crumbs.last().unwrap();
        (indices, file.right())
    };

    // 放不下时折叠靠近第一段的目录：第一段、最近的几级目录和文件名仍可点击。
    let (before, edge) = shown(&app);
    assert!(before.len() < last + 1, "{before:?}");
    assert_eq!((before[0], *before.last().unwrap()), (0, last));
    assert!(before[1..].windows(2).all(|pair| pair[1] == pair[0] + 1));

    // 很长的消息占左侧的一半：路径让到另一半以内，消息消失后恢复。
    app.flash("无法保存：".repeat(40));
    paint(&mut app);
    let (during, moved) = shown(&app);
    assert!(during.len() < before.len(), "{during:?}");
    assert_eq!((during[0], *during.last().unwrap()), (0, last));
    let right = (app.hits.status.iter()).fold(f32::MAX, |x, (rect, _)| x.min(rect.x));
    assert!(moved <= right / 2.0, "{moved} {right}");
    app.clear_flash();
    paint(&mut app);
    assert_eq!(shown(&app), (before, edge));
    let _ = std::fs::remove_dir_all(&dir);
}
