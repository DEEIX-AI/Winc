//! 括号对解析的测试：配对恢复、注释与字符串、引导线几何、增量复用。

use ropey::Rope;

use super::*;

/// 按语言 `id` 解析文本 `text`。
fn parse(text: &str, id: &str) -> Brackets {
    let language = crate::by_id(id).expect("语言存在");
    let rope = Rope::from_str(text);
    let mut brackets = Brackets::new(language, 4);
    brackets.update(
        &rope,
        &context(language, 1, 0, None),
        &mut Highlighter::new(language),
    );
    brackets
}

/// 测试用的解析参数。
fn context(
    language: &'static Language,
    revision: u64,
    first_changed_line: usize,
    reuse: Option<usize>,
) -> ParseContext {
    ParseContext {
        language,
        tab_width: 4,
        revision,
        first_changed_line,
        reuse,
        budget: usize::MAX,
    }
}

/// 一行解析结果：（行，列，字符，层级，配对位置）。
type SummaryRow = (usize, usize, char, u32, Option<(usize, usize)>);

/// 把解析结果写成便于比较的形式。
fn summary(brackets: &Brackets) -> Vec<SummaryRow> {
    brackets
        .parsed()
        .into_iter()
        .map(|bracket| {
            (
                bracket.position.line,
                bracket.position.col,
                bracket.ch,
                bracket.level,
                bracket.pair.map(|pair| (pair.line, pair.col)),
            )
        })
        .collect()
}

/// 与行范围相交的多行括号对，按开括号位置排列。
fn guides(brackets: &Brackets, lines: std::ops::Range<usize>) -> Vec<Guide> {
    brackets
        .pairs_in(lines.clone())
        .into_iter()
        .filter(|guide| guide.open.line <= lines.end && guide.close.line >= lines.start)
        .collect()
}

#[test]
fn unmatched_brackets_recover_without_stealing_later_pairs() {
    // 文档中的三个例子：未开启的闭括号、外层期望集合、未闭合的开括号。
    assert_eq!(
        summary(&parse("(\n}\n)\n", "text")),
        vec![
            (0, 0, '(', 0, Some((2, 0))),
            (1, 0, '}', 1, None),
            (2, 0, ')', 0, Some((0, 0))),
        ]
    );
    let brackets = parse("{\n(\n}\n)\n", "text");
    assert_eq!(
        summary(&brackets),
        vec![
            (0, 0, '{', 0, Some((2, 0))),
            (1, 0, '(', 1, None),
            (2, 0, '}', 0, Some((0, 0))),
            (3, 0, ')', 0, None),
        ]
    );
    assert_eq!(
        summary(&parse("{\n    (\n}\n{}\n", "text")),
        vec![
            (0, 0, '{', 0, Some((2, 0))),
            (1, 4, '(', 1, None),
            (2, 0, '}', 0, Some((0, 0))),
            (3, 0, '{', 0, Some((3, 1))),
            (3, 1, '}', 0, Some((3, 0))),
        ]
    );
    // 未闭合和未开启的标记。
    let parsed = parse("({\n])", "text").parsed();
    assert!(parsed[1].open && parsed[1].pair.is_none(), "未闭合");
    assert!(!parsed[2].open && parsed[2].pair.is_none(), "未开启");
}

#[test]
fn brackets_in_comments_and_strings_are_ignored() {
    assert_eq!(
        summary(&parse("{ /* } */ char str[] = \"}\"; }\n", "c")),
        vec![
            (0, 0, '{', 0, Some((0, 28))),
            (0, 18, '[', 1, Some((0, 19))),
            (0, 19, ']', 1, Some((0, 18))),
            (0, 28, '}', 0, Some((0, 0))),
        ]
    );
    assert_eq!(
        summary(&parse("// {\nfn f() {}\n", "rust")),
        vec![
            (1, 4, '(', 0, Some((1, 5))),
            (1, 5, ')', 0, Some((1, 4))),
            (1, 7, '{', 0, Some((1, 8))),
            (1, 8, '}', 0, Some((1, 7))),
        ]
    );
    // 跨行的块注释和字符串。
    assert_eq!(
        summary(&parse("{ /*\n} */\nlet s = \"\n}\";\n}\n", "rust")),
        vec![(0, 0, '{', 0, Some((4, 0))), (4, 0, '}', 0, Some((0, 0)))]
    );
    // JSON 字符串、转义序列、模板插值。
    assert_eq!(
        summary(&parse("{\"key\": \"[{}]\"}\n", "json")),
        vec![(0, 0, '{', 0, Some((0, 14))), (0, 14, '}', 0, Some((0, 0)))]
    );
    assert!(parse("let s = \"\\u{7d}\";\n", "rust").parsed().is_empty());
    assert_eq!(
        summary(&parse("`a${foo(1)}c`\n", "javascript")),
        vec![(0, 7, '(', 0, Some((0, 9))), (0, 9, ')', 0, Some((0, 7)))]
    );
}

#[test]
fn jsx_text_cannot_steal_the_closing_parenthesis() {
    assert_eq!(
        summary(&parse("const x = (<div>(</div>);", "javascript")),
        [
            (0, 10, '(', 0, Some((0, 23))),
            (0, 23, ')', 0, Some((0, 10)))
        ],
    );
}

#[test]
fn regex_literals_do_not_change_following_pairs() {
    let code = "x.replace(/[(]/, ''); x.split(/[^]*[{]/); x.test(/()/);\nnext({});\n";
    let plain = "x.replace(/abc/, ''); x.split(/abcdefg/); x.test(/ab/);\nnext({});\n";
    for (id, prefix, suffix) in [("javascript", "", ""), ("html", "<script>\n", "</script>")] {
        let source = format!("{prefix}{code}{suffix}");
        let expected = format!("{prefix}{plain}{suffix}");
        assert_eq!(summary(&parse(&source, id)), summary(&parse(&expected, id)));
    }
}

#[test]
fn guides_follow_the_indentation_of_the_contents() {
    // 外层花括号的竖线取闭括号所在的列，内层取内容缩进。
    let brackets = parse("fn f() {\n    if x {\n        y();\n    }\n}\n", "rust");
    let found = guides(&brackets, 0..5);
    assert_eq!(found.len(), 2);
    assert_eq!(
        (found[0].open.line, found[0].open.col, found[0].cells),
        (0, 7, 0)
    );
    assert_eq!(
        (found[1].open.line, found[1].open.col, found[1].cells),
        (1, 9, 4)
    );
    assert!(!found[1].open_aligned() && found[1].close_aligned());

    // 空行不算缩进 0；闭括号前面有代码时不在竖线所在的列。
    let brackets = parse("foo(\n    a,\n\n    b\n    );\n", "text");
    let guide = guides(&brackets, 0..5)[0];
    assert_eq!(
        (guide.open_cells, guide.close_cells, guide.cells),
        (3, 4, 3)
    );
    let brackets = parse("let x = foo(\n    a);\n", "text");
    let guide = guides(&brackets, 0..2)[0];
    assert_eq!(
        (guide.open_cells, guide.close_cells, guide.cells),
        (11, 5, 4)
    );
    assert!(!guide.open_aligned() && !guide.close_aligned());

    // Tab 和 CJK 字符按显示列计算。
    let brackets = parse("{\n\t(\n\t)\n}\n", "text");
    assert_eq!(guides(&brackets, 0..4)[1].cells, 4);
    let brackets = parse("{\n    中(\n    )\n}\n", "text");
    let guide = guides(&brackets, 0..4)[1];
    assert_eq!((guide.open_cells, guide.close_cells), (6, 4));
}

#[test]
fn single_line_pairs_only_get_a_horizontal_guide() {
    let brackets = parse("fn f() {}\n", "rust");
    // `pairs_in` 只给出多行括号对，单行括号对没有竖线。
    assert!(brackets.pairs_in(0..1).is_empty());
    // 光标在括号内时取这个单行括号对，它提供一条横线。
    let open = brackets
        .innermost_pair_at(0, 8)
        .expect("单行括号对也算激活对");
    let guide = brackets.guide(open).expect("有引导线");
    assert!(guide.single_line);
    assert_eq!(
        (guide.open, guide.close),
        (
            BracketPosition { line: 0, col: 7 },
            BracketPosition { line: 0, col: 8 }
        )
    );
    assert_eq!(
        brackets
            .guide(brackets.innermost_pair_at(0, 4).unwrap())
            .unwrap()
            .open
            .col,
        4
    );
}

#[test]
fn the_innermost_pair_around_the_cursor_is_active() {
    let brackets = parse("fn f() {\n    if x {\n        y();\n    }\n}\n", "rust");
    assert_eq!(
        brackets
            .guide(brackets.innermost_pair_at(2, 8).unwrap())
            .unwrap()
            .open
            .line,
        1
    );
    assert_eq!(
        brackets
            .guide(brackets.innermost_pair_at(0, 8).unwrap())
            .unwrap()
            .open
            .line,
        0
    );
    assert_eq!(brackets.innermost_pair_at(4, 1), None);
    // 闭括号本身仍算在括号对内。
    assert_eq!(
        brackets
            .guide(brackets.innermost_pair_at(4, 0).unwrap())
            .unwrap()
            .open
            .line,
        0
    );
}

#[test]
fn angle_brackets_do_not_pair() {
    assert_eq!(
        summary(&parse("a < b > c { d }\n", "text")),
        vec![
            (0, 10, '{', 0, Some((0, 14))),
            (0, 14, '}', 0, Some((0, 10))),
        ]
    );
}

/// 闭括号使其内未闭合的括号一并出栈时，这些括号内各行的缩进同样决定竖线所在的列。
#[test]
fn unclosed_brackets_inside_a_pair_count_toward_its_guide() {
    let brackets = parse("    {\n  (\n x\n    }\n", "text");
    let guides = brackets.pairs_in(0..4);
    assert_eq!(guides.len(), 1);
    assert_eq!((guides[0].open.line, guides[0].close.line), (0, 3));
    assert_eq!(guides[0].cells, 1, "第 2 行的缩进为 1 列");
}

#[test]
fn nesting_levels_keep_counting_past_six() {
    let brackets = parse("{\n{\n{\n{\n{\n{\n{\n}\n}\n}\n}\n}\n}\n}\n", "text");
    let levels: Vec<u32> = brackets
        .parsed()
        .into_iter()
        .filter(|bracket| bracket.open)
        .map(|bracket| bracket.level)
        .collect();
    assert_eq!(levels, [0, 1, 2, 3, 4, 5, 6]);
}

/// 一处编辑之后，未改动的后缀沿用上次的分析结果，结果与从头解析一致。
#[test]
fn an_edit_reuses_the_unchanged_suffix() {
    let language = crate::find("rust").unwrap();
    let before = "fn a() {\n    x();\n}\nfn b() {\n    y();\n}\n";
    let after = "fn a() {\n    x();\n    z;\n}\nfn b() {\n    y();\n}\n";
    let old = Rope::from_str(before);
    let mut brackets = Brackets::new(language, 4);
    brackets.update(
        &old,
        &context(language, 1, 0, None),
        &mut Highlighter::new(language),
    );
    let new = Rope::from_str(after);
    brackets.update(
        &new,
        &context(language, 2, 2, Some(3)),
        &mut Highlighter::new(language),
    );
    assert_eq!(summary(&brackets), summary(&parse(after, "rust")));

    // 在开头插入一个开括号：只重新分析插入的行，后面各行的层级整体加一。
    let old = Rope::from_str("a\nb\n");
    let mut brackets = Brackets::new(language, 4);
    brackets.update(
        &old,
        &context(language, 1, 0, None),
        &mut Highlighter::new(language),
    );
    let new = Rope::from_str("{\na\nb\n");
    brackets.update(
        &new,
        &context(language, 2, 0, Some(1)),
        &mut Highlighter::new(language),
    );
    assert_eq!(brackets.analyzed, 1);
    assert_eq!(summary(&brackets), vec![(0, 0, '{', 0, None)]);

    // 每次最多分析 2 行：分几次更新完成，中途又有改动（在中间打开块注释）时结果仍与从头解析
    // 一致，引导线的列也相同。
    let before = "fn a() {\n  if x {\n      y();\n  }\n}\nfn b() {\n    z();\n}\n";
    let after = "fn a() {\n  if x {\n/*    y();\n  }\n}\nfn b() {\n    z();\n}\n";
    let mut brackets = Brackets::new(language, 4);
    let mut highlighter = Highlighter::new(language);
    let mut step = |brackets: &mut Brackets, text: &Rope, context: ParseContext| {
        if brackets.revision() != context.revision {
            highlighter.invalidate_from(context.first_changed_line);
        }
        brackets.update(
            text,
            &ParseContext {
                budget: 2,
                ..context
            },
            &mut highlighter,
        );
        assert!(brackets.analyzed <= 2);
    };
    let old = Rope::from_str(before);
    step(&mut brackets, &old, context(language, 1, 0, None));
    step(&mut brackets, &old, context(language, 1, 0, None));
    assert!(brackets.pending());
    let new = Rope::from_str(after);
    step(&mut brackets, &new, context(language, 2, 2, Some(3)));
    while brackets.pending() {
        step(&mut brackets, &new, context(language, 2, 2, Some(3)));
    }
    let fresh = parse(after, "rust");
    assert_eq!(summary(&brackets), summary(&fresh));
    assert_eq!(guides(&brackets, 0..9), guides(&fresh, 0..9));
    let new = Rope::from_str(before);
    step(&mut brackets, &new, context(language, 3, 2, Some(3)));
    while brackets.pending() {
        step(&mut brackets, &new, context(language, 3, 2, Some(3)));
    }
    let fresh = parse(before, "rust");
    assert_eq!(summary(&brackets), summary(&fresh));
    assert_eq!(guides(&brackets, 0..9), guides(&fresh, 0..9));
}

#[test]
fn the_same_revision_changes_nothing() {
    let language = crate::find("rust").unwrap();
    let text = Rope::from_str("{\n}\n");
    let mut brackets = Brackets::new(language, 4);
    brackets.update(
        &text,
        &context(language, 7, 0, None),
        &mut Highlighter::new(language),
    );
    let before = summary(&brackets);
    brackets.update(
        &text,
        &context(language, 7, 0, None),
        &mut Highlighter::new(language),
    );
    assert_eq!(summary(&brackets), before);
}

/// 在大文件开头插入一个开括号时只重新分析插入的那一行。
#[test]
fn inserting_a_brace_at_the_start_only_analyzes_the_first_line() {
    let language = crate::find("rust").unwrap();
    let mut text = String::with_capacity(3 << 20);
    for _ in 0..33_000 {
        text.push_str("fn f() {\n    x();\n}\n");
    }
    let old = Rope::from_str(&text);
    let mut brackets = Brackets::new(language, 4);
    brackets.update(
        &old,
        &context(language, 1, 0, None),
        &mut Highlighter::new(language),
    );
    let mut inserted = String::with_capacity(text.len() + 2);
    inserted.push_str("{\n");
    inserted.push_str(&text);
    let new = Rope::from_str(&inserted);
    brackets.update(
        &new,
        &context(language, 2, 0, Some(1)),
        &mut Highlighter::new(language),
    );
    assert_eq!(brackets.analyzed, 1, "只分析插入的一行");
    assert_eq!(brackets.parsed().len(), 198_001);
    assert_eq!(brackets.parsed(), parse(&inserted, "rust").parsed());
}

/// 性能检查：在约 10 万行、10 万个括号对的文件开头插入一个 `{` 后，更新在一帧（约 16 ms）内
/// 完成。用 `cargo test --release` 运行才有意义；默认忽略，避免不同机器上误报。
#[test]
#[ignore]
fn inserting_a_brace_at_the_start_is_fast() {
    use std::time::Instant;

    let language = crate::find("rust").unwrap();
    let mut text = String::with_capacity(3 << 20);
    for _ in 0..33_000 {
        text.push_str("fn f() {\n    x();\n}\n");
    }
    let old = Rope::from_str(&text);
    let mut brackets = Brackets::new(language, 4);
    let start = Instant::now();
    brackets.update(
        &old,
        &context(language, 1, 0, None),
        &mut Highlighter::new(language),
    );
    eprintln!("首次解析：{:?}", start.elapsed());
    let _ = brackets.pairs_in(0..100);

    let mut inserted = String::with_capacity(text.len() + 2);
    inserted.push_str("{\n");
    inserted.push_str(&text);
    let new = Rope::from_str(&inserted);
    let start = Instant::now();
    brackets.update(
        &new,
        &context(language, 2, 0, Some(1)),
        &mut Highlighter::new(language),
    );
    let elapsed = start.elapsed();
    eprintln!("开头插入一个花括号后更新：{elapsed:?}");
    assert!(elapsed.as_millis() < 16, "{elapsed:?}");
}
