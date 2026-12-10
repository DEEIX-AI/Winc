//! 文件内查找与替换的测试：大小写折叠、字符偏移、跨行匹配、整词、回退到 `fancy-regex`，
//! 以及文档改动与结果达到上限之后继续搜索。

use super::*;
use crate::Command;

fn query(text: &str) -> Search {
    Search {
        query: text.into(),
        ..Default::default()
    }
}

#[test]
fn case_insensitive_and_wraps() {
    let doc = Document::from_text(DocumentId(1), "Foo foo\nFOO");
    let mut search = query("foo");
    search.update(&doc);
    assert!(search.is_complete());
    assert_eq!(search.matches(), &[(0, 3), (4, 7), (8, 11)]);
    assert_eq!(search.lines(), &[0, 1]);
    assert_eq!(search.next_from(5, false), Some((8, 11)));
    assert_eq!(search.next_from(9, false), Some((0, 3)));
    assert_eq!(search.next_from(4, true), Some((0, 3)));
    assert_eq!(search.next_from(0, true), Some((8, 11)));

    search.case_sensitive = true;
    search.update(&doc);
    assert_eq!(search.matches(), &[(4, 7)]);
}

#[test]
fn char_offsets_with_multibyte_text() {
    let doc = Document::from_text(DocumentId(1), "中文 abc 中文\n文");
    let mut search = query("文");
    search.update(&doc);
    assert_eq!(search.matches(), &[(1, 2), (8, 9), (10, 11)]);
    assert_eq!(search.matches_in(2, 10), &[(8, 9)]);
    assert_eq!(search.matches_in(0, 100).len(), 3);
    assert!(search.matches_in(3, 8).is_empty());

    let doc = Document::from_text(DocumentId(1), "ÄRGER ärger");
    let mut search = query("Ärger");
    search.update(&doc);
    assert_eq!(search.matches(), &[(0, 5), (6, 11)]);
}

#[test]
fn zero_width_anchors_include_crlf_and_the_final_empty_line() {
    let mut doc = Document::from_text(DocumentId(1), "中a\r\n\r\nx\n");
    let mut search = query("^");
    search.regex = true;
    search.update(&doc);
    assert_eq!(search.matches(), &[(0, 0), (4, 4), (6, 6), (8, 8)]);
    assert_eq!(search.lines(), &[0, 1, 2, 3]);

    search.query = "$".into();
    search.update(&doc);
    assert_eq!(search.matches(), &[(2, 2), (4, 4), (7, 7), (8, 8)]);
    assert_eq!(search.matches_in(0, 2), &[(2, 2)]);
    assert_eq!(search.matches_in(4, 4), &[(4, 4)]);
    assert_eq!(search.matches_in(8, 8), &[(8, 8)]);

    search.query = "^$".into();
    search.update(&doc);
    assert_eq!(search.matches(), &[(4, 4), (8, 8)]);
    assert_eq!(search.lines(), &[1, 3]);
    assert!(doc.filter_lines(Some(search.lines()), search.searched_lines()));
    assert_eq!((doc.line_of_row(0), doc.line_of_row(1)), (1, 3));
}

#[test]
fn zero_width_navigation_cycles_in_both_directions() {
    let doc = Document::from_text(DocumentId(1), "test\n1231\nsafas");
    let mut search = query("^");
    search.regex = true;
    search.update(&doc);
    let mut selection = Selection::point(0);
    for (backwards, expected) in [
        (false, 0),
        (false, 5),
        (false, 10),
        (false, 0),
        (true, 10),
        (true, 5),
        (true, 0),
    ] {
        let pos = search.navigation_start(selection, backwards);
        assert_eq!(search.next_from(pos, backwards), Some((expected, expected)));
        selection = Selection::point(expected);
    }
}

#[test]
fn zero_width_mode_changes_recompile_the_search() {
    let doc = Document::from_text(DocumentId(1), "x");
    let mut search = query("(?=x)");
    search.regex = true;
    search.update(&doc);
    assert_eq!(search.matches(), &[(0, 0)]);
    search.set_include_empty_matches(false);
    search.update(&doc);
    assert!(search.matches().is_empty());
    search.set_include_empty_matches(true);
    search.update(&doc);
    assert_eq!(search.matches(), &[(0, 0)]);
    assert!(
        TextSearch::new("(?=x)", true, false, true)
            .unwrap()
            .find_all("x")
            .is_empty()
    );
}

#[test]
fn no_early_wrap_while_incomplete() {
    let mut search = query("x");
    search.matches = vec![(10, 11), (50, 51)];
    search.total = 2;
    search.resume = Some(Resume {
        line: 3,
        pos: 60,
        ..Resume::default()
    });

    assert_eq!(search.total_matches(), 2);
    assert!(!search.is_complete());
    assert_eq!(search.next_from(20, false), Some((50, 51)));
    assert_eq!(search.next_from(55, false), None);
    assert_eq!(search.next_from(55, true), Some((50, 51)));
    // 断点是 60，早于 100：100 之前可能还有更近的匹配，不能绕回开头。
    assert_eq!(search.next_from(100, true), None);

    search.resume = None;
    assert_eq!(search.next_from(55, false), Some((10, 11)));
    assert_eq!(search.next_from(5, true), Some((50, 51)));
}

#[test]
fn the_frame_after_a_key_leaves_the_search_where_the_key_paused_it() {
    let doc = Document::from_text(DocumentId(1), &"x\n".repeat(1_000_000));
    let mut search = query("x");
    let frame = |search: &mut Search| {
        search.begin_frame();
        search.update(&doc);
        search.end_frame();
        search.searched_lines()
    };
    search.update(&doc);
    let paused = search.searched_lines();
    assert_eq!(frame(&mut search), paused);
    assert!(frame(&mut search) > paused);

    // 按键之后条件又变了：这一帧照常查找新的条件。
    search.update(&doc);
    search.query = "X".into();
    assert!(frame(&mut search) > 0);
}

#[test]
fn plain_text_folds_case_like_regex() {
    // 不区分大小写时，纯文本与正则按相同的 Unicode 简单大小写折叠：Σ、σ、ς 视为同一字母，
    // 开尔文符号视为 k，长 s（ſ）视为 s；İ、ß 没有一对一的折叠，因此不视为 i、ss。
    let text = "Σσς Kk K ſsS İi ß ss 中文 FOO";
    let doc = Document::from_text(DocumentId(1), text);
    for q in ["σ", "k", "s", "i", "ß", "中文 foo", "FOO", "a.b"] {
        let mut plain = query(q);
        plain.update(&doc);
        let mut regex = query(&regex::escape(q));
        regex.regex = true;
        regex.update(&doc);
        assert_eq!(plain.matches(), regex.matches(), "{q}");
    }

    let count = |q: &str| {
        let mut search = query(q);
        search.update(&doc);
        search.matches().len()
    };
    assert_eq!(count("σ"), 3);
    assert_eq!(count("k"), 3);
    assert_eq!(count("s"), 5);
    assert_eq!(count("i"), 1);
    assert_eq!(count("中文 foo"), 1);
    // 区分大小写的纯文本按字节直接查找，`FOO` 只与原文的大写形式匹配。
    let mut exact = query("FOO");
    exact.case_sensitive = true;
    exact.update(&doc);
    assert_eq!(exact.matches().len(), 1);
}

#[test]
fn newlines_in_a_regex_match_across_lines() {
    // 正则里含 `\n`、`\r`、`\W` 时跨行查找，`\n` 能匹配任意一种换行符。
    let doc = Document::from_text(DocumentId(1), "a\r\nb\nc\rd\nx");
    let mut search = query("a\\nb|b\\nc|c\\nd");
    search.regex = true;
    search.update(&doc);
    assert!(search.is_complete());
    assert_eq!(search.matches(), &[(0, 4), (5, 8)]);
    assert_eq!(search.lines(), &[0, 1, 2, 3]);

    // `^`、`$` 仍按行首、行尾匹配；`\W` 也能跨过换行；终点落在换行之后的匹配不计入下一行。
    let mut search = query("^d$|c\\Wd|x\\n?");
    search.regex = true;
    search.update(&doc);
    assert_eq!(search.matches(), &[(5, 8), (9, 10)]);
    let mut search = query("b\\n");
    search.regex = true;
    search.update(&doc);
    assert_eq!(search.matches(), &[(3, 5)]);
    assert_eq!(search.lines(), &[1]);

    // 替换时 `\n` 换成文档的换行符，分组引用同样展开。
    let mut doc = Document::from_text(DocumentId(1), "key\r\nvalue\r\nkey\r\nother");
    doc.line_ending = winc_core::LineEnding::CrLf;
    let mut search = query("(key)\\n(value)");
    search.regex = true;
    search.replacement = "$2\\n$1".into();
    assert_eq!(search.replace_all(&mut doc), Ok(1));
    assert_eq!(
        doc.text().rope().unwrap().to_string(),
        "value\r\nkey\r\nkey\r\nother"
    );
}

#[test]
fn whole_word() {
    let doc = Document::from_text(DocumentId(1), "foofoo foo foo_bar 中foo a->b");
    let mut search = query("foo");
    search.whole_word = true;
    search.update(&doc);
    // 「foofoo」中第二个 foo 的前一个字符是 o，不满足全字匹配的条件。
    assert_eq!(search.matches(), &[(7, 10)]);

    // 查询文字的两端不是单词字符时，该端不检查。
    search.query = "->".into();
    search.update(&doc);
    assert_eq!(search.matches(), &[(25, 27)]);

    search.query = "FOO".into();
    search.regex = true;
    search.update(&doc);
    assert_eq!(search.matches(), &[(7, 10)]);
}

#[test]
fn lookaround_and_backreferences_fall_back_to_fancy_regex() {
    let doc = Document::from_text(
        DocumentId(1),
        "price: $100, cost: $200\nfoo foo bar baz baz\n中文中文",
    );
    let found = |q: &str| {
        let mut search = query(q);
        search.regex = true;
        search.update(&doc);
        assert!(search.error().is_none(), "{q}: {:?}", search.error());
        search.matches().to_vec()
    };
    // 覆盖后顾、前瞻（含否定形式）、反向引用和长度不定的后顾；仍然不区分大小写。
    assert_eq!(found(r"(?<=\$)\d+"), [(8, 11), (20, 23)]);
    assert_eq!(found(r"(?<=PRICE: \$|cost: \$)\d+"), [(8, 11), (20, 23)]);
    assert_eq!(found(r"(?<=\w+: \$)2"), [(20, 21)]);
    assert_eq!(found(r"foo(?! bar)"), [(24, 27)]);
    assert_eq!(found(r"\b(\w+) \1\b"), [(24, 31), (36, 43)]);
    assert_eq!(found(r"(中文)\1"), [(44, 48)]);
    // 语法有误时，错误不能只是 `regex` 给出的「not supported」，应当带上 `fancy-regex` 的具体原因。
    let mut search = query(r"(?<=a");
    search.regex = true;
    search.update(&doc);
    assert!(search.error().is_some_and(|e| !e.contains("not supported")));

    // 含反向引用的查询在替换时同样展开分组引用，两个重复的词都换成第一个分组。
    let mut doc = Document::from_text(DocumentId(1), "foo foo bar baz baz");
    let mut search = query(r"(\w+) \1");
    search.regex = true;
    search.replacement = "$1".into();
    assert_eq!(search.replace_all(&mut doc), Ok(2));
    assert_eq!(doc.text().rope().unwrap().to_string(), "foo bar baz");
}

#[test]
fn regex_search() {
    let doc = Document::from_text(DocumentId(1), "fn main() {}\nFN Helper()\nlet x = 中文12;");
    let mut search = query(r"fn (\w+)\(");
    search.regex = true;
    search.update(&doc);
    assert_eq!(search.matches(), &[(0, 8), (13, 23)]);

    search.case_sensitive = true;
    search.update(&doc);
    assert_eq!(search.matches(), &[(0, 8)]);

    // 位置按字符偏移计，不按字节。
    search.query = r"\d+".into();
    search.update(&doc);
    assert_eq!(search.matches(), &[(35, 37)]);

    // 每个字符边界有一处空匹配，搜索也能正常结束。
    search.query = "z*".into();
    search.update(&doc);
    assert_eq!(search.matches().len(), doc.text().end_pos() + 1);
    assert!(search.matches().iter().all(|&(a, b)| a == b));
    assert!(search.is_complete());

    search.query = "(".into();
    search.update(&doc);
    assert!(search.error().is_some());
    assert!(search.matches().is_empty() && search.is_complete());

    search.query = "^let".into();
    search.update(&doc);
    assert!(search.error().is_none());
    assert_eq!(search.matches(), &[(25, 28)]);
}

#[test]
fn replace_current_then_all() {
    let mut doc = Document::from_text(DocumentId(1), "a = 1\nb = 2\nc = 3");
    let mut search = query("=");
    search.replacement = ":".into();

    // 选区不是匹配时不替换。
    assert_eq!(search.replace_current(&mut doc), Ok(false));

    doc.selection = Selection::new(2, 3);
    assert_eq!(search.replace_current(&mut doc), Ok(true));
    assert_eq!(doc.text().substring(0, 17), "a : 1\nb = 2\nc = 3");
    assert_eq!(doc.selection, Selection::point(3));

    assert_eq!(search.replace_all(&mut doc), Ok(2));
    assert_eq!(doc.text().substring(0, 17), "a : 1\nb : 2\nc : 3");

    // 全部替换是一次修改，撤销一次即可恢复。
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text().substring(0, 17), "a : 1\nb = 2\nc = 3");
}

#[test]
fn replacing_zero_width_anchors_inserts_and_can_be_undone() {
    let original = "甲\r\n\r\ny\n";
    for (pattern, pos, one, all) in [
        ("^", 0, ">甲\r\n\r\ny\n", ">甲\r\n>\r\n>y\n>"),
        ("$", 1, "甲>\r\n\r\ny\n", "甲>\r\n>\r\ny>\n>"),
    ] {
        let mut doc = Document::from_text(DocumentId(1), original);
        let mut search = query(pattern);
        search.regex = true;
        search.replacement = ">".into();
        search.update(&doc);
        let (start, end) = search.next_from(pos, false).unwrap();
        doc.selection = Selection::new(start, end);
        assert_eq!(search.replace_current(&mut doc), Ok(true));
        assert_eq!(doc.text().substring(0, 100), one);
        assert_eq!(doc.selection, Selection::point(pos + 1));
        doc.execute(Command::Undo, 10, 4);
        assert_eq!(doc.text().substring(0, 100), original);

        assert_eq!(search.replace_all(&mut doc), Ok(4));
        assert_eq!(doc.text().substring(0, 100), all);
        doc.execute(Command::Undo, 10, 4);
        assert_eq!(doc.text().substring(0, 100), original);
    }
}

#[test]
fn regex_replace_expands_groups_and_escapes() {
    let mut doc = Document::from_text(DocumentId(1), "key=value\nname=中文");
    let mut search = query(r"(\w+)=(\w+)");
    search.regex = true;
    search.replacement = r"$2 <- $1\t\\".into();
    assert_eq!(search.replace_all(&mut doc), Ok(2));
    assert_eq!(
        doc.text().substring(0, 100),
        "value <- key\t\\\n中文 <- name\t\\"
    );

    search.query = " <- ".into();
    search.regex = false;
    search.replacement = r"\n$1".into();
    assert_eq!(search.replace_all(&mut doc), Ok(2));
    // 纯文本模式不解析转义，替换文字原样插入。
    assert_eq!(
        doc.text().substring(0, 100),
        "value\\n$1key\t\\\n中文\\n$1name\t\\"
    );

    search.query = "key".into();
    search.regex = true;
    search.replacement = r"a\nb".into();
    assert_eq!(search.replace_all(&mut doc), Ok(1));
    assert!(doc.text().substring(0, 100).contains("$1a\nb\t"));
}

#[test]
fn replace_all_expands_backslash_groups_only_in_regex_mode() {
    let mut doc = Document::from_text(DocumentId(1), "Hello World\r\nTest 2");
    doc.line_ending = winc_core::LineEnding::CrLf;
    let mut search = query(r"(?<first>\w+)\s(\w+)");
    search.regex = true;
    search.replacement = r"\2 \10 [\0] \\1 \9 $2 ${first} <$9>\n\t".into();
    assert_eq!(search.replace_all(&mut doc), Ok(2));
    assert_eq!(
        doc.text().substring(0, 200),
        "World Hello0 [Hello World] \\1 \\9 World Hello <>\r\n\t\r\n\
         2 Test0 [Test 2] \\1 \\9 2 Test <>\r\n\t"
    );

    search.query = "World".into();
    search.regex = false;
    search.replacement = r"\1 \\1".into();
    assert_eq!(search.replace_all(&mut doc), Ok(3));
    assert!(doc.text().substring(0, 200).starts_with(r"\1 \\1 Hello0"));
}

#[test]
fn replacing_after_a_query_change_restarts_the_search() {
    let mut doc = Document::from_text(DocumentId(1), "foo bar");
    let mut search = query("foo");
    search.update(&doc);
    assert_eq!(search.matches(), &[(0, 3)]);
    // 更换查询后直接替换（选区不是匹配，因此不替换）：下次更新按新查询从头搜索。
    search.query = "bar".into();
    assert_eq!(search.replace_current(&mut doc), Ok(false));
    search.update(&doc);
    assert_eq!(search.matches(), &[(4, 7)]);
}

/// 一直搜索到底（每次 `update` 只搜一个时间片）。
fn search_all(search: &mut Search, doc: &Document) {
    search.update(doc);
    while !search.is_complete() {
        search.update(doc);
    }
}

#[test]
fn line_start_matches_count_beyond_the_cap() {
    let line = "x\n";
    let text = line.repeat(29_999);
    let doc = Document::from_text(DocumentId(1), &text);
    let mut search = query("^");
    search.regex = true;
    search_all(&mut search, &doc);
    assert_eq!(search.matches().len(), MAX_MATCHES);
    assert!(search.exceeds_match_limit());
    assert_eq!(search.searched_lines(), MAX_MATCHES);
    assert_eq!(search.total_matches(), 30_000);
    let last = (MAX_MATCHES - 1) * line.len();
    assert_eq!(search.matches().last(), Some(&(last, last)));
}

#[test]
fn joined_matches_count_and_replace_beyond_the_cap() {
    let text = "中\r\nx\n".repeat(MAX_MATCHES * 2);
    let mut doc = Document::from_text(DocumentId(1), &text);
    let mut search = query("中\nx");
    search_all(&mut search, &doc);
    assert_eq!(search.total_matches(), MAX_MATCHES * 2);
    assert_eq!(search.matches().len(), MAX_MATCHES);
    assert_eq!(search.matches()[MAX_MATCHES - 1], (49_995, 49_999));
    assert_eq!(search.searched_lines(), MAX_MATCHES * 2);
    search.replacement = "-".into();
    assert_eq!(search.replace_all(&mut doc), Ok(MAX_MATCHES * 2));
    assert_eq!(
        doc.text().substring(0, usize::MAX),
        "-\n".repeat(MAX_MATCHES * 2)
    );
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text().substring(0, usize::MAX), text);
}

#[test]
fn replace_all_covers_every_match_beyond_the_window() {
    let count = MAX_MATCHES * 2 + 1;
    let text = "a b\n".repeat(count);
    let mut doc = Document::from_text(DocumentId(1), &text);
    let mut search = query("a");
    search_all(&mut search, &doc);
    assert!(search.exceeds_match_limit());
    search.replacement = "xy".into();
    assert_eq!(search.replace_all(&mut doc), Ok(count));
    assert_eq!(doc.text().substring(0, usize::MAX), "xy b\n".repeat(count));
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text().substring(0, usize::MAX), text);
}

#[test]
fn replace_all_stops_beyond_the_replace_limit() {
    let text = "a\n".repeat(MAX_REPLACE_ALL + 1);
    let mut doc = Document::from_text(DocumentId(1), &text);
    let mut search = query("a");
    search_all(&mut search, &doc);
    assert_eq!(
        search.replace_all(&mut doc),
        Err(t!("editor-replace-all-too-many"))
    );
    assert_eq!(doc.text().substring(0, usize::MAX), text);
}

#[test]
fn edits_keep_the_matches_above_them() {
    let text: String = (0..500).map(|i| format!("foo {i} foo\n")).collect();
    let mut doc = Document::from_text(DocumentId(1), &text);
    let mut search = query("foo");
    search_all(&mut search, &doc);
    let revision = doc.revision;
    // 在第 300 行插入一处、在第 400 行删除一处：之前的结果保留，之后的从第 300 行继续搜索。
    for (line, insert) in [(300, "foo "), (400, "")] {
        let at = doc.text().line_start(line);
        let to = if insert.is_empty() { at + 4 } else { at };
        doc.set_selections(vec![Selection::new(at, to)], 0);
        doc.execute(Command::Insert(insert.into()), 10, 4);
    }
    assert_eq!(doc.unchanged_lines_since(revision), 300);
    search.update(&doc);
    assert!(search.matches().len() >= 600, "更改之上的结果还在");
    search_all(&mut search, &doc);
    let mut fresh = query("foo");
    search_all(&mut fresh, &doc);
    assert_eq!(search.matches(), fresh.matches());
    assert_eq!(search.lines(), fresh.lines());
}

#[test]
fn edits_below_the_saved_matches_update_the_count() {
    // 保存的范围用完后，改动仍需更新匹配总数。
    let text = "x\n".repeat(MAX_MATCHES + 50);
    let mut doc = Document::from_text(DocumentId(1), &text);
    let mut search = query("x");
    search_all(&mut search, &doc);
    assert!(search.exceeds_match_limit());
    let at = doc.text().line_start(MAX_MATCHES + 40);
    doc.set_selections(vec![Selection::point(at)], 0);
    doc.execute(Command::Insert("y".into()), 10, 4);
    search_all(&mut search, &doc);
    assert_eq!(search.searched_lines(), MAX_MATCHES);
    let mut fresh = query("x");
    search_all(&mut fresh, &doc);
    assert_eq!(search.matches(), fresh.matches());
}

/// 回归：正则回溯超过上限时，那一行按没有匹配处理，计数和「全部替换」都当作结果完整。
#[test]
fn regex_backtracking_limits_are_reported() {
    let mut doc = Document::from_text(DocumentId(1), &format!("{}bc\naac", "a".repeat(40)));
    // 反向引用把它交给 `fancy-regex`；第一行有 `c`，整块预查放行，`(a|aa)+` 在那一行上的
    // 回溯次数随长度指数增长。
    let mut search = query(r"(a|aa)+\1c");
    search.regex = true;
    search.update(&doc);
    assert!(search.is_complete());
    assert_eq!(search.matches(), &[(43, 46)]);
    assert!(search.gave_up() && !search.exceeds_match_limit());
    search.replacement = "x".into();
    assert_eq!(
        search.replace_all(&mut doc),
        Err(t!("editor-replace-all-gave-up"))
    );
    // 查询变了，从头查找，标记随之清除。
    search.query = "aac".into();
    search.regex = false;
    search.update(&doc);
    assert!(!search.gave_up());
    assert_eq!(search.matches(), &[(43, 46)]);
}

/// 等待窗口填充并重试同一跳转，直到找到匹配或确认没有结果。
fn navigate(
    search: &mut Search,
    doc: &Document,
    pos: usize,
    backwards: bool,
) -> Option<(usize, usize)> {
    loop {
        let found = search.next_from(pos, backwards);
        if found.is_some() || search.is_complete() {
            return found;
        }
        while !search.is_complete() {
            search.update(doc);
        }
    }
}

#[test]
fn navigation_moves_the_window_and_wraps() {
    let mut doc = Document::from_text(DocumentId(1), &"中x\n".repeat(30_001));
    let mut search = query("^");
    search.regex = true;
    search_all(&mut search, &doc);
    for (pos, backwards, index) in [
        (29_998, false, 10_000),
        (30_000, true, 9_999),
        (90_003, false, 30_001),
        (90_004, false, 0),
        (0, true, 30_001),
        (90_003, true, 30_000),
        (0, false, 0),
        (0, true, 30_001),
    ] {
        let point = index * 3;
        assert_eq!(
            navigate(&mut search, &doc, pos, backwards),
            Some((point, point))
        );
        assert_eq!(search.current, Some(index));
        assert_eq!(search.current_match(), Some((point, point)));
        assert!(search.matches().len() <= MAX_MATCHES);
        assert_eq!(search.lines().len(), MAX_MATCHES);
        assert_eq!(search.lines().last(), Some(&(MAX_MATCHES - 1)));
        assert_eq!(search.searched_lines(), MAX_MATCHES);
        assert_eq!(search.total_matches(), 30_002);
    }
    doc.set_primary(Selection::point(0));
    doc.execute(Command::Insert("x\n".into()), 10, 4);
    search_all(&mut search, &doc);
    assert_eq!(search.base, 0);
    assert_eq!(search.current, None);
    assert_eq!(search.total_matches(), 30_003);
    assert_eq!(&search.matches()[..3], &[(0, 0), (2, 2), (5, 5)]);
}

#[test]
fn joined_navigation_refills_at_document_char_offsets() {
    let doc = Document::from_text(DocumentId(1), &"中\r\nx\n".repeat(20_001));
    let mut search = query("中\nx");
    search_all(&mut search, &doc);
    assert_eq!(
        navigate(&mut search, &doc, 0, true),
        Some((100_000, 100_004))
    );
    assert_eq!(search.current, Some(20_000));
    assert_eq!(navigate(&mut search, &doc, 100_004, false), Some((0, 4)));
    assert_eq!(search.current, Some(0));
}

#[test]
fn visible_range_refills_without_changing_the_current_match_or_filter() {
    let doc = Document::from_text(DocumentId(1), &"x\n".repeat(30_000));
    let mut search = query("x");
    search_all(&mut search, &doc);
    assert_eq!(search.next_from(0, false), Some((0, 1)));

    search.follow_visible_range(49_998, 50_004);
    assert!(search.is_counted());
    assert!(!search.is_complete());
    search_all(&mut search, &doc);
    assert_eq!(
        search.matches_in(49_998, 50_004),
        &[(49_998, 49_999), (50_000, 50_001), (50_002, 50_003)]
    );
    assert_eq!(search.current, Some(0));
    assert_eq!(search.current_match(), Some((0, 1)));
    assert_eq!(search.lines().last(), Some(&(MAX_MATCHES - 1)));
    assert_eq!(search.searched_lines(), MAX_MATCHES);

    search.follow_visible_range(49_998, 50_004);
    assert!(search.is_complete());
    search.follow_visible_range(0, 10);
    search_all(&mut search, &doc);
    assert_eq!(search.base, 0);
    assert_eq!(search.matches_in(0, 10).len(), 5);
}

/// 含换行符的纯文本查询：`\r\n` 和 `\n` 的行都能匹配，一处匹配跨过换行；替换文字中的换行符按
/// 文档的换行符写入。
#[test]
fn a_query_with_line_breaks_matches_any_line_ending() {
    let mut doc = Document::from_text(DocumentId(1), "x\r\nfoo\r\nBar\r\ny\nfoo\nbar\nz");
    doc.line_ending = winc_core::LineEnding::CrLf;
    let mut search = query("foo\nbar");
    search.update(&doc);
    assert!(search.is_complete());
    assert_eq!(search.matches(), &[(3, 11), (15, 22)]);
    assert_eq!(search.lines(), &[1, 2, 4, 5]);

    search.replacement = "1\n2".into();
    assert_eq!(search.replace_all(&mut doc), Ok(2));
    assert_eq!(
        doc.text().rope().unwrap().to_string(),
        "x\r\n1\r\n2\r\ny\n1\r\n2\nz"
    );
}
