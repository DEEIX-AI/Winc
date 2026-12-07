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

/// 回归：段落末尾回车，下一行是标题时，新的一段在标题之前另起，光标停在空段落上，标题
/// 仍按排版显示；输入的文字成为独立的段落，标题不被破坏。
#[test]
fn enter_before_a_heading_starts_a_new_paragraph() {
    use winit::event::Ime;
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc(
        "md-live-enter-heading",
        "段落一\n\n测试\n### 功能特性\n\n正文\n",
    );
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(doc_text(&app), "段落一\n\n测试\n\n\n### 功能特性\n\n正文\n");
    // 光标停在新的一段上，标题仍在下一行、按排版显示，不露出原文的标题标记。
    assert_eq!(
        with_caret(&app),
        "段落一\n\n测试\n\n|\n### 功能特性\n\n正文\n"
    );
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(!shown.contains("###"), "{shown}");

    // 输入法提交的文字成为标题之前的独立段落，与标题之间补上一个空行。
    app.on_ime(Ime::Commit("厕所".into()));
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "段落一\n\n测试\n\n厕所\n\n### 功能特性\n\n正文\n"
    );
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(shown.contains("厕所") && !shown.contains("###"), "{shown}");

    let _ = std::fs::remove_dir_all(&dir);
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

/// 光标停在两个段落之间唯一的空行上时，输入的文字前后各补一个空行，成为独立的一段。
#[test]
fn typing_on_the_only_blank_line_starts_a_paragraph() {
    let (mut app, dir) = live_doc("md-live-blank-line", "甲\n\n乙\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 代码块中的空行是内容的一部分：在空行上输入时不补空行，代码块不被拆开。
#[test]
fn typing_on_a_blank_line_in_code_keeps_it_in_code() {
    let fence = "\u{60}\u{60}\u{60}";
    let text = format!("{fence}\n甲\n\n乙\n{fence}\n");
    let (mut app, dir) = live_doc("md-live-code-blank", &text);
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("x".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), format!("{fence}\n甲\nx\n乙\n{fence}\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 补上的空行与第一次输入是同一个撤销单元：之后的键入照常撤销，补行不会单独留下。
#[test]
fn undo_removes_the_typed_paragraph_and_its_blank_lines_together() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-live-undo-enter", "甲\n\n测试\n\n测试\n\n### 功能特性\n");
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    let entered = doc_text(&app);

    // 逐字键入：先撤回第二个字，再连同补上的空行撤回第一个字，回到输入之前。
    app.insert_typed_text("厕".into());
    app.insert_typed_text("所".into());
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        "甲\n\n测试\n\n厕所\n\n测试\n\n### 功能特性\n"
    );
    app.run(winc_editor::Command::Undo);
    assert_eq!(doc_text(&app), "甲\n\n测试\n\n厕\n\n测试\n\n### 功能特性\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), entered);
    // 输入法一次提交的文字连同补行一次撤回。
    app.on_ime(winit::event::Ime::Commit("厕所".into()));
    app.run(winc_editor::Command::Undo);
    assert_eq!(doc_text(&app), entered);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 只在文字之前补行（文末的空行）时，补行同样与第一次输入一起撤回。
#[test]
fn undo_removes_a_leading_gap_with_the_typed_text() {
    let (mut app, dir) = live_doc("md-live-undo-leading", "甲\n\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕".into());
    app.insert_typed_text("所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n");
    app.run(winc_editor::Command::Undo);
    assert_eq!(doc_text(&app), "甲\n\n厕\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：段落末尾回车，下一行是列表时同样另起一段，列表的记号不被破坏。
#[test]
fn enter_before_a_list_starts_a_new_paragraph() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-live-enter-list", "甲\n\n测试\n- 一\n- 二\n");
    put_caret(&mut app, "测试", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "甲\n\n测试\n\n|\n- 一\n- 二\n");

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n测试\n\n厕所\n\n- 一\n- 二\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在 `---` 之前的空行上输入文字时，文字成为独立的段落，`---` 仍是分隔线，不被当成
/// 上一段的 Setext 标题的下划线。
#[test]
fn typing_before_a_setext_underline_keeps_it_a_rule() {
    let (mut app, dir) = live_doc("md-live-setext", "甲\n\n\n---\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n---\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在 `2. 项` 之前的空行上输入文字时，文字与这一项之间补上空行，不与它并成一段。
#[test]
fn typing_before_a_numbered_line_keeps_it_apart() {
    let (mut app, dir) = live_doc("md-live-numbered", "甲\n\n\n2. 项\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n2. 项\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在自动链接之前的空行上输入文字时，文字成为独立的段落，自动链接不被并进这一段。
#[test]
fn typing_before_an_autolink_keeps_it_apart() {
    let (mut app, dir) = live_doc("md-live-autolink", "甲\n\n\n<https://example.com>\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n\n<https://example.com>\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 文末的空行上输入文字时，在上一段之下补一个空行，新字不与它并成一段。
#[test]
fn typing_on_a_trailing_blank_line_adds_a_paragraph() {
    let (mut app, dir) = live_doc("md-live-trailing-blank", "甲\n\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：⇧ 回车在段内换行后输入的文字仍在这一段里，不被补成新的段落。
#[test]
fn shift_enter_then_typing_stays_in_the_paragraph() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc("md-live-soft-break", "甲\n乙\n");
    put_caret(&mut app, "甲", true);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n乙\n");

    app.insert_typed_text("丙".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n丙\n乙\n");
    // 「甲」「丙」「乙」是同一段里的紧行，中间不多出段距。
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(shown.contains("甲\n丙\n乙"), "{shown}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 先输入空格时，空格落在补行之后的行内，后续文字仍与下一段分开。
#[test]
fn typing_a_space_first_still_keeps_the_paragraph_apart() {
    let (mut app, dir) = live_doc("md-live-space-first", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text(" ".into());
    settle(&mut app);
    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n 厕所\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 补行只属于键入：程序化插入（粘贴等）走 [`App::run`]，不补空行。
#[test]
fn programmatic_insertion_does_not_add_paragraph_gaps() {
    let (mut app, dir) = live_doc("md-live-programmatic", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);

    app.run(Command::Insert("厕所".into()));
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 光标停在含空格的空白行上时，已有的空格保留，输入的文字仍成为独立的段落。
#[test]
fn typing_on_a_whitespace_blank_line_starts_a_paragraph() {
    let (mut app, dir) = live_doc("md-live-blank-spaces", "甲\n   \n乙\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("厕所".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n厕所   \n\n乙\n");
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

/// 回归：在新增的空段落上只输入空格时不补段间空行，预览仍只有一个空段落。
#[test]
fn typing_a_space_on_a_blank_line_keeps_one_empty_paragraph() {
    let (mut app, dir) = live_doc("md-live-space-only", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 2);

    app.insert_typed_text(" ".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n \n乙\n");
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let empty = laid
        .blocks
        .iter()
        .filter(|b| b.block.text.trim().is_empty())
        .count();
    assert_eq!(
        empty,
        1,
        "{:?}",
        laid.blocks
            .iter()
            .map(|b| &*b.block.text)
            .collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：在连续多个空行中的第一条上输入时，新字也要成为独立段落。
#[test]
fn typing_on_the_first_blank_of_a_run_starts_a_paragraph() {
    let (mut app, dir) = live_doc("md-live-first-blank", "甲\n\n\n乙\n");
    put_caret_at_line(&mut app, 1);

    app.insert_typed_text("新".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "甲\n\n新\n\n乙\n");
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

/// 光标放到 `text` 第 `line` 行（从 0 起）的空段落上：显示为块与块之间的一个空段落。
fn blank_paragraph(name: &str, text: &str, line: usize) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    put_caret_at_line(&mut app, line);
    (app, dir)
}

/// 空段落中的空格逐个删除，删完再退格才删除这一段；后台解析跟不上（大文档）时同样如此。
#[test]
fn backspace_in_a_blank_paragraph_deletes_one_space_at_a_time() {
    use winit::keyboard::{Key, NamedKey};

    for lagging in [false, true] {
        let name = format!("md-live-blank-spaces-{lagging}");
        let (mut app, dir) = blank_paragraph(&name, "前文\n\n\n测试\n", 2);
        for _ in 0..3 {
            app.insert_typed_text(" ".into());
        }
        settle(&mut app);
        if lagging {
            app.preview.markdown.cost = Some(std::time::Duration::from_secs(1));
        }
        for left in (0..3).rev() {
            assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
            let expected = format!("前文\n\n{}|\n测试\n", " ".repeat(left));
            assert_eq!(with_caret(&app), expected, "解析落后：{lagging}");
        }
        app.preview.markdown.cost = None;
        settle(&mut app);
        assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
        assert_eq!(with_caret(&app), "前文|\n\n测试\n", "解析落后：{lagging}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 回归：CRLF 文件中在空段落上退格删除整个行尾，不留下 `\n`。
#[test]
fn backspace_on_a_blank_paragraph_removes_a_whole_crlf_line_ending() {
    use winit::keyboard::{Key, NamedKey};

    let text = "前文\r\n\r\n\r\n测试\r\n";
    let (mut app, dir) = blank_paragraph("md-live-blank-crlf", text, 2);
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    assert_eq!(with_caret(&app), "前文|\r\n\r\n测试\r\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 在空段落中粘贴、插入链接或代码块、加格式时，与下一块之间补上空行，补行与这次编辑一次撤销。
#[test]
fn pasting_or_formatting_in_a_blank_paragraph_keeps_it_apart() {
    type Edit = fn(&mut App);
    let cases: [(&str, Edit, &str); 4] = [
        (
            "粘贴",
            |app| app.paste_text_as("粘贴".into(), true),
            "前文\n\n粘贴|\n\n测试\n",
        ),
        (
            "链接",
            |app| app.markdown_link(false),
            "前文\n\n[|]()\n\n测试\n",
        ),
        (
            "代码块",
            |app| app.markdown_fenced("```"),
            "前文\n\n```|\n\n```\n\n测试\n",
        ),
        (
            "加粗",
            |app| app.live_format("**"),
            "前文\n\n**|**\n\n测试\n",
        ),
    ];
    let (mut app, dir) = blank_paragraph("md-live-blank-edits", "前文\n\n\n测试\n", 2);
    for (name, edit, expected) in cases {
        edit(&mut app);
        settle(&mut app);
        assert_eq!(with_caret(&app), expected, "{name}");
        app.run(Command::Undo);
        settle(&mut app);
        assert_eq!(with_caret(&app), "前文\n\n|\n测试\n", "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归（#1216）：敲出的分隔线在光标离开前只显示原文，行尾回车在其下另起一段。Setext 标题的
/// 下划线、代码块里的 `---` 不是分隔线，回车按原样处理。
#[test]
fn enter_after_a_typed_rule_starts_a_paragraph_below() {
    use winit::keyboard::{Key, NamedKey};

    let (mut app, dir) = live_doc("md-live-rule", "a\n\n");
    put_caret_at_line(&mut app, 2);
    app.insert_typed_text("---".into());
    settle(&mut app);
    let shown = crate::app::preview::markdown::laid::full_text(&app).unwrap();
    assert!(shown.contains("---"), "{shown}");
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "a\n\n---\n\n|");
    let _ = std::fs::remove_dir_all(&dir);

    for (name, text, after) in [
        ("md-live-rule-setext", "a\n---\n", "a\n---\n\n|"),
        ("md-live-rule-code", "```\n---\n```\n", "```\n---|\n```\n"),
    ] {
        let (mut app, dir) = live_doc(name, text);
        put_caret_at_line(&mut app, 1);
        let at = app.editor.active().unwrap().selection.head + 3;
        app.editor.active_mut().unwrap().selection = winc_core::Selection::point(at);
        settle(&mut app);
        app.markdown_key(&Key::Named(NamedKey::Enter), false);
        settle(&mut app);
        assert_eq!(with_caret(&app), after, "{name}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
