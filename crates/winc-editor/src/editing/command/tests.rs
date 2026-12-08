//! [`Document::execute`] 的测试：缩进跟随文件、括号补全和成对删除、粘贴调整缩进、撤销、选区扩大与
//! 缩小、上下移动保持显示列、只读文档。

use super::*;
use crate::DocumentId;

fn doc(file: &str, text: &str, pos: usize) -> Document {
    let mut doc = Document::from_text(DocumentId(1), text);
    doc.selection = Selection::point(pos);
    doc.set_language(file);
    doc
}

fn text(doc: &Document) -> String {
    doc.text_range(0, usize::MAX).unwrap()
}

fn type_str(doc: &mut Document, s: &str) {
    for c in s.chars() {
        doc.execute(Command::Insert(c.to_string()), 10, 4);
    }
}

#[test]
fn indentation_follows_the_file_not_the_language() {
    let dir = crate::test_util::scratch("indent");

    // 文件使用 2 空格缩进，覆盖语言的默认值（4 空格）：Tab 键和回车都按 2 空格缩进。
    let two = dir.join("two.rs");
    std::fs::write(&two, "fn a() {\n  b();\n  if c {\n    d();\n  }\n}\n").unwrap();
    let mut d = Document::open(DocumentId(1), two).unwrap();
    assert_eq!(d.indent(), winc_core::Indent::Spaces(2));
    d.selection = Selection::point(d.text().line_start(1) + 6);
    d.execute(Command::Newline, 10, 4);
    let line = d.text().line_content(2).slice().to_string();
    assert_eq!(line, "  ");
    d.execute(Command::Indent, 10, 4);
    assert_eq!(d.text().line_content(2).slice().to_string(), "    ");

    // 文件使用制表符缩进，覆盖语言的默认值（4 个空格）。
    let tabs = dir.join("tabs.py");
    std::fs::write(&tabs, "def a():\n\tif b:\n\t\tc()\n").unwrap();
    let mut d = Document::open(DocumentId(2), tabs).unwrap();
    assert_eq!(d.indent(), winc_core::Indent::Tabs);
    d.selection = Selection::point(0);
    d.execute(Command::Indent, 10, 4);
    assert!(text(&d).starts_with("\tdef"));

    // 新文件无法推断缩进，使用语言的默认值。
    assert_eq!(doc("a.rs", "", 0).indent(), winc_core::Indent::Spaces(4));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn auto_pairs_and_skips() {
    let mut d = doc("a.py", "", 0);
    type_str(&mut d, "(x)");
    assert_eq!(text(&d), "(x)");
    assert_eq!(d.selection, Selection::point(3));
}

#[test]
fn each_auto_pair_switch_controls_insertion_skipping_and_backspace() {
    use AutoPair::*;
    let ascii = [
        (Brackets, '(', ')', "a.py"),
        (Brackets, '[', ']', "a.py"),
        (Brackets, '{', '}', "a.py"),
        (Quotes, '"', '"', "a.py"),
        (Quotes, '\'', '\'', "a.py"),
        (Quotes, '`', '`', "a.js"),
    ];
    let cjk = CJK_PAIRS.map(|(open, close)| (Cjk, open, close, "a.md"));
    for (pair, open, close, file) in ascii.into_iter().chain(cjk) {
        for enabled in [true, false] {
            let mut options = AutoPairs::default();
            options.set(pair, Some(enabled));
            let execute = |doc: &mut Document, command| {
                doc.execute_with_auto_pairs(command, 10, 4, options);
            };
            let insert = |doc: &mut Document, c: char| execute(doc, Command::Insert(c.to_string()));

            let mut d = doc(file, "", 0);
            insert(&mut d, open);
            let paired = format!("{open}{close}");
            assert_eq!(
                text(&d),
                if enabled {
                    paired.clone()
                } else {
                    open.to_string()
                }
            );
            assert_eq!(d.selection, Selection::point(1));

            let mut d = doc(file, &paired, 1);
            insert(&mut d, close);
            assert_eq!(
                text(&d),
                if enabled {
                    paired.clone()
                } else {
                    format!("{open}{close}{close}")
                }
            );
            assert_eq!(d.selection, Selection::point(2));

            let mut d = doc(file, &paired, 1);
            execute(&mut d, Command::Backspace { word: false });
            assert_eq!(
                text(&d),
                if enabled {
                    String::new()
                } else {
                    close.to_string()
                }
            );

            // 包住选区不受开关影响。
            let mut d = doc(file, "word", 0);
            d.selection = Selection::new(0, 4);
            insert(&mut d, open);
            assert_eq!(text(&d), format!("{open}word{close}"));
        }
    }
}

#[test]
fn multiple_cursors_use_the_same_auto_pair_settings() {
    let mut options = AutoPairs::default();
    options.set(AutoPair::Brackets, Some(false));
    let mut d = doc("a.py", "x\ny", 1);
    d.set_selections(vec![Selection::point(1), Selection::point(3)], 0);
    d.execute_with_auto_pairs(Command::Insert("(".into()), 10, 4, options);
    assert_eq!(text(&d), "x(\ny(");
    d.execute_with_auto_pairs(Command::Insert("\"".into()), 10, 4, options);
    assert_eq!(text(&d), "x(\"\"\ny(\"\"");
}

#[test]
fn markdown_pairs_chinese_brackets_and_quotes() {
    let mut d = doc("a.md", "", 0);
    type_str(&mut d, "（");
    assert_eq!(
        (text(&d), d.selection),
        ("（）".to_owned(), Selection::point(1))
    );
    type_str(&mut d, "甲）");
    assert_eq!(
        (text(&d), d.selection),
        ("（甲）".to_owned(), Selection::point(3))
    );
    let mut d = doc("a.md", "", 0);
    type_str(&mut d, "“引”");
    assert_eq!(text(&d), "“引”");
    assert_eq!(backspace("a.md", "【】", 1), (String::new(), 0));
    // 光标后紧跟文字、不是 Markdown 时不补全。
    let mut d = doc("a.md", "文字", 0);
    type_str(&mut d, "《");
    assert_eq!(text(&d), "《文字");
    let mut d = doc("a.py", "", 0);
    type_str(&mut d, "（");
    assert_eq!(text(&d), "（");
}

fn backspace(file: &str, content: &str, pos: usize) -> (String, usize) {
    let mut d = doc(file, content, pos);
    d.execute(Command::Backspace { word: false }, 10, 4);
    (text(&d), d.selection.head)
}

#[test]
fn backspace_removes_empty_pairs_together() {
    assert_eq!(backspace("a.py", "()", 1), (String::new(), 0));
    assert_eq!(backspace("a.py", "f([])", 3), ("f()".to_owned(), 2));
    assert_eq!(backspace("a.py", "{}", 1), (String::new(), 0));
    assert_eq!(backspace("a.py", "\"\"", 1), (String::new(), 0));
    assert_eq!(backspace("a.py", "x = ''", 5), ("x = ".to_owned(), 4));
    assert_eq!(backspace("a.py", "[\"\", 4]", 2), ("[, 4]".to_owned(), 1));
    assert_eq!(backspace("a.js", "``", 1), (String::new(), 0));
}

#[test]
fn backspace_keeps_what_is_not_an_empty_pair() {
    // 括号内有内容，或光标不在左右括号之间。
    assert_eq!(backspace("a.py", "(a)", 1), ("a)".to_owned(), 0));
    assert_eq!(backspace("a.py", "()", 2), ("(".to_owned(), 1));
    // 左右括号不匹配。
    assert_eq!(backspace("a.py", "(]", 1), ("]".to_owned(), 0));
    // 光标两侧的引号分属两个字符串。
    assert_eq!(
        backspace("a.py", "\"a\"\"b\"", 3),
        ("\"a\"b\"".to_owned(), 2)
    );
    // 该引号不是当前语言的字符串定界符。
    assert_eq!(backspace("a.rs", "\'\'", 1), ("\'".to_owned(), 0));
    // 三引号字符串的引号逐个删除。
    assert_eq!(backspace("a.py", "\"\"\"\"", 2), ("\"\"\"".to_owned(), 1));
}

#[test]
fn backspacing_a_word_does_not_remove_the_pair() {
    let mut d = doc("a.py", "()", 1);
    d.execute(Command::Backspace { word: true }, 10, 4);
    assert_eq!(text(&d), ")");
}

#[test]
fn undo_restores_the_pair_and_the_caret_between_it() {
    let mut d = doc("a.py", "()", 1);
    d.execute(Command::Backspace { word: false }, 10, 4);
    assert_eq!(text(&d), "");
    d.execute(Command::Undo, 10, 4);
    assert_eq!(text(&d), "()");
    assert_eq!(d.selection, Selection::point(1));
}

#[test]
fn quote_rules_follow_language() {
    let mut d = doc("a.py", "don", 3);
    type_str(&mut d, "'");
    assert_eq!(text(&d), "don'");

    let mut d = doc("a.rs", "fn f<", 5);
    type_str(&mut d, "'a");
    assert_eq!(text(&d), "fn f<'a");

    let mut d = doc("a.py", "", 0);
    type_str(&mut d, "'");
    assert_eq!(text(&d), "''");

    // 连续输入三个引号：第二个跳过自动补全的引号，第三个不再补全（代码块围栏、三引号字符串）。
    let mut d = doc("a.md", "", 0);
    type_str(&mut d, "```");
    assert_eq!(text(&d), "```");
    assert_eq!(d.selection, Selection::point(3));
    let mut d = doc("a.py", "", 0);
    type_str(&mut d, "\"\"\"");
    assert_eq!(text(&d), "\"\"\"");
}

/// 在 `file` 的内容 `content` 中，从位置 `pos` 起输入 `s`，返回输入后的内容。
fn typed(file: &str, content: &str, pos: usize, s: &str) -> String {
    let mut d = doc(file, content, pos);
    type_str(&mut d, s);
    text(&d)
}

/// 字符串前缀之后的引号是起始引号，照常补全、成对删除；前缀须是引号前的完整单词。
#[test]
fn quotes_pair_after_string_prefixes() {
    assert_eq!(typed("a.py", "x = f", 5, "\""), "x = f\"\"");
    assert_eq!(typed("a.py", "x = Rb", 6, "'"), "x = Rb''");
    assert_eq!(typed("a.cpp", "s = u8", 6, "\""), "s = u8\"\"");
    assert_eq!(backspace("a.py", "x = rb''", 7), ("x = rb".to_owned(), 6));
    // 前缀只是单词的结尾，或不是该语言的前缀：引号仍是撇号。
    assert_eq!(typed("a.py", "elif", 4, "\""), "elif\"");
    assert_eq!(typed("a.py", "x = fb", 6, "'"), "x = fb'");
}

/// 括号在字符串中结束引号之前也补全；引号开始字符串，或在注释、字符字面量中时不补全。
#[test]
fn brackets_pair_before_the_quote_that_ends_the_string() {
    assert_eq!(typed("a.json", "[\"a\"]", 3, "("), "[\"a()\"]");
    assert_eq!(typed("a.py", "x = f\"{a}\"", 9, "["), "x = f\"{a}[]\"");
    // 跨行的字符串：所在行的行首状态现推算。
    assert_eq!(
        typed("a.py", "x = \"\"\"\nab\"\"\"", 10, "("),
        "x = \"\"\"\nab()\"\"\""
    );
    assert_eq!(
        typed("a.rs", "let s = r#\"\"#;", 11, "{"),
        "let s = r#\"{}\"#;"
    );
    assert_eq!(typed("a.txt", "a \"\"", 3, "("), "a \"()\"");
    assert_eq!(typed("a.py", "f(\"a\")", 2, "("), "f((\"a\")");
    assert_eq!(typed("a.py", "# \"\"", 3, "("), "# \"(\"");
    assert_eq!(typed("a.c", "c = ''", 5, "("), "c = '('");
}

#[test]
fn wraps_selection() {
    let mut d = doc("a.py", "abc", 0);
    d.selection = Selection::new(0, 3);
    d.execute(Command::Insert("\"".into()), 10, 4);
    assert_eq!(text(&d), "\"abc\"");
    assert_eq!(d.selection, Selection::new(1, 4));

    // Markdown 强调记号：有选区时包住选区，再按一次成为粗体；没有选区时正常输入。
    let mut d = doc("a.md", "abc", 0);
    d.selection = Selection::new(0, 3);
    type_str(&mut d, "**");
    assert_eq!(text(&d), "**abc**");
    assert_eq!(d.selection, Selection::new(2, 5));
    d.selection = Selection::point(7);
    type_str(&mut d, "_");
    assert_eq!(text(&d), "**abc**_");
    // 其他语言中输入强调记号时替换选区。
    let mut d = doc("a.py", "abc", 0);
    d.selection = Selection::new(0, 3);
    type_str(&mut d, "*");
    assert_eq!(text(&d), "*");
}

#[test]
fn undo_restores_and_clears_dirty() {
    let mut d = doc("a.py", "x", 1);
    assert!(!d.is_dirty());
    d.execute(Command::Insert("y".into()), 10, 4);
    assert!(d.is_dirty());
    d.execute(Command::Undo, 10, 4);
    assert_eq!(text(&d), "x");
    assert!(!d.is_dirty());
}

#[test]
fn paste_normalizes_line_endings() {
    let mut d = doc("a.py", "", 0);
    d.line_ending = winc_core::LineEnding::CrLf;
    d.execute(Command::Paste("a\nb\r\nc".into()), 10, 4);
    assert_eq!(text(&d), "a\r\nb\r\nc");

    // 调整缩进后粘贴：一次撤销即可还原。
    let mut d = doc("a.py", "if x:\n    ", 10);
    d.execute(Command::Paste("        a()\n        b()\n".into()), 10, 4);
    assert_eq!(text(&d), "if x:\n    a()\n    b()\n");
    d.execute(Command::Undo, 10, 4);
    assert_eq!(text(&d), "if x:\n    ");
}

#[test]
fn readonly_rejects_edits_but_moves() {
    let mut d = doc("a.py", "abc", 0);
    d.readonly = true;
    d.execute(Command::Insert("x".into()), 10, 4);
    d.execute(
        Command::MoveRight {
            word: false,
            extend: false,
        },
        10,
        4,
    );
    assert_eq!(text(&d), "abc");
    assert_eq!(d.selection, Selection::point(1));
}

#[test]
fn shrinking_retraces_the_expansion_until_the_selection_moves() {
    let mut d = doc("a.py", "f(a, bb)", 6);
    d.execute(Command::ExpandSelection, 10, 4);
    assert_eq!(d.selection, Selection::new(5, 7));
    d.execute(Command::ExpandSelection, 10, 4);
    assert_eq!(d.selection, Selection::new(2, 7));
    d.execute(Command::ShrinkSelection, 10, 4);
    assert_eq!(d.selection, Selection::new(5, 7));
    d.execute(Command::ShrinkSelection, 10, 4);
    assert_eq!(d.selection, Selection::point(6));
    // 已退回到最初的选区；移动过光标之后，也不能再缩回此前记录的层级。
    d.execute(Command::ShrinkSelection, 10, 4);
    assert_eq!(d.selection, Selection::point(6));
    d.execute(Command::ExpandSelection, 10, 4);
    d.execute(Command::LineEnd { extend: false }, 10, 4);
    d.execute(Command::ShrinkSelection, 10, 4);
    assert_eq!(d.selection, Selection::point(8));

    // 跳到配对括号是移动，只读文档中也可用；改变大小写是修改，可以撤销。
    d.readonly = true;
    d.execute(Command::JumpToBracket, 10, 4);
    assert_eq!(d.selection, Selection::point(1));
    d.readonly = false;
    d.execute(Command::ChangeCase(Case::Upper), 10, 4);
    assert_eq!(text(&d), "F(a, bb)");
    d.execute(Command::Undo, 10, 4);
    assert_eq!(text(&d), "f(a, bb)");
}

#[test]
fn vertical_movement_keeps_goal() {
    let mut d = doc("a.py", "abcdef\nab\nabcdef", 5);
    d.execute(Command::MoveDown { extend: false }, 10, 4);
    d.execute(Command::MoveDown { extend: false }, 10, 4);
    assert_eq!(d.selection, Selection::point(15));
    d.execute(
        Command::MoveLeft {
            word: false,
            extend: false,
        },
        10,
        4,
    );
    assert_eq!(d.goal_cell, None);
}

/// Astro frontmatter 的 `---` 分隔行不参与切换注释：注释之后 frontmatter 仍然闭合，模板仍按
/// HTML 着色。
#[test]
fn comment_toggling_skips_astro_frontmatter_fences() {
    let src = "---\nconst a = 1;\n---\n<div>{a}</div>\n";
    let commented = "---\n// const a = 1;\n---\n<div>{a}</div>\n";
    let toggled = |from: usize, to: usize| {
        let mut d = doc("Page.astro", src, 0);
        let (start, end) = (d.text().line_start(from), d.text().line_end(to));
        d.selection = Selection::new(start, end);
        d.execute(Command::ToggleComment, 10, 4);
        (text(&d), d.selection)
    };

    // 第 1 至 2 行：结束的分隔行不注释。
    let (result, _) = toggled(1, 2);
    assert_eq!(result, commented);
    // 从第 0 行开始：开头的分隔行同样跳过，注释按 TypeScript 写 `//`；选区仍从文件开头开始。
    let (result, selection) = toggled(0, 2);
    assert_eq!(result, commented);
    assert_eq!(selection.from(), 0);
    // 只选分隔行时不修改。
    assert_eq!(toggled(0, 0).0, src);
    assert_eq!(toggled(2, 2).0, src);
}

/// Liquid 与 Nunjucks 切换注释时使用模板自己的注释，注释掉的内容不会输出到页面。
#[test]
fn templates_comment_with_their_own_syntax() {
    let mut d = doc("page.njk", "<p>{{ a }}</p>\n", 0);
    d.execute(Command::ToggleComment, 10, 4);
    assert_eq!(text(&d), "{# <p>{{ a }}</p> #}\n");

    let mut d = doc("page.liquid", "<p>{{ a }}</p>\n", 0);
    d.execute(Command::ToggleComment, 10, 4);
    assert_eq!(text(&d), "{% comment %} <p>{{ a }}</p> {% endcomment %}\n");
}

#[test]
fn paragraph_commands_move_select_and_work_with_multiple_cursors() {
    let mut d = doc("a.rs", "fn a() {}\n\nfn b() {}\n\nfn c() {}", 0);
    let b1 = d.text().line_start(1);
    let b2 = d.text().line_start(3);
    let end = d.text().end_pos();

    // 向下、向上跳转与扩展选区。
    d.execute(Command::ParagraphDown { extend: false }, 10, 4);
    assert_eq!(d.selection, Selection::point(b1));
    d.execute(Command::ParagraphDown { extend: true }, 10, 4);
    assert_eq!(d.selection, Selection::new(b1, b2));
    d.execute(Command::ParagraphUp { extend: true }, 10, 4);
    assert_eq!(d.selection, Selection::point(b1));
    d.execute(Command::ParagraphUp { extend: true }, 10, 4);
    assert_eq!(d.selection, Selection::new(b1, 0));
    d.execute(Command::ParagraphDown { extend: false }, 10, 4);
    assert_eq!(d.selection, Selection::point(b1));

    // 只读文档也允许按段落移动。
    d.readonly = true;
    d.execute(Command::ParagraphUp { extend: false }, 10, 4);
    assert_eq!(d.selection, Selection::point(0));
    d.readonly = false;

    // 多光标各自独立跳转，并在同一边界处自动合并。
    d.set_selections(
        vec![
            Selection::point(0),
            Selection::point(d.text().line_start(2)),
        ],
        0,
    );
    d.execute(Command::ParagraphDown { extend: false }, 10, 4);
    let (all, _) = d.selections();
    assert_eq!(all, vec![Selection::point(b1), Selection::point(b2)]);
    d.execute(Command::ParagraphDown { extend: false }, 10, 4);
    let (all, _) = d.selections();
    assert_eq!(all, vec![Selection::point(b2), Selection::point(end)]);
    d.execute(Command::ParagraphDown { extend: false }, 10, 4);
    let (all, _) = d.selections();
    assert_eq!(all, vec![Selection::point(end)]);
}
