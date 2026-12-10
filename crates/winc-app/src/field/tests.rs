//! `field` 的测试：光标按字素、词、行移动，选区的收起与删除，输入过滤与首行提取，连续键入合并
//! 撤销，输入历史的翻阅与恢复草稿，过时位置落到字符边界，以及绘制几何到字节偏移的映射。

use super::*;

fn field(text: &str) -> TextField {
    let mut field = TextField::default();
    field.insert(text);
    field
}

#[test]
fn caret_moves_by_grapheme_word_and_line() {
    // 「é」是 e 加组合声调，两个字符一个字素；👍🏽 是两个字符一个字素。
    let mut f = field("ae\u{301}👍🏽 foo_bar.baz");
    let len = f.text().len();
    f.move_caret(Unit::Line, false, false);
    assert_eq!(f.caret(), 0);

    f.move_caret(Unit::Char, true, false);
    f.move_caret(Unit::Char, true, false);
    assert_eq!(f.caret(), 4);
    f.move_caret(Unit::Char, true, false);
    assert_eq!(f.caret(), 12);
    f.move_caret(Unit::Char, false, false);
    assert_eq!(f.caret(), 4);

    // emoji 算标点，自成一个词。
    f.move_caret(Unit::Word, true, false);
    assert_eq!(&f.text()[..f.caret()], "ae\u{301}👍🏽");
    f.move_caret(Unit::Word, true, false);
    assert_eq!(&f.text()[f.caret()..], ".baz");

    f.move_caret(Unit::Line, true, false);
    assert_eq!(f.caret(), len);
    f.move_caret(Unit::Word, false, false);
    assert_eq!(&f.text()[f.caret()..], "baz");
    f.move_caret(Unit::Word, false, false);
    assert_eq!(&f.text()[f.caret()..], ".baz");
    f.move_caret(Unit::Word, false, false);
    assert_eq!(&f.text()[f.caret()..], "foo_bar.baz");
}

#[test]
fn word_moves_split_cjk_from_latin_and_punctuation() {
    let mut f = field("查找VSCode配置，结果");
    f.move_to_edge(false, false);
    let mut stops = vec![];
    for _ in 0..5 {
        f.move_caret(Unit::Word, true, false);
        stops.push(f.text()[..f.caret()].to_owned());
    }
    assert_eq!(
        stops,
        [
            "查找",
            "查找VSCode",
            "查找VSCode配置",
            "查找VSCode配置，",
            "查找VSCode配置，结果"
        ]
    );
    f.select_word_at("查找VS".len());
    assert_eq!(f.selected_text(), "VSCode");
}

#[test]
fn typing_merges_into_one_undo_step() {
    let mut f = TextField::default();

    for c in ["f", "o", "o"] {
        f.insert(c);
    }

    f.move_caret(Unit::Char, false, false);
    f.insert("x");
    assert_eq!(f.text(), "foxo");

    assert!(f.undo());
    assert_eq!(f.text(), "foo");
    assert!(f.undo());
    assert_eq!(f.text(), "");
    assert!(!f.undo());

    assert!(f.redo());
    assert!(f.redo());
    assert_eq!((f.text(), f.caret()), ("foxo", 3));
    assert!(!f.redo());
}

#[test]
fn history_recalls_entries_and_restores_the_draft() {
    let mut f = TextField::default();
    f.insert("foo");
    f.remember();
    f.set_text("bar");
    f.remember();
    // 正在输入、还没记下的文字，往回翻时先记下，往后翻还能回来。
    f.set_text("baz");

    assert!(f.recall(true));
    assert_eq!((f.text(), f.caret(), f.selected_text()), ("bar", 3, ""));
    assert!(f.recall(true));
    assert_eq!(f.text(), "foo");
    assert!(!f.recall(true));

    assert!(f.recall(false));
    assert!(f.recall(false));
    assert_eq!(f.text(), "baz");
    // 翻过最新的一条就清空，再往回翻又回到最新的一条。
    assert!(f.recall(false));
    assert_eq!(f.text(), "");
    assert!(!f.recall(false));
    assert!(f.recall(true));
    assert_eq!(f.text(), "baz");

    // 翻历史可以撤销；重复记下的条目挪到最新。
    assert!(f.undo());
    assert_eq!(f.text(), "");
    f.set_text("foo");
    f.remember();
    assert!(f.recall(true));
    assert_eq!(f.text(), "baz");
}

#[test]
fn stale_positions_land_on_a_character_boundary() {
    // 上一帧记录的是「ab」的字素边界，之后文字换成了「中文」：位置 1、2 落在「中」的中间。
    let mut f = field("中文");
    f.set_caret(1, false);
    assert_eq!(f.caret(), 0);
    f.set_caret(5, true);
    assert_eq!((f.caret(), f.selected_text()), (3, "中"));
    f.set_caret(100, false);
    assert_eq!(f.caret(), "中文".len());
    // 在该位置插入文字不会切在字符中间。
    f.set_caret(4, false);
    assert!(f.insert("x"));
    assert_eq!(f.text(), "中x文");
}

/// 三个显示行、每个字素宽 10 的多行输入框：`aaaa ` 之后因宽度不足折行，`bb` 之后是换行符。
fn wrapped() -> TextField {
    let mut field = TextField::multiline();
    field.insert("aaaa bb\ncccccc");
    let stops = [
        (0, 0.0),
        (1, 10.0),
        (2, 20.0),
        (3, 30.0),
        (4, 40.0),
        (5, 0.0),
        (6, 10.0),
        (7, 20.0),
        (8, 0.0),
        (9, 10.0),
        (10, 20.0),
        (11, 30.0),
        (12, 40.0),
        (13, 50.0),
        (14, 60.0),
    ];
    field.view = FieldView {
        area: Rect::new(0.0, 0.0, 60.0, 40.0),
        stops: stops.to_vec(),
        rows: vec![0, 0, 0, 0, 0, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2],
        ends: vec![(0, 5, 50.0)],
        line_height: 20.0,
        ..FieldView::default()
    };
    field
}

#[test]
fn line_moves_follow_display_rows_and_paragraph_moves_follow_newlines() {
    let mut f = wrapped();
    // 第二个显示行的行首是折行处，光标显示在这一行的开头。
    f.set_caret(6, false);
    f.move_caret(Unit::Line, false, false);
    assert_eq!((f.caret(), f.caret_upstream()), (5, false));
    assert_eq!(f.caret_place(), Some((1, 0.0)));
    f.move_caret(Unit::Line, true, false);
    assert_eq!(f.caret(), 7);
    // 第一个显示行的行尾是同一个位置，光标显示在这一行的末尾。
    f.set_caret(2, false);
    f.move_caret(Unit::Line, true, false);
    assert_eq!((f.caret(), f.caret_upstream()), (5, true));
    assert_eq!(f.caret_place(), Some((0, 50.0)));
    f.move_caret(Unit::Line, false, false);
    assert_eq!(f.caret(), 0);
    // 键入之后光标不再显示在上一行的末尾。
    f.move_caret(Unit::Line, true, false);
    f.insert("x");
    assert!(!f.caret_upstream());

    // 段以换行符划分：第二个显示行与第一个显示行同属一段。
    let mut f = wrapped();
    f.set_caret(6, false);
    f.move_caret(Unit::Paragraph, false, false);
    assert_eq!(f.caret(), 0);
    f.move_caret(Unit::Paragraph, true, false);
    assert_eq!(f.caret(), 7);
    f.move_to_edge(true, true);
    assert_eq!(f.selection(), (7, f.text().len()));

    // 删除到行首按显示行，删除到段尾按换行符。
    let mut f = wrapped();
    f.set_caret(6, false);
    assert!(f.delete(Unit::Line, false));
    assert_eq!(f.text(), "aaaa b\ncccccc");
    f.set_caret(2, false);
    assert!(f.delete(Unit::Paragraph, true));
    assert_eq!(f.text(), "aa\ncccccc");
}
