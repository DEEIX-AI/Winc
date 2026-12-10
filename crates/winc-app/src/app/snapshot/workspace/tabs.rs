//! 标签栏的测试：按序号与最近使用切换、拖动调整顺序、把未命名文档拖到文件树上另存、多选与关闭、
//! 双击关闭、窗口变窄时留住当前标签，以及图片和 SVG 的预览标签。

use super::*;

fn names(app: &App) -> Vec<String> {
    app.editor
        .documents
        .iter()
        .map(|d| d.name().into_owned())
        .collect()
}

/// 返回第 `index` 个标签（从 0 起）内的一点：距标签左边缘 20 逻辑像素，垂直居中。
fn tab_point(app: &App, index: usize) -> (f32, f32) {
    let rect = app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab;
    (rect.x + 20.0, rect.y + rect.h / 2.0)
}

fn tab_rect(app: &App, index: usize) -> Rect {
    app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab
}

/// 「转到第 N 个标签页」按标签栏的顺序切换；没有第 N 个标签页时不切换。
#[test]
fn numbered_tab_commands_switch_by_position() {
    use crate::keymap::Action;
    let dir = search_folder("tab-numbers");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.open_path(&dir.join("src/config.rs"));
    app.open_path(&dir.join("Cargo.toml"));
    let active = |app: &App| app.editor.active().map(|d| d.name().into_owned());

    app.focus = Focus::Terminal;
    app.run_action(Action::FocusTab1);
    assert_eq!(active(&app).as_deref(), Some("main.rs"));
    assert_eq!(app.focus, Focus::Editor);
    app.run_action(Action::FocusTab3);
    assert_eq!(active(&app).as_deref(), Some("Cargo.toml"));
    app.run_action(Action::FocusTab9);
    assert_eq!(active(&app).as_deref(), Some("Cargo.toml"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `⌃Tab` 按最近使用的顺序列出标签页：按住 `Ctrl` 时 `Tab` 移动选中项，松开切换；`Esc` 不切换。
/// 从命令面板打开时没有按住的键，回车切换。
#[test]
fn ctrl_tab_switches_tabs_by_recent_use() {
    use crate::app::snapshot::editor::navigation::press;
    use crate::keymap::{Action, KeyCode};
    use winit::keyboard::ModifiersState;

    let dir = search_folder("tab-switch");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    paint(&mut app);
    app.open_path(&dir.join("src/config.rs"));
    paint(&mut app);
    app.open_path(&dir.join("Cargo.toml"));
    paint(&mut app);
    let active = |app: &App| app.editor.active().map(|d| d.name().into_owned()).unwrap();
    let names = |app: &App| -> Vec<String> {
        let list = app.tab_switch.list.as_ref().unwrap();
        let name = |id: &DocumentId| app.editor.document(*id).unwrap().name().into_owned();
        list.rows.iter().map(name).collect()
    };
    let release = |app: &mut App| {
        app.pointer.modifiers = ModifiersState::empty();
        app.tab_switch_modifiers();
        paint(app);
    };

    // 按下并松开：切到上一个使用的标签页。
    app.pointer.modifiers = ModifiersState::CONTROL;
    assert!(press(&mut app, &["ctrl"], KeyCode::Tab));
    assert_eq!(names(&app), ["Cargo.toml", "config.rs", "main.rs"]);
    paint(&mut app);
    assert!(!app.hits.tab_switch.is_empty());
    release(&mut app);
    assert_eq!(active(&app), "config.rs");
    assert!(app.tab_switch.list.is_none());

    // 按住 `Ctrl` 再按一次 `Tab`，选到更早使用的；松开 `Shift` 不算松开。
    app.pointer.modifiers = ModifiersState::CONTROL;
    press(&mut app, &["ctrl"], KeyCode::Tab);
    press(&mut app, &["ctrl"], KeyCode::Tab);
    app.pointer.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.tab_switch_modifiers();
    app.pointer.modifiers = ModifiersState::CONTROL;
    app.tab_switch_modifiers();
    assert!(app.tab_switch.list.is_some());
    release(&mut app);
    assert_eq!(active(&app), "main.rs");

    // `⌃⇧Tab` 选中最早使用的；`Esc` 关闭列表，不切换。
    app.pointer.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    press(&mut app, &["ctrl", "shift"], KeyCode::Tab);
    let list = app.tab_switch.list.as_ref().unwrap();
    assert_eq!(list.selected, list.rows.len() - 1);
    app.close_tab_switch();
    release(&mut app);
    assert_eq!(active(&app), "main.rs");

    // 从命令面板打开：松开修饰键不切换，回车切换。
    app.run_action(Action::SwitchTab);
    app.tab_switch_modifiers();
    assert!(app.tab_switch.list.is_some());
    app.accept_tab_switch();
    assert_eq!(active(&app), "config.rs");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_a_tab_reorders_the_tabs() {
    let dir = search_folder("tabs-drag");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    app.open_path(&dir.join("src/config.rs"));
    app.open_path(&dir.join("Cargo.toml"));
    paint(&mut app);
    assert_eq!(names(&app), ["main.rs", "config.rs", "Cargo.toml"]);

    // 按下即切换到该标签；鼠标移动 3 像素仍算单击，顺序不变。
    let (x, y) = tab_point(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.editor.active, Some(0));
    app.on_mouse_move(x + 3.0, y);
    assert!(app.dragged_tab().is_none());
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(names(&app), ["main.rs", "config.rs", "Cargo.toml"]);

    // 向右拖过 `config.rs` 的中线时与 `config.rs` 交换位置；被拖动的标签跟随鼠标，所有悬停
    // 效果关闭。
    let config = tab_rect(&app, 1);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x + config.w / 2.0 + 10.0, y);
    app.on_mouse_move(x + config.w / 2.0 + 10.0, y);
    assert_eq!(names(&app), ["config.rs", "main.rs", "Cargo.toml"]);
    assert_eq!(app.editor.active().unwrap().name(), "main.rs");
    assert_eq!(app.pointer.hover, Hover::None);
    // 在中线附近稍微往回移动，不会换回原位。
    app.on_mouse_move(x + config.w / 2.0 + 5.0, y);
    assert_eq!(names(&app), ["config.rs", "main.rs", "Cargo.toml"]);
    app.on_mouse_move(x + config.w / 2.0 + 10.0, y);
    paint(&mut app);
    let lifted = tab_rect(&app, 1);
    assert_eq!(lifted.x + 20.0, x + config.w / 2.0 + 10.0);
    // 鼠标下命中的是正在拖动的标签，而不是被遮挡的标签。
    assert_eq!(app.tab_at(x + config.w / 2.0 + 10.0, y), Some((1, false)));

    // 拖到最右边之外也只能到最后一个位置，不会拖出标签栏。
    app.on_mouse_move(app.layout.window.w - 4.0, y);
    assert_eq!(names(&app), ["config.rs", "Cargo.toml", "main.rs"]);
    paint(&mut app);
    let last = tab_rect(&app, 2);
    assert!(last.right() <= app.tabs.view.right());

    // 松开后停留在新位置，滑动动画结束时恰好落在标签位置。
    app.on_mouse_up(MouseButton::Left);
    assert!(app.dragged_tab().is_none());
    assert_eq!(names(&app), ["config.rs", "Cargo.toml", "main.rs"]);
    assert_eq!(app.editor.active().unwrap().name(), "main.rs");
    app.tabs.slides.clear();
    paint(&mut app);
    let (a, b) = (tab_rect(&app, 1), tab_rect(&app, 2));
    assert_eq!(b.x, a.right() + TAB_GAP);

    // 一次向左拖动越过两个标签。
    let (x, y) = tab_point(&app, 2);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(4.0, y);
    assert_eq!(names(&app), ["main.rs", "config.rs", "Cargo.toml"]);

    // 拖动过程中该标签被关闭（快捷键）：不留下任何拖动状态。
    app.close_tab(0);
    app.on_mouse_move(300.0, y);
    assert!(app.tabs.drag.is_none());
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(names(&app), ["config.rs", "Cargo.toml"]);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn switching_apps_mid_drag_drops_the_tab() {
    let dir = search_folder("tabs-focus");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    app.open_path(&dir.join("src/config.rs"));
    paint(&mut app);
    let (x, y) = tab_point(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x + 40.0, y);
    assert!(app.dragged_tab().is_some());

    // 按住鼠标时切换到其他应用，窗口收不到松开事件：此处结束拖动，切回后标签不再跟随鼠标。
    app.drop_drags();
    assert!(app.tabs.drag.is_none());
    app.on_mouse_move(x + 200.0, y);
    assert!(app.dragged_tab().is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 未命名文档的标签拖到文件树中的目录上松开：在该目录中插入填好名字的输入行，确认后文档保存为
/// 该目录中的新文件，仍是原来的标签。
#[test]
fn dropping_an_untitled_tab_on_a_folder_saves_it_there() {
    let dir = search_folder("tabs-save-drop");
    let mut app = app_with(&dir, false);
    app.new_file();
    app.run(winc_editor::Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    paint(&mut app);
    let (x, y) = tab_point(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    let (x, y) = tree_row_center(&app, 0);
    app.on_mouse_move(x, y);
    app.on_mouse_up(MouseButton::Left);
    let src = dir.join("src");
    let input = app.panels.name_input.as_ref().unwrap();
    assert_eq!((&input.dir, input.field.text()), (&src, "untitled.txt"));

    app.submit_name_input();
    let path = src.join("untitled.txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "draft");
    let doc = app.editor.document(id).unwrap();
    assert_eq!(doc.path.as_deref(), Some(path.as_path()));
    assert!(!doc.is_dirty());
    assert_eq!(app.editor.tab_count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn images_open_as_previews_decoded_in_the_background() {
    let dir = sample_folder("image-preview");
    let path = dir.join("red.jpg");
    std::fs::write(
        &path,
        include_bytes!("../../../../../winc-preview/testdata/red-8x8.jpg"),
    )
    .unwrap();
    let mut app = app_with(&path, false);
    // 标签先打开，图片在后台解码。
    assert!(matches!(
        app.editor.active().unwrap().picture,
        Some(winc_editor::PictureState::Loading)
    ));
    app.wait_for_images();
    paint(&mut app);

    let doc = app.editor.active().unwrap();
    let picture = doc.picture().expect("打开成图片预览");
    assert_eq!((picture.width, picture.height), (8, 8));
    // 图片没有文本，不能编辑，也不能查找。
    assert!(doc.readonly);
    app.run_action(crate::keymap::Action::Find);
    assert!(!app.bars.find.open);
    // 小图按原大小显示，占 8 个逻辑像素；屏幕按 2 倍缩放，放大后按双线性插值缓存。
    let (picture, area) = app.shown_picture().unwrap();
    let rect = app.preview.picture_view.rect(picture, area).unwrap();
    assert_eq!((rect.w, rect.h), (8.0, 8.0));
    assert_eq!(
        app.preview.picture_cache.as_ref().unwrap().width(),
        (8.0 * SCALE) as u32
    );

    // 其他程序替换了图片文件：重新解码。
    std::fs::write(&path, image_bytes_16()).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let root = app.editor.root().unwrap().to_path_buf();
    app.apply_changes(winc_editor::Changes {
        paths: vec![root.join("red.jpg")],
        rescan: false,
        git: false,
        repository: false,
    });
    app.wait_for_images();
    let picture = app.editor.active().unwrap().picture().unwrap();
    assert_eq!((picture.width, picture.height), (16, 4));

    // 损坏的图片：显示原因，可以重试。
    std::fs::write(dir.join("broken.png"), b"\x89PNG\r\n\x1a\nbroken").unwrap();
    app.open_path(&dir.join("broken.png"));
    app.wait_for_images();
    let doc = app.editor.active().unwrap();
    assert!(doc.picture.is_none());
    assert!(matches!(
        &doc.unsupported,
        Some(winc_editor::Unsupported::Unreadable(r)) if r.contains("无法解码")
    ));

    // 切换到其他标签：缩放后的缓存图不保留。
    app.new_file();
    paint(&mut app);
    assert!(app.preview.picture_cache.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn svg_opens_as_source_and_toggles_to_a_preview() {
    use crate::keymap::Action;

    let dir = sample_folder("svg-preview");
    let path = dir.join("dot.svg");
    std::fs::write(
        &path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="red"/><path d="M0 0L9 9" stroke="red" marker-end="url(#m)"/></svg>"#,
    )
    .unwrap();
    let mut app = app_with(&path, false);
    let doc = app.editor.active().unwrap();
    assert!(doc.shows_text() && doc.can_preview() && !doc.readonly);
    // 「源代码 / 分栏 / 预览」三段切换在标签栏右端，标签栏给它让出位置。
    paint(&mut app);
    let button = app.layout.preview;
    assert!(button.w > 0.0);
    assert!(app.layout.tabs.right() < button.x);
    assert_eq!(button.right(), app.layout.top_bar.right() - 8.0);

    // 点三段切换的「预览」：文档只读，状态栏显示图片大小、未能绘制的特性（箭头标记）。
    let [_, _, eye] = crate::layout::preview_segments(button);
    crate::app::snapshot::click(&mut app, (eye.x + 4.0, eye.y + 4.0));
    app.wait_for_images();
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    let picture = doc.picture().expect("SVG 预览");
    assert_eq!(
        (picture.width, picture.height, picture.format),
        (24, 24, "SVG")
    );
    assert_eq!(picture.missing(), ["箭头标记"]);
    assert!(doc.readonly && !doc.shows_text());
    assert_eq!(
        app.layout.preview, button,
        "预览时三段切换还在，点「源代码」回去"
    );
    // 小图标按长边 256 逻辑像素放大显示。
    let cache = app.preview.picture_cache.as_ref().unwrap();
    assert_eq!(cache.width(), (256.0 * SCALE) as u32);
    app.run(winc_editor::Command::Insert("x".into()));
    assert!(!app.editor.active().unwrap().is_dirty());

    // 切回源代码：仍然可以编辑；编辑后再预览，绘制的是修改后的内容。
    app.run_action(Action::TogglePreview);
    let doc = app.editor.active().unwrap();
    assert!(doc.shows_text() && !doc.readonly);
    app.run_action(Action::SelectAll);
    app.run(winc_editor::Command::Insert(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="5"/>"#.into(),
    ));
    app.run_action(Action::TogglePreview);
    app.wait_for_images();
    let picture = app.editor.active().unwrap().picture().unwrap();
    assert_eq!((picture.width, picture.height), (10, 5));

    // 无法绘制时显示原因，并提供「显示源代码」。
    app.run_action(Action::TogglePreview);
    app.run_action(Action::SelectAll);
    app.run(winc_editor::Command::Insert("<svg".into()));
    app.run_action(Action::TogglePreview);
    app.wait_for_images();
    paint(&mut app);
    assert!(matches!(
        &app.editor.active().unwrap().picture,
        Some(winc_editor::PictureState::Failed(r)) if r.contains("XML")
    ));
    assert!(
        app.hits
            .placeholder
            .iter()
            .any(|(_, a)| *a == crate::app::PlaceholderAction::ShowSource)
    );

    // 其他类型的文件不能预览。
    app.new_file();
    paint(&mut app);
    assert_eq!(app.layout.preview.w, 0.0, "不能预览的文件没有这个按钮");
    app.run_action(Action::TogglePreview);
    assert_eq!(
        app.status.message.as_deref(),
        Some("仅支持预览 SVG、Markdown、CSV 和 TSV 文件")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回一张 16×4 像素的全白 PNG 的字节。
fn image_bytes_16() -> Vec<u8> {
    // 手写最小的 PNG：IHDR、一个 IDAT 块（deflate 存储块，不压缩）、IEND。
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let (w, h) = (16u32, 4u32);
    let mut raw = Vec::new();
    for _ in 0..h {
        raw.push(0);
        raw.extend(std::iter::repeat_n(255u8, (w * 3) as usize));
    }
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
    z.extend_from_slice(&raw);
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    // IHDR 的后五个字节：位深 8、颜色类型 2（RGB）、压缩方法 0、滤波方法 0、不隔行扫描（0）。
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[test]
fn close_tab_key_closes_the_window_once_no_tab_is_left() {
    use crate::app::snapshot::editor::navigation::press;
    use crate::keymap::KeyCode::Char;

    let dir = search_folder("close-tab-key");
    let mut app = app_with(&dir.join("Cargo.toml"), false);
    assert_eq!(app.editor.documents.len(), 1);
    // macOS 上关闭标签页是 ⌘W，其他系统上是 Ctrl+F4。
    let close = |app: &mut App| match cfg!(target_os = "macos") {
        true => press(app, &["cmd"], Char('w')),
        false => press(app, &["ctrl"], crate::keymap::KeyCode::F(4)),
    };

    // 有标签时关闭标签，窗口不关。
    assert!(close(&mut app));
    assert!(app.editor.documents.is_empty());
    assert!(!app.window.hidden && !app.closing.quit_requested);

    // 命令面板里的「关闭标签页」在没有标签时什么也不做。
    app.run_action(crate::keymap::Action::CloseTab);
    assert!(!app.window.hidden && !app.closing.quit_requested);

    // 没有标签时再按一次：关闭窗口（#850）。macOS 上应用不退出（留在程序坞中）；其他系统上关的是
    // 最后一个窗口，应用退出。
    close(&mut app);
    let macos = cfg!(target_os = "macos");
    assert_eq!(app.window.hidden, macos);
    assert_eq!(app.closing.quit_requested, !macos);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 打开「自动关闭空窗口」后，没有打开目录的窗口关掉最后一个标签即关闭；打开了目录的窗口仍回到
/// 开始页。
#[test]
fn closing_the_last_tab_closes_a_window_without_a_folder_once_enabled() {
    let dir = search_folder("close-when-empty");
    let mut app = app_with(&dir.join("Cargo.toml"), false);
    app.config.close_when_empty = Some(true);
    app.run_action(crate::keymap::Action::CloseTab);
    assert!(app.editor.documents.is_empty());
    assert!(!app.window.hidden && !app.closing.quit_requested);

    let mut app = blank_app(false);
    app.settings_toggle(Setting::CloseWhenEmpty);
    app.open_path(&dir.join("Cargo.toml"));
    app.run_action(crate::keymap::Action::CloseTab);
    let macos = cfg!(target_os = "macos");
    assert_eq!(app.window.hidden, macos);
    assert_eq!(app.closing.quit_requested, !macos);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 打开「双击关闭标签页」后，双击标签将其关闭；两次按下之间该位置换成了另一个标签、按着修饰键
/// 双击时都不关闭。
#[test]
fn double_clicking_a_tab_closes_it_once_enabled() {
    let dir = sample_folder("tabs-double-click-close");
    let mut app = app_with(&dir, false);
    for name in ["src/main.rs", "short.rs", "a.txt"] {
        app.open_path(&dir.join(name));
    }
    app.settings_toggle(Setting::CloseTabOnDoubleClick);
    paint(&mut app);
    let at = tab_point(&app, 1);

    click(&mut app, at);
    app.editor.move_document(1, 2);
    paint(&mut app);
    click(&mut app, at);
    assert_eq!(names(&app), ["main.rs", "a.txt", "short.rs"]);

    app.pointer.last_click = None;
    app.pointer.modifiers = command_modifiers();
    click(&mut app, at);
    click(&mut app, at);
    assert_eq!(names(&app).len(), 3);

    app.pointer.last_click = None;
    app.pointer.modifiers = Default::default();
    click(&mut app, at);
    click(&mut app, at);
    assert_eq!(names(&app), ["main.rs", "short.rs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 三段切换的界面测试：分栏时左侧仍可编辑、右侧随文字重画；文本解析失败时仍显示上一张图
/// 并在下方写出原因；只看预览时只读；⇧⌘V 从分栏直接切到只看预览。
#[test]
fn svg_split_preview_follows_the_text() {
    use winc_editor::PreviewMode;

    let dir = sample_folder("svg-split");
    let path = dir.join("box.svg");
    let svg =
        |w: u32| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="10"/>"#);
    std::fs::write(&path, svg(20)).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    let [_, split, preview] = crate::layout::preview_segments(app.layout.preview);

    crate::app::snapshot::click(&mut app, (split.x + 4.0, split.y + 4.0));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.preview_mode(), PreviewMode::Split);
    assert!(doc.shows_text() && !doc.readonly);
    let pane = app.layout.split;
    assert!(pane.w > 0.0 && app.layout.text.right() <= pane.x);
    app.wait_for_split();
    assert_eq!(app.preview.split.picture.as_ref().unwrap().width, 20);

    // 改文字：右边跟着重画。
    app.run_action(crate::keymap::Action::SelectAll);
    app.run(winc_editor::Command::Insert(svg(30)));
    app.wait_for_split();
    assert_eq!(app.preview.split.picture.as_ref().unwrap().width, 30);
    // 写到一半：还是上一张，另外记下原因。
    app.run(winc_editor::Command::Insert("<".into()));
    app.wait_for_split();
    assert_eq!(app.preview.split.picture.as_ref().unwrap().width, 30);
    assert!(app.preview.split.error.is_some());
    paint(&mut app);

    crate::app::snapshot::click(&mut app, (preview.x + 4.0, preview.y + 4.0));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.preview_mode(), PreviewMode::Preview);
    assert!(doc.readonly);
    assert_eq!(app.layout.split.w, 0.0);

    app.set_preview_mode(PreviewMode::Split);
    app.run_action(crate::keymap::Action::TogglePreview);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
    app.run_action(crate::keymap::Action::TogglePreview);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.preview_mode(), PreviewMode::Source);
    assert!(!doc.readonly);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 分栏和预览之间来回切，文字没改时直接用对方已经解析好的图，不再解析一遍。
#[test]
fn switching_between_split_and_preview_reuses_the_parsed_svg() {
    use std::sync::Arc;
    use winc_editor::{PictureState, PreviewMode};

    let dir = sample_folder("svg-split-reuse");
    let path = dir.join("box.svg");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"/>"#;
    std::fs::write(&path, svg).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);

    app.set_preview_mode(PreviewMode::Split);
    app.wait_for_split();
    let parsed = Arc::clone(app.preview.split.picture.as_ref().unwrap());

    // 分栏 → 预览：马上就有图，是同一张。
    app.set_preview_mode(PreviewMode::Preview);
    let doc = app.editor.active().unwrap();
    assert!(matches!(&doc.picture, Some(PictureState::Ready(p)) if Arc::ptr_eq(p, &parsed)));

    // 换一张已解析好的预览图再切回分栏：右侧直接复用它，不在后台重新解析。
    let fresh = Arc::new(winc_preview::svg::load(svg, None, None).unwrap());
    app.editor.active_mut().unwrap().picture = Some(PictureState::Ready(Arc::clone(&fresh)));
    app.preview.split = crate::app::preview::images::SplitPreview::default();
    app.set_preview_mode(PreviewMode::Split);
    app.advance_images();
    assert!(Arc::ptr_eq(
        app.preview.split.picture.as_ref().unwrap(),
        &fresh
    ));
    assert!(!app.preview.split.is_pending());

    // 文字改动后切到预览：按新文字重新解析。
    app.run(winc_editor::Command::Insert(" ".into()));
    app.set_preview_mode(PreviewMode::Preview);
    let doc = app.editor.active().unwrap();
    assert!(matches!(doc.picture, Some(PictureState::Loading)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn command_and_shift_clicks_select_tabs_to_close_together() {
    use winit::keyboard::ModifiersState;

    use crate::app::input::context_menu::MenuCommand;

    let dir = search_folder("tabs-multi-select");
    let mut app = app_with(&dir, false);
    for name in [
        "src/main.rs",
        "src/config.rs",
        "Cargo.toml",
        "a.txt",
        "short.rs",
    ] {
        app.open_path(&dir.join(name));
    }
    paint(&mut app);
    let click_tab = |app: &mut App, index: usize, modifiers: ModifiersState| {
        app.pointer.modifiers = modifiers;
        let at = tab_point(app, index);
        click(app, at);
        app.pointer.modifiers = ModifiersState::empty();
        paint(app);
    };
    let selected = |app: &App| -> Vec<String> {
        let ids = app.tab_selection();
        app.editor
            .documents
            .iter()
            .filter(|d| ids.contains(&d.id))
            .map(|d| d.name().into_owned())
            .collect()
    };

    // ⌘ 单击加选并切到它；再 ⌘ 单击当前的那个把它移出，切到选区里剩下的。
    click_tab(&mut app, 0, ModifiersState::empty());
    click_tab(&mut app, 2, command_modifiers());
    assert_eq!(selected(&app), ["main.rs", "Cargo.toml"]);
    assert_eq!(app.editor.active().unwrap().name(), "Cargo.toml");
    click_tab(&mut app, 3, command_modifiers());
    click_tab(&mut app, 3, command_modifiers());
    assert_eq!(selected(&app), ["main.rs", "Cargo.toml"]);
    assert_eq!(app.editor.active().unwrap().name(), "Cargo.toml");

    // ⇧ 单击从上一次单击的标签选到这一个。
    click_tab(&mut app, 1, ModifiersState::SHIFT);
    assert_eq!(selected(&app), ["config.rs", "Cargo.toml", "a.txt"]);
    assert_eq!(app.editor.active().unwrap().name(), "config.rs");

    // 右键点在选区里的标签上，「关闭」一起关掉。
    let at = tab_point(&app, 2);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::Close);
    assert_eq!(names(&app), ["main.rs", "short.rs"]);
    assert!(!app.tabs_multi_selected());

    // 普通单击回到只选一个；通过其他方式切换标签后也不再算多选。
    click_tab(&mut app, 0, ModifiersState::empty());
    click_tab(&mut app, 1, command_modifiers());
    assert!(app.tabs_multi_selected());
    click_tab(&mut app, 0, ModifiersState::empty());
    assert_eq!(selected(&app), ["main.rs"]);
    click_tab(&mut app, 1, command_modifiers());
    app.open_path(&dir.join("Dockerfile"));
    assert_eq!(selected(&app), ["Dockerfile"]);

    // 「关闭其他」留下选中的各个标签。
    click_tab(&mut app, 0, ModifiersState::empty());
    click_tab(&mut app, 2, command_modifiers());
    let at = tab_point(&app, 2);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::CloseOthers);
    assert_eq!(names(&app), ["main.rs", "Dockerfile"]);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn emptied_drafts_close_without_a_save_prompt() {
    use crate::keymap::Action;

    for action in [
        Action::CloseTab,
        Action::CloseAllTabs,
        Action::CloseWindow,
        Action::Quit,
    ] {
        let mut app = blank_app(false);
        app.config.hot_exit = Some(false);
        app.new_file();
        app.run(Command::Insert("草稿".into()));
        assert!(app.editor.active().unwrap().is_dirty());
        app.run(Command::SelectAll);
        app.run(Command::Backspace { word: false });
        assert!(!app.editor.active().unwrap().is_dirty());
        assert!(app.run_action(action));
        assert!(app.closing.prompt.is_none(), "{action:?}");
        assert!(app.editor.documents.is_empty() || app.closing.quit_requested);
    }
}

/// 开启 `editor.newFileOnDoubleClick` 后，双击标签区的空白处新建未命名文件（#894）；默认关闭时
/// 不新建，双击照旧交给标题栏；双击标签区以外的顶栏（侧栏上方）不新建。
#[test]
fn double_clicking_the_empty_tab_area_opens_an_untitled_file() {
    let dir = sample_folder("tabs-double-click-new");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let double_click = |app: &mut App, (x, y): (f32, f32)| {
        for _ in 0..2 {
            app.on_mouse_move(x, y);
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
        }
    };
    let tabs = app.layout.tabs;
    let blank = (tabs.right() - 8.0, tabs.y + tabs.h / 2.0);
    assert!(blank.0 > app.tabs.new_tab.right() && app.tab_at(blank.0, blank.1).is_none());
    double_click(&mut app, blank);
    assert_eq!(app.editor.documents.len(), 1);
    app.settings_toggle(Setting::NewFileOnDoubleClick);
    double_click(&mut app, blank);
    assert_eq!(app.editor.documents.len(), 2);
    assert!(app.editor.active().unwrap().path.is_none());

    let sidebar = app.layout.tree;
    double_click(
        &mut app,
        (sidebar.x + sidebar.w / 2.0, tabs.y + tabs.h / 2.0),
    );
    assert_eq!(app.editor.documents.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 开启「关闭标签页时放弃修改」后关闭标签不询问、不写盘，退出仍然询问。
#[test]
fn closing_a_tab_discards_edits_only_when_enabled() {
    let dir = sample_folder("close-discard");
    let file = dir.join("a.txt");
    std::fs::write(&file, "a\n").unwrap();
    let mut app = app_with(&file, false);
    app.config.close_without_saving = Some(true);
    app.config.hot_exit = Some(false);
    app.run(winc_editor::Command::Insert("x".into()));
    app.close_tab(app.editor.active.unwrap());
    assert!(app.closing.prompt.is_none() && app.editor.documents.is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\n");

    app.open_path(&file);
    app.run(winc_editor::Command::Insert("x".into()));
    app.request_close(crate::app::lifecycle::closing::CloseRequest::Quit);
    assert!(app.closing.prompt.is_some() && !app.closing.quit_requested);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 关闭最近记录后打开目录和文件不进入最近列表，上次的目录仍然记下。
#[test]
fn recent_items_are_not_recorded_when_disabled() {
    let dir = sample_folder("recent-off");
    let mut app = blank_app(false);
    app.config.record_recent_folders = Some(false);
    app.config.record_recent_files = Some(false);
    app.open_path(&dir);
    app.note_opened_file(&dir.join("short.rs"));
    assert!(app.state.recent.is_empty() && app.state.recent_files.is_empty());
    assert_eq!(app.state.last.as_deref(), Some(dir.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：标签放不下时窗口变窄，当前标签仍在可见范围内，不被右端让出空间的按钮挤出去。
#[test]
fn narrowing_the_window_keeps_the_active_tab_in_view() {
    let dir = sample_folder("tab-narrow");
    let files: Vec<PathBuf> = (0..14)
        .map(|i| dir.join(format!("a_fairly_long_file_name_{i}.txt")))
        .collect();
    for file in &files {
        std::fs::write(file, "x\n").unwrap();
    }
    let mut app = app_with(&files[0], false);
    for file in &files[1..] {
        app.open_path(file);
    }
    paint(&mut app);
    let in_view = |app: &App| {
        let active = app.editor.active.unwrap();
        let hit = app.hits.tabs.iter().find(|h| h.index == active);
        hit.is_some_and(|h| h.tab.x >= app.tabs.view.x && h.tab.right() <= app.tabs.view.right())
    };
    assert!(in_view(&app));

    app.frame.renderer = Some(offscreen(&app, (700.0, 820.0), SCALE));
    paint(&mut app);
    assert!(in_view(&app));
    let _ = std::fs::remove_dir_all(&dir);
}
