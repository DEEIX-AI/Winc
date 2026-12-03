//! 可编辑的 Markdown 预览中的 Vim 模式：按键归 Vim 层处理而不输入文字，上下移动按预览的显示行，
//! 编辑命令作用于原文，光标按模式绘制，滚动命令滚动预览。

use super::*;
use crate::app::Focus;
use crate::app::vim::CaretShape;
use winc_vim::notation;

/// 打开内容为 `text` 的 Markdown 文档，只显示预览，开启 Vim 模式。
fn vim_preview(name: &str, text: &str) -> (App, PathBuf) {
    let (mut app, dir) = live_doc(name, text);
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    app.focus = Focus::Editor;
    (app, dir)
}

/// 依次把按键记法 `keys` 中的按键交给 Vim 层，每个按键之后重新排版；返回是否全部由 Vim 层处理。
fn vim(app: &mut App, keys: &str) -> bool {
    let mut claimed = true;
    for key in notation::parse(keys) {
        claimed &= app.vim_press(key);
        settle(app);
    }
    claimed
}

#[test]
fn vim_keys_move_by_preview_rows_and_edit_the_source() {
    let text = "# Title\n\nfirst paragraph here\n\nsecond paragraph\n\n- item one\n- item two\n";
    let (mut app, dir) = vim_preview("md-vim", text);
    put_caret(&mut app, "first", false);
    assert!(matches!(app.vim_caret(), Some((_, CaretShape::Block))));

    // 普通模式的字母不输入文字；`j` `k` 按原文的行移动，经过段落之间的空行；`gj` `gk` 按预览
    // 的显示行移动，越过空行到下一段、上一段。
    assert!(vim(&mut app, "j"));
    assert_eq!(doc_text(&app), text);
    assert!(
        with_caret(&app).contains("here\n|\n"),
        "{}",
        with_caret(&app)
    );
    assert!(vim(&mut app, "k"));
    assert!(with_caret(&app).contains("|first"));
    assert!(vim(&mut app, "gj"));
    assert!(with_caret(&app).contains("|second"), "{}", with_caret(&app));
    assert!(vim(&mut app, "gk"));
    assert!(with_caret(&app).contains("|first"), "{}", with_caret(&app));

    // 按词移动与编辑作用于原文，可以撤销。
    assert!(vim(&mut app, "wx"));
    assert!(doc_text(&app).contains("first aragraph"));
    assert!(vim(&mut app, "u"));
    assert_eq!(doc_text(&app), text);
    put_caret(&mut app, "item two", false);
    assert!(vim(&mut app, "dd"));
    assert!(!doc_text(&app).contains("item two"));
    assert!(vim(&mut app, "u"));

    // 插入模式中的文字由预览照常输入，`Esc` 回到普通模式。
    put_caret(&mut app, "second", false);
    assert!(vim(&mut app, "i"));
    assert!(app.vim_caret().is_none());
    app.run(winc_editor::Command::Insert("New ".into()));
    assert!(vim(&mut app, "<Esc>"));
    assert!(doc_text(&app).contains("New second"));
    assert!(matches!(app.vim_caret(), Some((_, CaretShape::Block))));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回预览中生成的列表记号（序号、圆点等不对应原文的文字）。
fn generated_markers(app: &App) -> Vec<String> {
    let laid = app.preview.markdown.layout.as_ref().unwrap();
    let items = laid.blocks.iter().flat_map(|entry| &entry.block.items);
    (items.filter_map(|item| match item {
        winc_typeset::Item::Text {
            text, span: None, ..
        } => Some(text.trim().to_owned()),
        _ => None,
    }))
    .collect()
}

/// 回归：Vim 的光标停在列表项的记号上（空项里按 `Esc` 退到记号后的空格、`0` 回到行首）时，
/// 这一项从行首显示原文，不再另画序号，序号只出现一次。
#[test]
fn a_list_marker_under_the_vim_caret_is_shown_once() {
    let text = "3. Previous item\n4. \n";
    let (mut app, dir) = vim_preview("md-vim-list-marker", text);
    put_caret(&mut app, "4. ", true);
    assert!(vim(&mut app, "i<Esc>"));
    assert_eq!(generated_markers(&app), ["3."]);

    put_caret(&mut app, "item", false);
    assert!(vim(&mut app, "0"));
    assert_eq!(generated_markers(&app), ["4."]);
    std::fs::remove_dir_all(&dir).unwrap();
}
