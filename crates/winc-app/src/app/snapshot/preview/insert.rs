//! Markdown 预览中块把手的插入按钮：点击在上方或下方插入新块并把光标放进去，一次撤销恢复；
//! 列表插入同级的新项，折叠的一节之后的标题上方不能插入，分栏中插入后焦点回到源码。

use super::*;
use crate::app::preview::markdown::drag::{Element, InsertSide, can_insert};

/// 打开测试文档并开启块把手。
fn insert_doc(name: &str, text: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("INSERT.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.config.markdown_drag = Some(true);
    app.pointer.cursor_inside = true;
    settle(&mut app);
    (app, dir)
}

/// 返回第 `block` 块在屏幕上的正文位置。
fn block_point(app: &App, block: usize) -> (f32, f32) {
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let area = app.preview.markdown.area;
    let top = area.y - app.preview.markdown.scroll() + laid.pad + laid.tops[block];
    let height = laid.blocks[block].block.height;
    (laid.left + 30.0, top + height / 2.0)
}

/// 返回单元拖动把手的中心（窗口坐标）。
fn handle_center(app: &App, element: Element) -> (f32, f32) {
    let rect = app
        .preview
        .markdown
        .handle_rect(app, element)
        .expect("应显示拖动把手");
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 返回单元上方或下方插入按钮的中心（窗口坐标）。
fn insert_center(app: &App, element: Element, side: InsertSide) -> (f32, f32) {
    let rect = app
        .preview
        .markdown
        .insert_rect(app, element, side)
        .expect("应有插入块按钮");
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 把鼠标移到单元的拖动把手上并绘制。
fn hover_handle(app: &mut App, element: Element) -> (f32, f32) {
    let (bx, by) = block_point(app, element.block());
    app.on_mouse_move(bx, by);
    paint(app);
    let (hx, hy) = handle_center(app, element);
    app.on_mouse_move(hx, hy);
    paint(app);
    (hx, hy)
}

/// 悬停 `element` 的把手，点击其上方或下方（`side`）的插入按钮，等待排版完成。
fn click_insert(app: &mut App, element: Element, side: InsertSide) {
    hover_handle(app, element);
    let at = insert_center(app, element, side);
    app.on_mouse_move(at.0, at.1);
    super::click(app, at);
    settle(app);
}

#[test]
fn clicking_an_insert_button_adds_an_empty_block_undone_in_one_step() {
    let original = "## 标题\n\n第一段\n\n第二段\n";
    let (mut app, dir) = insert_doc("md-insert-blocks", original);

    // 可编辑预览只插入一个空段落行：输入时才补上与下一块之间的空行，下方的块不跳动。
    click_insert(&mut app, Element::Block(1), InsertSide::Above);
    assert_eq!(with_caret(&app), "## 标题\n\n|\n第一段\n\n第二段\n");
    assert!(app.live_caret_shown());
    app.insert_typed_text("新段落".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "## 标题\n\n新段落\n\n第一段\n\n第二段\n");
    app.run(Command::Undo);
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), original);

    // 文末的块下方：不留多余的尾随空行。
    click_insert(&mut app, Element::Block(2), InsertSide::Below);
    assert_eq!(with_caret(&app), "## 标题\n\n第一段\n\n第二段\n\n|");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn list_items_get_a_sibling_inserted_beside_them() {
    let (mut app, dir) = insert_doc("md-insert-list", "1. 甲\n2. 乙\n3. 丙\n");
    let (first, second) = (
        Element::Item { block: 0, item: 0 },
        Element::Item { block: 0, item: 1 },
    );

    // 只悬停过第一项的正文时，第二项的把手处不会命中第一项（看不见的）下方插入按钮。
    let left = app.preview.markdown.layout.as_ref().unwrap().left;
    let (_, y) = handle_center(&app, first);
    app.on_mouse_move(left + 30.0, y);
    paint(&mut app);
    let (x, y) = handle_center(&app, second);
    assert_eq!(app.markdown_insert_at(x, y), None);

    click_insert(&mut app, first, InsertSide::Below);
    assert_eq!(with_caret(&app), "1. 甲\n2. |\n3. 乙\n4. 丙\n");
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 甲\n2. 乙\n3. 丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 折叠的一节之后的标题：上方插入会落进折叠的内容里，不提供；下方照常。
#[test]
fn no_block_is_inserted_above_a_heading_after_a_folded_section() {
    let (mut app, dir) = insert_doc("md-insert-fold", "# 一节\n\n内容\n\n# 二节\n\n下文\n");
    let key = app.preview.markdown.layout.as_ref().unwrap().sections[0]
        .as_ref()
        .unwrap()
        .key
        .clone();
    let doc = app.editor.active().unwrap().id;
    app.preview
        .markdown
        .folds
        .entry(doc)
        .or_default()
        .insert(key);
    app.preview.markdown.refold = true;
    settle(&mut app);

    let heading = Element::Block(2);
    assert!(!can_insert(&app, heading, InsertSide::Above));
    assert!(can_insert(&app, heading, InsertSide::Below));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 分栏中插入时两侧都留出空行（在源码中输入不与相邻的块连成一段），焦点回到源码；拖动块
/// 期间不命中插入按钮。
#[test]
fn inserting_in_split_view_returns_focus_to_the_source() {
    let (mut app, dir) = insert_doc("md-insert-split", "甲\n\n乙\n");
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    app.preview.markdown.focused = true;

    click_insert(&mut app, Element::Block(1), InsertSide::Above);
    assert_eq!(with_caret(&app), "甲\n\n|\n\n乙\n");
    assert!(!app.preview.markdown.focused);

    app.run(Command::Undo);
    settle(&mut app);
    let (x, y) = hover_handle(&mut app, Element::Block(0));
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    let below = insert_center(&app, Element::Block(0), InsertSide::Below);
    assert_eq!(app.markdown_insert_at(below.0, below.1), None);
    app.on_mouse_move(x, y);
    app.on_mouse_up(MouseButton::Left);
    let _ = std::fs::remove_dir_all(&dir);
}
