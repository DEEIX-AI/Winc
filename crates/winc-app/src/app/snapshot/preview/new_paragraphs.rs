//! 可编辑预览中在块与块之间新建段落：段落末尾的回车不吞下一个块，空行上输入、粘贴的文字补上
//! 分隔的空行，成为独立的一段；删空一段时收回分隔的空行，空段落中的空格逐个删除。

use super::*;

/// 将光标放到第 `line` 行行首（从 0 起），等待排版完成。
fn put_caret_at_line(app: &mut App, line: usize) {
    let rope = app.editor.active().unwrap().text().rope().unwrap();
    let pos = rope.line_to_char(line);
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(pos);
    settle(app);
}

/// 回归：在两个段落之间按回车后输入的文字另起一段，不与下一段连成一段。
#[test]
fn typing_between_paragraphs_keeps_them_apart() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc(
        "md-live-enter-between",
        "甲\n\n测试\n\n测试\n\n### 功能特性\n",
    );
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "甲\n\n测试\n\n|\n测试\n\n### 功能特性\n");

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "甲\n\n测试\n\n厕所\n\n测试\n\n### 功能特性\n"
    );
    // 预览中「厕所」是独立的一段，不与下一段「测试」连成一段。
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let typed = laid
        .blocks
        .iter()
        .find(|b| b.block.text.contains("厕所"))
        .unwrap();
    assert!(!typed.block.text.contains("测试"), "{:?}", typed.block.text);

    let _ = std::fs::remove_dir_all(&dir);
}

/// CRLF 文档中补行使用文档的行尾风格，光标也按两个字符修正。
#[test]
fn typing_on_a_blank_line_in_a_crlf_document() {
    let (mut app, dir) = live_doc("md-live-crlf", "甲\r\n\r\n\r\n乙\r\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\r\n\r\n厕所\r\n\r\n乙\r\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在块与块之间回车并键入多段后，连续退格删空这些段时自动收回分隔空行，不残留多余空块，
/// 撤销一次即可连同分隔空行一起恢复。
#[test]
fn backspacing_typed_paragraphs_collapses_their_separator_blank_lines() {
    use winit::keyboard::{Key, NamedKey};

    let press_backspace = |app: &mut App| {
        if !app.markdown_key(&Key::Named(NamedKey::Backspace), false) {
            app.run(Command::Backspace { word: false });
        }
        settle(app);
    };

    let (mut app, dir) = live_doc("md-live-backspace-typed", "前文\n\n测试\n");
    put_caret(&mut app, "前文", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    app.insert_typed_text("一".into());
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    app.insert_typed_text("二".into());
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n一\n\n二|\n\n测试\n");

    // 删空「二」：只留一个空段落占位，不把「测试」往下推；再退格回到「一」末尾且无多余空块。
    press_backspace(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n一\n\n|\n测试\n");
    assert_eq!(
        app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
        4
    );
    // 撤销一次连同收回的空行一起恢复。
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n一\n\n二|\n\n测试\n");

    // 再次连续删空「二」和「一」，最终回到最初的两段且不留多余空块。
    press_backspace(&mut app);
    press_backspace(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n一|\n\n测试\n");
    press_backspace(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|\n测试\n");
    press_backspace(&mut app);
    assert_eq!(with_caret(&app), "前文|\n\n测试\n");
    assert_eq!(
        app.preview.markdown.layout.as_ref().unwrap().blocks.len(),
        2
    );

    let _ = std::fs::remove_dir_all(&dir);
}
