//! Markdown 预览中拖动块的测试：悬停显示把手、拖动改顺序、松手后沿用原文。

use super::*;
use crate::app::Drag;
use crate::app::preview::markdown::drag::Element;

/// 打开拖动测试文档，并显式打开默认关闭的拖动开关。
fn drag_doc(name: &str, text: &str) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    app.config.markdown_drag = Some(true);
    settle(&mut app);
    (app, dir)
}

/// 返回第 `block` 块在屏幕上靠左的位置：纵向居中，横向在正文一栏内。
fn block_center(app: &App, block: usize) -> (f32, f32) {
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let area = app.preview.markdown.area;
    let top = area.y - app.preview.markdown.scroll() + laid.pad + laid.tops[block];
    let height = laid.blocks[block].block.height;
    (laid.left + 30.0, top + height / 2.0)
}

/// 返回单元把手中心（窗口坐标）。
fn element_handle(app: &App, element: Element) -> (f32, f32) {
    let rect = app
        .preview
        .markdown
        .handle_rect(app, element)
        .expect("应显示把手");
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 把鼠标移到单元的把手上并绘制，返回把手中心。
fn hover_element(app: &mut App, element: Element) -> (f32, f32) {
    let (hx, hy) = element_handle(app, element);
    app.on_mouse_move(hx, hy);
    paint(app);
    (hx, hy)
}

/// 把鼠标移到第 `block` 块上并绘制，再移到该块的把手上，返回把手中心。
fn hover_block(app: &mut App, block: usize) -> (f32, f32) {
    let (x, y) = block_center(app, block);
    app.on_mouse_move(x, y);
    paint(app);
    hover_element(app, Element::Block(block))
}

#[test]
fn dropping_with_a_stale_layout_does_not_rewrite_the_document() {
    let (mut app, dir) = drag_doc("md-drag-stale-layout", "甲\n\n乙\n\n丙\n");
    let (hx, _) = hover_block(&mut app, 0);
    app.on_mouse_down(MouseButton::Left);
    let top = app.preview.markdown.block_top(2).unwrap();
    app.on_mouse_move(hx, top - 4.0);
    // 模拟解析已经换了、排版还没跟上的窗口。
    app.preview.markdown.parse_serial = app.preview.markdown.parse_serial.wrapping_add(1);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dropping_one_of_two_identical_blocks_moves_that_block() {
    let run = |name: &str, text: &str| -> Vec<f32> {
        let (mut app, dir) = drag_doc(name, text);
        app.preview.markdown.frozen = Some(std::time::Duration::from_millis(1));
        let (hx, _) = hover_block(&mut app, 1);
        app.on_mouse_down(MouseButton::Left);
        let area = app.preview.markdown.area;
        let laid = app.preview.markdown.layout.as_ref().unwrap();
        let bottom = area.y - app.preview.markdown.scroll() + laid.pad + laid.height + 8.0;
        app.on_mouse_move(hx, bottom.min(area.bottom() - 4.0));
        app.on_mouse_up(MouseButton::Left);
        app.wait_for_markdown();
        paint(&mut app);
        let from = app
            .preview
            .markdown
            .motion
            .as_ref()
            .expect("重排后滑动")
            .from
            .clone();
        let _ = std::fs::remove_dir_all(&dir);
        from
    };
    // 第二块移到文末。相同的两块与不同的两块几何相同，拖动结束时的视觉偏移也应相同。
    let duplicate = run("md-block-duplicate", "相同\n\n相同\n\n乙\n");
    let distinct = run("md-block-distinct", "相同\n\n丙\n\n乙\n");
    assert_eq!(duplicate.len(), distinct.len());
    for (a, b) in duplicate.iter().zip(&distinct) {
        assert!((a - b).abs() < 0.5, "{duplicate:?} vs {distinct:?}");
    }
}

/// 按下第一块的把手并拖到第三块之前，返回把手的横坐标。
fn drag_first_over_third(app: &mut App) -> f32 {
    let (hx, _) = hover_block(app, 0);
    app.on_mouse_down(MouseButton::Left);
    let top = app.preview.markdown.block_top(2).unwrap();
    app.on_mouse_move(hx, top - 4.0);
    assert!(app.preview.markdown.drag.session.is_some());
    hx
}

#[test]
fn a_document_change_mid_drag_cancels_the_drag() {
    let (mut app, dir) = drag_doc("md-drag-doc-changed", "甲\n\n乙\n\n丙\n");
    drag_first_over_third(&mut app);
    // 拖动期间文档在别处被修改，例如在另一个窗格中输入。
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(0, 0);
    app.run(winc_editor::Command::Insert("丁".into()));
    paint(&mut app);
    assert!(app.preview.markdown.drag.session.is_none());
    assert_eq!(app.pointer.drag, Drag::None);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "丁甲\n\n乙\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}
