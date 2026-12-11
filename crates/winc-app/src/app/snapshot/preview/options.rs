//! Markdown 预览的显示选项：正文宽度、钉住标题列表、可编辑预览的原文行号和代码块的行号。

use winc_editor::PreviewMode;

use super::*;

/// 能否预览取决于文档当前的语言：未保存的新文件和扩展名不符的文件在状态栏中选择语言后可以预览；
/// 预览中换成不可预览的语言时回到源代码。
#[test]
fn the_preview_follows_the_chosen_language() {
    use winc_editor::PreviewKind;
    let language = |id: &str| winc_syntax::find(id).unwrap();
    let dir = sample_folder("preview-by-language");
    let mut app = app_with(&dir.join("short.rs"), false);
    let kind = |app: &App| app.editor.active().unwrap().preview_kind();
    let mode = |app: &App| app.editor.active().unwrap().preview_mode();

    // 新建的文件没有路径，语言为纯文本，不能预览；选择 Markdown 后可以预览并完成排版。
    app.new_file();
    assert!(app.editor.active().unwrap().path.is_none());
    assert_eq!(kind(&app), None);
    app.use_language(language("markdown"));
    assert_eq!(kind(&app), Some(PreviewKind::Markdown));
    app.run(Command::Insert(
        "# 标题\n\n正文 ![图](a.png)\n\n## 小节\n".into(),
    ));
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);
    let text = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(text.contains("标题") && text.contains("小节"), "{text}");

    // 预览中换成不可预览的语言：回到源代码，文字正常显示。
    app.use_language(winc_syntax::detect("plain.unknown"));
    settle(&mut app);
    assert_eq!((kind(&app), mode(&app)), (None, PreviewMode::Source));
    assert!(app.editor.active().unwrap().shows_text());

    // 分栏时换成另一种可预览的语言：先回到源代码，之后按新语言预览。
    app.use_language(language("markdown"));
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    app.use_language(language("csv"));
    assert_eq!(
        (kind(&app), mode(&app)),
        (Some(PreviewKind::Table), PreviewMode::Source)
    );
    app.use_language(language("svg"));
    assert_eq!(kind(&app), Some(PreviewKind::Svg));

    // 已保存的文件同理：`.txt` 选择 Markdown 后可以预览，`.md` 默认可以预览。
    app.open_path(&dir.join("a.txt"));
    assert_eq!(kind(&app), None);
    app.use_language(language("markdown"));
    assert_eq!(kind(&app), Some(PreviewKind::Markdown));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 按住修饰键在 Markdown 预览上滚动滚轮缩放预览的字号；`editor.wheelZoom` 关闭后只滚动。
#[test]
fn the_wheel_zooms_the_markdown_preview_unless_turned_off() {
    use winit::event::{MouseScrollDelta, TouchPhase};
    use winit::keyboard::ModifiersState;
    let dir = sample_folder("preview-wheel-zoom");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.use_language(winc_syntax::find("markdown").unwrap());
    app.run(Command::Insert("# 标题\n\n正文\n".into()));
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let area = app.preview.markdown.area;
    app.on_mouse_move(area.x + area.w / 2.0, area.y + 40.0);
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    let zoom = |app: &mut App| {
        let up = MouseScrollDelta::LineDelta(0.0, 1.0);
        app.on_wheel_event(up, TouchPhase::Moved);
        crate::app::preview::markdown::laid::body_size(app)
    };
    let before = crate::app::preview::markdown::laid::body_size(&app);
    assert!(zoom(&mut app) > before);

    app.config.wheel_zoom = Some(false);
    let zoomed = crate::app::preview::markdown::laid::body_size(&app);
    assert_eq!(zoom(&mut app), zoomed);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 在 Markdown 预览上双指捏合调整预览的字号，放大的捏合放大字号。
#[test]
fn pinching_zooms_the_markdown_preview() {
    let dir = sample_folder("preview-pinch-zoom");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.use_language(winc_syntax::find("markdown").unwrap());
    app.run(Command::Insert("# 标题\n\n正文\n".into()));
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let area = app.preview.markdown.area;
    app.on_mouse_move(area.x + area.w / 2.0, area.y + 40.0);
    let before = crate::app::preview::markdown::laid::body_size(&app);
    app.pinch(0.04);
    assert_eq!(
        crate::app::preview::markdown::laid::body_size(&app),
        before,
        "不足一档不调整"
    );
    app.pinch(0.08);
    assert!(crate::app::preview::markdown::laid::body_size(&app) > before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 点代码块的复制按钮后，按钮在原处换成「已复制」，鼠标移开仍在，到时收起。
#[test]
fn copying_a_code_block_is_confirmed_in_place() {
    let dir = sample_folder("preview-copied-pill");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.use_language(winc_syntax::find("markdown").unwrap());
    app.run(Command::Insert(
        "# 标题\n\n```rust\nfn main() {}\n```\n".into(),
    ));
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let code = |app: &mut App| {
        paint(app);
        app.hits.markdown_codes[0]
    };
    let block = code(&mut app);
    app.on_mouse_move(block.x + block.w / 2.0, block.y + block.h / 2.0);
    paint(&mut app);
    let button = crate::view::preview::markdown::copy_button(block);
    click(&mut app, (button.x + 4.0, button.y + 4.0));
    assert!(app.preview.markdown.copied.is_some());
    assert!(app.status.message.is_none(), "不再占用状态栏");

    // 鼠标移出代码块后提示仍在，到时收起。
    app.on_mouse_move(block.x - 2.0, block.bottom() + 40.0);
    paint(&mut app);
    assert!(app.preview.markdown.copied.is_some());
    let until = app.preview.markdown.copied.as_ref().unwrap().1;
    assert_eq!(app.markdown_copied_tick(until), None);
    assert!(app.preview.markdown.copied.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 只看 Markdown 预览时，状态栏的只读开关锁定预览里的编辑；换到源代码就解除。
#[test]
fn the_status_lock_freezes_the_markdown_preview() {
    let dir = sample_folder("preview-lock");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.use_language(winc_syntax::find("markdown").unwrap());
    app.run(Command::Insert("# 标题\n\n正文\n".into()));
    let lock_button = |app: &mut App| {
        paint(app);
        let found = app
            .hits
            .status
            .iter()
            .find(|(_, i)| *i == StatusItem::ReadOnly);
        found.map(|(rect, _)| (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
    };
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert!(app.markdown_live());

    let at = lock_button(&mut app).expect("只看预览时也有开关");
    click(&mut app, at);
    assert!(!app.markdown_live());
    let text = app.editor.active().unwrap().text_range(0, usize::MAX);
    app.run(Command::Insert("x".into()));
    assert_eq!(app.editor.active().unwrap().text_range(0, usize::MAX), text);

    click(&mut app, at);
    assert!(app.markdown_live());

    click(&mut app, at);
    app.set_preview_mode(PreviewMode::Source);
    assert!(app.editor.active().unwrap().readonly_reason().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
