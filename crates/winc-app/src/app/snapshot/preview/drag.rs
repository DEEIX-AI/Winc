//! Markdown 预览中拖动块的测试：悬停显示把手、拖动改顺序、松手后沿用原文。

use super::*;
use crate::app::Drag;
use crate::app::preview::markdown::drag::{Boundary, Element};

/// 打开拖动测试文档，并显式打开默认关闭的拖动开关。
fn drag_doc(name: &str, text: &str) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    app.config.markdown_drag = Some(true);
    settle(&mut app);
    (app, dir)
}

/// 拖动动画每次更新推进的时长（等于 60 Hz 下一帧的间隔）：让位偏移每次更新走完剩余距离的
/// 约 35%，结果不随运行测试的机器变化。
const FRAME: std::time::Duration = std::time::Duration::from_micros(16_667);

/// 按 [`FRAME`] 逐帧绘制，直到兄弟单元的让位到位。
fn settle_shift(app: &mut App) {
    app.preview.markdown.frozen = Some(FRAME);
    for _ in 0..120 {
        paint(app);
        let session = app.preview.markdown.drag.session.as_ref();
        if !session.is_some_and(|drag| drag.animating()) {
            break;
        }
    }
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

/// 只点一下把手：按住期间不建立拖动会话，也不显示插入按钮或高亮；松开后不改动文档，
/// 也不选中文字。
#[test]
fn clicking_the_handle_alone_does_not_edit_or_select() {
    let (mut app, dir) = drag_doc("md-block-click", "甲\n\n乙\n\n丙\n");
    let revision = app.editor.active().unwrap().revision;
    hover_block(&mut app, 0);
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    assert!(app.preview.markdown.drag.press.is_some());
    assert!(app.preview.markdown.drag.session.is_none());
    assert!(app.preview.markdown.drag.drop_card.is_none());
    assert!(app.preview.markdown.drag.gutter.is_none());
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert!(app.preview.markdown.drag.press.is_none());
    assert!(app.preview.markdown.drag.session.is_none());
    assert_eq!(app.pointer.drag, Drag::None);
    assert_eq!(app.editor.active().unwrap().revision, revision);
    assert_eq!(doc_text(&app), "甲\n\n乙\n\n丙\n");
    assert!(app.editor.active().unwrap().selection.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 按住把手期间文档被修改：越过阈值时核对按下时的文档版本，放弃本次拖动。
#[test]
fn editing_while_pressed_cancels_the_press() {
    let (mut app, dir) = drag_doc("md-block-press-edit", "甲\n\n乙\n");
    let (hx, hy) = hover_block(&mut app, 0);
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    assert!(app.preview.markdown.drag.press.is_some());
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(0);
    app.run(winc_editor::Command::Insert("丁".into()));
    app.on_mouse_move(hx, hy + 5.0);
    assert!(app.preview.markdown.drag.press.is_none());
    assert!(app.preview.markdown.drag.session.is_none());
    assert_eq!(app.pointer.drag, Drag::None);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "丁甲\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_the_last_block_up_adds_the_separator() {
    let (mut app, dir) = drag_doc("md-block-drag-up", "甲\n\n乙\n\n丙\n");
    let (hx, _) = hover_block(&mut app, 2);
    app.on_mouse_down(MouseButton::Left);
    // 移到第一块的上半部分之前。
    let top = app.preview.markdown.block_top(0).unwrap();
    app.on_mouse_move(hx, top - 6.0);
    settle_shift(&mut app);
    let drag = app.preview.markdown.drag.session.as_ref().unwrap();
    assert_eq!(drag.target, Boundary::Block(0));
    // 向上拖动时插入位置框从目标块原来的上边缘开始，高度等于拖动的块。
    assert_eq!(drag.slot(), (drag.boundary, drag.height));
    assert_eq!(doc_text(&app), "甲\n\n乙\n\n丙\n");
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "丙\n\n甲\n\n乙\n");
    assert_eq!(app.pointer.drag, Drag::None);
    assert!(app.preview.markdown.drag.session.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_a_block_between_two_blocks_inserts_it_there() {
    let (mut app, dir) = drag_doc("md-block-drag-middle", "甲\n\n乙\n\n丙\n");
    let (hx, _) = hover_block(&mut app, 0);
    app.on_mouse_down(MouseButton::Left);
    let top = app.preview.markdown.block_top(2).unwrap();
    app.on_mouse_move(hx, top - 4.0);
    settle_shift(&mut app);
    let drag = app.preview.markdown.drag.session.as_ref().unwrap();
    assert_eq!(drag.target, Boundary::Block(2));
    // 向下拖动时插入位置框的下方留出块间空隙，到丙原来的上边缘为止。
    let gap = drag.step - drag.height;
    assert_eq!(
        drag.slot(),
        (drag.boundary - gap - drag.height, drag.height)
    );
    // 拖动中插入位置框在乙与丙之间，原文不变。
    shoot_if_asked(&mut app, "md-block-drag");
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "乙\n\n甲\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);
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
fn a_list_does_not_swallow_the_blank_line_after_it() {
    for (name, text, expected) in [
        (
            "md-list-after",
            "- 甲\n- 乙\n\n后文\n",
            "- 乙\n- 甲\n\n后文\n",
        ),
        (
            "md-list-after-ordered",
            "1. 甲\n2. 乙\n\n后文\n",
            "1. 乙\n2. 甲\n\n后文\n",
        ),
    ] {
        let (mut app, dir) = drag_doc(name, text);
        let (hx, _) = hover_element(&mut app, Element::Item { block: 0, item: 0 });
        app.on_mouse_down(MouseButton::Left);
        let (_, last_y) = element_handle(&app, Element::Item { block: 0, item: 1 });
        app.on_mouse_move(hx, last_y + 16.0);
        app.on_mouse_up(MouseButton::Left);
        settle(&mut app);
        assert_eq!(doc_text(&app), expected);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_downward_block_move_keeps_the_caret_with_the_block() {
    let (mut app, dir) = drag_doc("md-caret-down", "甲\n\n乙\n\n丙\n");
    app.editor.active_mut().unwrap().selection = winc_core::Selection::new(1, 1);
    let (hx, _) = hover_block(&mut app, 0);
    app.on_mouse_down(MouseButton::Left);
    let area = app.preview.markdown.area;
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let bottom = area.y - app.preview.markdown.scroll() + laid.pad + laid.height + 8.0;
    app.on_mouse_move(hx, bottom.min(area.bottom() - 4.0));
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    let text = doc_text(&app);
    assert_eq!(text, "乙\n\n丙\n\n甲\n");
    let caret = app.editor.active().unwrap().selection.head;
    let before: String = text.chars().take(caret).collect();
    assert!(before.ends_with('甲'), "caret {caret} in {text:?}");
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

#[test]
fn a_nested_list_item_moves_with_its_children() {
    let (mut app, dir) = drag_doc("md-list-nested", "- 甲\n  - 甲一\n  - 甲二\n- 乙\n");
    let (hx, _) = hover_element(&mut app, Element::Item { block: 0, item: 0 });
    app.on_mouse_down(MouseButton::Left);
    let (_, last_y) = element_handle(&app, Element::Item { block: 0, item: 1 });
    app.on_mouse_move(hx, last_y + 16.0);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "- 乙\n- 甲\n  - 甲一\n  - 甲二\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_list_item_can_move_to_the_end_and_undo() {
    let (mut app, dir) = drag_doc("md-list-item-end", "- 甲\n- 乙\n- 丙\n");
    let (hx, _) = hover_element(&mut app, Element::Item { block: 0, item: 0 });
    assert_eq!(
        app.preview.markdown.drag.hover,
        Some(Element::Item { block: 0, item: 0 })
    );
    app.on_mouse_down(MouseButton::Left);
    // 移到第三项上：向下拖越过该项的上边界，插到该项之后；再往下拖到末尾，目标不变。
    let (_, last_y) = element_handle(&app, Element::Item { block: 0, item: 2 });
    app.on_mouse_move(hx, last_y - 2.0);
    assert_eq!(
        app.preview.markdown.drag.session.as_ref().unwrap().target,
        Boundary::Item(3)
    );
    app.on_mouse_move(hx, last_y + 16.0);
    assert_eq!(
        app.preview.markdown.drag.session.as_ref().unwrap().target,
        Boundary::Item(3)
    );
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "- 乙\n- 丙\n- 甲\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "- 甲\n- 乙\n- 丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ordered_list_items_move_and_are_renumbered() {
    let (mut app, dir) = drag_doc("md-list-ordered", "1. 甲\n2. 乙\n3. 丙\n");
    let (hx, _) = hover_element(&mut app, Element::Item { block: 0, item: 0 });
    app.on_mouse_down(MouseButton::Left);
    let (_, last_y) = element_handle(&app, Element::Item { block: 0, item: 2 });
    app.on_mouse_move(hx, last_y + 16.0);
    assert_eq!(
        app.preview.markdown.drag.session.as_ref().unwrap().target,
        Boundary::Item(3)
    );
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 乙\n2. 丙\n3. 甲\n");
    // 整个列表一次替换，撤销一次应恢复原顺序和原编号。
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 甲\n2. 乙\n3. 丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ordered_lists_keep_their_start_and_delimiter() {
    let (mut app, dir) = drag_doc("md-list-ordered-start", "5) 甲\n6) 乙\n7) 丙\n");
    let (hx, _) = hover_element(&mut app, Element::Item { block: 0, item: 0 });
    app.on_mouse_down(MouseButton::Left);
    let (_, last_y) = element_handle(&app, Element::Item { block: 0, item: 2 });
    app.on_mouse_move(hx, last_y + 16.0);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "5) 乙\n6) 丙\n7) 甲\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ordered_task_items_keep_their_checkboxes() {
    let (mut app, dir) = drag_doc("md-list-ordered-tasks", "1. [ ] 甲\n2. [x] 乙\n3. [ ] 丙\n");
    let (hx, _) = hover_element(&mut app, Element::Item { block: 0, item: 0 });
    app.on_mouse_down(MouseButton::Left);
    let (_, last_y) = element_handle(&app, Element::Item { block: 0, item: 2 });
    app.on_mouse_move(hx, last_y + 16.0);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. [x] 乙\n2. [ ] 丙\n3. [ ] 甲\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_an_ordered_item_across_marker_widths() {
    let text = "1. 甲\n   续甲\n10. 乙\n    续乙\n11. 丙\n    续丙\n";
    let (mut app, dir) = drag_doc("md-list-ordered-widths", text);
    let (hx, _) = hover_element(&mut app, Element::Item { block: 0, item: 0 });
    app.on_mouse_down(MouseButton::Left);
    let (_, last_y) = element_handle(&app, Element::Item { block: 0, item: 2 });
    app.on_mouse_move(hx, last_y + 20.0);
    assert_eq!(
        app.preview.markdown.drag.session.as_ref().unwrap().target,
        Boundary::Item(3)
    );
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "1. 乙\n   续乙\n2. 丙\n   续丙\n3. 甲\n   续甲\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn task_list_items_move_with_their_checkboxes() {
    let (mut app, dir) = drag_doc("md-list-tasks", "- [ ] 甲\n- [x] 乙\n- [ ] 丙\n");
    let (hx, _) = hover_element(&mut app, Element::Item { block: 0, item: 0 });
    app.on_mouse_down(MouseButton::Left);
    let (_, last_y) = element_handle(&app, Element::Item { block: 0, item: 2 });
    app.on_mouse_move(hx, last_y + 16.0);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "- [x] 乙\n- [ ] 丙\n- [ ] 甲\n");
    let _ = std::fs::remove_dir_all(&dir);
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

/// 拖动中松开另一个键取消拖动，之后松开左键不改动文档。
#[test]
fn releasing_another_button_cancels_the_block_drag() {
    let (mut app, dir) = drag_doc("md-drag-other-button", "甲\n\n乙\n\n丙\n");
    drag_first_over_third(&mut app);
    app.on_mouse_up(MouseButton::Right);
    assert!(app.preview.markdown.drag.session.is_none());
    assert_eq!(app.pointer.drag, Drag::None);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);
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
