//! Markdown 预览中块把手菜单的集成测试：转换与撤销、上移与下移，以及菜单命令作用的块。

use super::*;
use crate::app::input::context_menu::{BlockOp, MenuCommand};
use crate::app::preview::markdown::BlockTarget;
use crate::app::preview::markdown::drag::{Element, MoveDir};

/// 打开块操作测试文档，并显式打开默认关闭的把手开关。
fn block_doc(name: &str, text: &str) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    app.config.markdown_drag = Some(true);
    settle(&mut app);
    (app, dir)
}

/// 返回单元把手中心（窗口坐标）。
fn handle_center(app: &App, element: Element) -> (f32, f32) {
    let rect = app
        .preview
        .markdown
        .handle_rect(app, element)
        .expect("应显示把手");
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 在把手上单击，弹出窗口内块把手菜单，返回菜单中的全部命令。
fn open_block_menu(app: &mut App, element: Element) -> Vec<(MenuCommand, bool)> {
    let (x, y) = handle_center(app, element);
    app.on_mouse_move(x, y);
    paint(app);
    app.on_mouse_down(MouseButton::Left);
    paint(app);
    app.on_mouse_up(MouseButton::Left);
    settle(app);
    menu_commands(app)
}

/// 菜单里除转换外的操作项（按显示顺序）。
fn action_items(commands: &[(MenuCommand, bool)]) -> Vec<(BlockOp, bool)> {
    commands
        .iter()
        .filter_map(|(command, enabled)| match command {
            MenuCommand::MarkdownBlock(BlockOp::Convert(_)) => None,
            MenuCommand::MarkdownBlock(op) => Some((*op, *enabled)),
            _ => None,
        })
        .collect()
}

/// 转换为：支持 H1–H5，撤销一次恢复原文。
#[test]
fn converting_a_block_rewrites_its_lines_and_undo_restores_it() {
    let (mut app, dir) = block_doc("md-block-convert", "甲\n乙\n\n丙\n");
    assert!(app.markdown_block_convert(Element::Block(0), BlockTarget::Heading(4)));
    settle(&mut app);
    assert_eq!(doc_text(&app), "#### 甲 乙\n\n丙\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n乙\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 上移 / 下移：顶层块、多项有序列表项、边界置灰与单步撤销。
#[test]
fn moving_blocks_and_list_items_up_and_down() {
    // 顶层块上移与下移。
    let (mut app, dir) = block_doc("md-block-move", "甲\n\n乙\n\n丙\n");
    let first = open_block_menu(&mut app, Element::Block(0));
    assert_eq!(
        action_items(&first),
        vec![
            (BlockOp::Cut, true),
            (BlockOp::Copy, true),
            (BlockOp::Paste, false),
            (BlockOp::Delete, true),
            (BlockOp::MoveUp, false),
            (BlockOp::MoveDown, true),
            (BlockOp::InsertAbove, true),
            (BlockOp::InsertBelow, true),
        ]
    );
    app.dismiss_popup();
    let last = open_block_menu(&mut app, Element::Block(2));
    assert!(action_items(&last).contains(&(BlockOp::MoveUp, true)));
    assert!(action_items(&last).contains(&(BlockOp::MoveDown, false)));
    app.dismiss_popup();

    assert!(app.move_markdown_block(Element::Block(0), MoveDir::Down));
    settle(&mut app);
    assert_eq!(doc_text(&app), "乙\n\n甲\n\n丙\n");
    assert!(app.move_markdown_block(Element::Block(1), MoveDir::Up));
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n\n丙\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "乙\n\n甲\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);

    // 多项有序列表项上移 / 下移并自动重编号。
    let (mut app, dir) = block_doc("md-block-move-list", "1. 甲\n2. 乙\n3. 丙\n");
    assert!(app.move_markdown_block(Element::Item { block: 0, item: 0 }, MoveDir::Down));
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 乙\n2. 甲\n3. 丙\n");
    assert!(app.move_markdown_block(Element::Item { block: 0, item: 2 }, MoveDir::Up));
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 乙\n2. 丙\n3. 甲\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 菜单项作用于被点击把手的块，与光标所在的块无关。
#[test]
fn the_menu_item_acts_on_the_clicked_block() {
    let (mut app, dir) = block_doc("md-block-menu-command", "甲\n\n乙\n");
    put_caret(&mut app, "甲", false);
    let commands = open_block_menu(&mut app, Element::Block(1));
    let copy = commands
        .iter()
        .find(|(command, _)| *command == MenuCommand::MarkdownBlock(BlockOp::Copy))
        .expect("菜单里应有「复制」");
    app.run_menu_command(copy.0);
    assert_eq!(app.clipboard_text().as_deref(), Some("乙\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 菜单打开期间文档被修改过：块序号可能已经指向别的块，菜单里的命令不再执行。
#[test]
fn a_menu_command_is_ignored_after_the_document_changed() {
    let (mut app, dir) = block_doc("md-block-menu-stale", "甲\n\n乙\n");
    let commands = open_block_menu(&mut app, Element::Block(1));
    let delete = commands
        .iter()
        .find(|(command, _)| *command == MenuCommand::MarkdownBlock(BlockOp::Delete))
        .expect("菜单里应有「删除」");
    app.run(winc_editor::Command::Insert("丙\n\n".to_owned()));
    settle(&mut app);
    let before = doc_text(&app);
    assert_eq!(before, "丙\n\n甲\n\n乙\n");
    app.run_menu_command(delete.0);
    settle(&mut app);
    assert_eq!(doc_text(&app), before, "文档变了之后菜单里的命令不应再执行");
    let _ = std::fs::remove_dir_all(&dir);
}
