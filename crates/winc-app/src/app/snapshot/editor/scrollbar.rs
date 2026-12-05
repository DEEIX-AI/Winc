//! 缩略图的测试：各窗格的行位图跨帧复用、字体更新后重绘，点击定位和滑块拖动。

use super::*;

#[test]
fn split_minimaps_reuse_rows_when_either_pane_scrolls() {
    let dir = sample_folder("minimap-split");
    let left = dir.join("left.txt");
    let small = dir.join("small.rs");
    std::fs::write(&left, "left pane\n".repeat(2000)).unwrap();
    std::fs::write(&small, "fn right() {}\n".repeat(2000)).unwrap();
    let mut app = app_with(&left, false);
    app.config.word_wrap = Some(false);
    app.settings_toggle(Setting::Minimap);
    app.run_action(crate::keymap::Action::SplitDown);
    app.open_path(&small);
    paint(&mut app);

    let [top, bottom] = app.editor.panes.tree.panes()[..] else {
        panic!("应存在两个窗格");
    };
    let prepared = |app: &App, pane| app.caches.minimap.borrow().prepared_rows(pane).unwrap();
    let (top_rows, bottom_rows) = (prepared(&app, top), prepared(&app, bottom));
    assert!(top_rows > 100 && bottom_rows > 100);

    app.editor.active_mut().unwrap().scroll_line += 4.0;
    paint(&mut app);
    assert_eq!(prepared(&app, top), top_rows);
    assert!((bottom_rows + 1..=bottom_rows + 5).contains(&prepared(&app, bottom)));
    let bottom_rows = prepared(&app, bottom);

    app.focus_pane(top);
    app.editor.active_mut().unwrap().scroll_line += 4.0;
    paint(&mut app);
    assert!((top_rows + 1..=top_rows + 5).contains(&prepared(&app, top)));
    assert_eq!(prepared(&app, bottom), bottom_rows);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn minimap_rebuilds_rows_when_another_window_updates_shared_fonts() {
    let dir = sample_folder("minimap-shared-fonts");
    let path = dir.join("han.txt");
    std::fs::write(&path, "汉字と漢字\n".repeat(1500)).unwrap();
    let mut receiver = app_with(&path, false);
    let mut sender = app_with(&path, false);
    let mut fonts = crate::app::font_set(&receiver.config);
    let shared = cpui_render::FontSystem::new(&fonts).unwrap();
    for app in [&mut receiver, &mut sender] {
        app.frame.fonts = shared.clone();
        app.frame.renderer = Some(offscreen(app, SIZE, SCALE));
    }
    receiver.config.word_wrap = Some(false);
    receiver.settings_toggle(Setting::Minimap);
    let pane = receiver.editor.panes.focused;
    let prepared = |app: &App| app.caches.minimap.borrow().prepared_rows(pane).unwrap();
    paint(&mut receiver);
    receiver.editor.active_mut().unwrap().scroll_line += 4.0;
    paint(&mut receiver);
    let before = prepared(&receiver);

    fonts.cjk_language = Some("ja".into());
    sender
        .frame
        .renderer
        .as_mut()
        .unwrap()
        .set_fonts(&fonts)
        .unwrap();
    paint(&mut receiver);
    let after = prepared(&receiver);
    assert!(
        after > 100 && after < before,
        "应丢弃旧字形和位图，并重绘可见行"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 编辑一行后只重画这一行；自动换行时重画这一行的各段。
#[test]
fn minimap_reuses_rows_after_editing_one_line() {
    let dir = sample_folder("minimap-edit");
    let path = dir.join("edit.rs");
    let line = format!("fn paint() {{ {} }}\n", "let value = 1; ".repeat(30));
    std::fs::write(&path, line.repeat(1500)).unwrap();
    for wrap in [false, true] {
        let mut app = app_with(&path, false);
        app.config.word_wrap = Some(wrap);
        app.settings_toggle(Setting::Minimap);
        paint(&mut app);

        let pane = app.editor.panes.focused;
        let prepared = |app: &App| app.caches.minimap.borrow().prepared_rows(pane).unwrap();
        let before = prepared(&app);
        assert!(before > 100, "{wrap}");
        app.run(Command::Insert("pub ".into()));
        paint(&mut app);
        let parts = app.editor.active().unwrap().rows_of(0);
        assert!(!wrap || parts > 1);
        assert_eq!(prepared(&app), before + parts, "{wrap}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn minimap_prepares_tokens_for_clipped_rows_outside_the_editor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.js");
    let line = format!("const value = 1; // {}\n", "x".repeat(2048));
    let text = line.repeat(winc_editor::LARGE_FILE as usize / line.len() + 1);
    winc_backend::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.config.word_wrap = Some(false);
    app.settings_toggle(Setting::Minimap);
    paint(&mut app);

    let doc = app.editor.active().unwrap();
    assert!(doc.is_large());
    let (first, _, _) = app.minimap_view();
    let row = first + app.layout.minimap_visible_rows() - 1;
    let mut tokens = Vec::new();
    assert!(doc.known_highlight_tokens(row, &mut tokens), "{row}");
    assert!(
        tokens
            .iter()
            .any(|token| token.kind == winc_syntax::TokenKind::Keyword)
    );
}

/// 点在滑块外时，把点击之前缩略图上指针下的那一行居中；指针不动时不再跳动，之后从新的滚动
/// 位置接着拖动。按在滑块上只开始拖动，按在文档末尾之后的空白处不滚动。
#[test]
fn minimap_click_reveals_the_row_that_was_under_the_pointer() {
    let dir = sample_folder("minimap-press");
    let scroll = |app: &App| app.editor.active().unwrap().scroll_line;
    // 远长于缩略图（缩略图只显示滚动位置附近的一段）和短于缩略图的文档。
    for (name, lines, start) in [("long.rs", 20_000, 4200.0), ("short.rs", 150, 0.0)] {
        let text: String = (0..lines)
            .map(|i| format!("let row_{i} = {i};\n"))
            .collect();
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        let mut app = app_with(&file, true);
        // 非整数的缩放比例下，行高对齐到整物理像素，不再是 `MINIMAP_ROW`。
        app.frame.renderer = Some(offscreen(&app, SIZE, 1.25));
        app.settings_toggle(Setting::Minimap);
        app.editor.active_mut().unwrap().scroll_line = start;
        paint(&mut app);
        let (map, row) = (app.layout.minimap, app.layout.minimap_row_height);
        let x = map.x + 8.0;

        let (first, slider, _) = app.minimap_view();
        // 滑块下方第 20 行。
        let offset = ((slider.bottom() - map.y) / row) as usize + 20;
        let y = map.y + (offset as f32 + 0.5) * row;
        assert!(y < map.bottom(), "{name}");
        let centered = (first + offset) as f64 + 0.5 - app.visible_lines() as f64 / 2.0;
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        let pressed = scroll(&app);
        assert_eq!(
            pressed,
            centered.clamp(0.0, app.max_scroll_line()),
            "{name}"
        );
        app.on_mouse_move(x, y);
        assert_eq!(scroll(&app), pressed, "{name}");
        app.on_mouse_move(x, y - row);
        assert!(scroll(&app) < pressed, "{name}");
        app.on_mouse_up(MouseButton::Left);

        let before = scroll(&app);
        let (_, slider, _) = app.minimap_view();
        app.on_mouse_move(x, slider.y + slider.h / 2.0);
        app.on_mouse_down(MouseButton::Left);
        assert_eq!(scroll(&app), before, "{name}");
        app.on_mouse_up(MouseButton::Left);

        if name == "short.rs" {
            let blank = map.y + (app.row_count() as f32 + 0.5) * row;
            assert!(blank < map.bottom());
            app.on_mouse_move(x, blank);
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
            assert_eq!(scroll(&app), before);
        }
    }
}
