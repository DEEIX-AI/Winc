//! 终端历史行与选区的测试：行号映射、按词与按行复制、折叠后的显示行。

use super::*;
use winc_pty::protocol::Block;

fn tab_with(screen: &[&str], history: &[&str]) -> TermTab {
    let size = Size {
        cols: 20,
        rows: screen.len() as u16,
        width: 0,
        height: 0,
    };
    let mut tab = TermTab::new(1, size);
    let line = |s: &&str| Line {
        text: s.to_string(),
        ..Line::default()
    };
    tab.rows = screen.iter().map(line).collect();
    tab.history = (100, 100 + history.len() as u64);
    tab.store_history(100, history.iter().map(line).collect());
    tab
}

#[test]
fn new_output_keeps_a_scrolled_view_still() {
    let mut tab = tab_with(&["a", "b"], &["h1", "h2", "h3"]);
    tab.scroll = 2;
    let top = tab.top();
    tab.apply(Frame {
        cols: 20,
        rows: 2,
        scroll: 1,
        lines: vec![(1, Line::default())],
        history: (100, 104),
        ..Frame::default()
    });
    assert_eq!(tab.scroll, 3);
    assert_eq!(tab.top(), top);
}

#[test]
fn selection_edges_never_split_a_wide_character() {
    // 含组合字符和宽非词字符：组合字符不偏移列，宽字符按字、按词选都不会劈半。
    let mut tab = tab_with(&["a\u{0301}中，b"], &[]);
    let at = |x| tab.char_boundary(100, x);
    // 窄字符在半格处切换，负坐标夹到 0。
    assert_eq!(at(-0.5), 0);
    assert_eq!(at(0.4), 0);
    assert_eq!(at(0.6), 1);
    // 「中」占第 1、2 格，「，」占第 3、4 格：左半取起点，中点及右半取终点。
    assert_eq!(at(1.6), 1);
    assert_eq!(at(2.0), 3);
    assert_eq!(at(2.4), 3);
    assert_eq!(at(3.6), 3);
    assert_eq!(at(4.4), 5);
    // 超出内容末尾或行还没取回来时按单格四舍五入。
    assert_eq!(at(6.6), 7);
    assert_eq!(tab.char_boundary(99, 1.6), 2);
    // 双击落在宽非词字符「，」的任一半格都选中整字。
    for col in [3, 4] {
        let p = Point { line: 100, col };
        tab.selection = Some(Selection {
            anchor: p,
            head: p,
            unit: Unit::Word,
        });
        assert_eq!(tab.selected_cols(100), Some((3, 5)));
    }
}

#[test]
fn soft_wrapped_rows_copy_as_one_line() {
    let mut tab = tab_with(&["abcde", "fg"], &[]);
    tab.rows[0].wrapped = true;
    tab.select_all();
    assert_eq!(tab.selected_text().unwrap().unwrap(), "abcdefg");
}

#[test]
fn a_wide_character_wrapped_to_the_next_row_copies_without_the_filler() {
    use winc_pty::protocol::{Run, Style};

    // 「界」在上一行放不下而换到下一行：上一行末尾是带 `FILLER` 的占位空格。
    let mut tab = tab_with(&["abc ", "界d"], &[]);
    let filler = Style {
        attrs: Attrs(Attrs::FILLER),
        ..Style::default()
    };
    tab.rows[0].wrapped = true;
    tab.rows[0].runs = vec![
        Run {
            start: 0,
            style: Style::default(),
        },
        Run {
            start: 3,
            style: filler,
        },
    ];
    tab.select_all();
    assert_eq!(tab.selected_text().unwrap().unwrap(), "abc界d");
}

#[test]
fn lines_gone_from_the_scrollback_are_not_asked_for_again() {
    let mut tab = tab_with(&["x"], &["a", "b"]);
    // 选区从已经移除的第 90 行开始：只算还在的行，不去要第 90 行。
    tab.selection = Some(Selection {
        anchor: Point { line: 90, col: 0 },
        head: Point {
            line: 102,
            col: usize::MAX,
        },
        unit: Unit::Char,
    });
    assert_eq!(tab.selected_text().unwrap().as_deref(), Some("a\nb\nx"));
    // 缺的行取过一次还没有：跳过它们复制，不再要。
    tab.cache.remove(&101);
    assert_eq!(tab.selected_text(), Err((101, 102)));
    assert_eq!(tab.selected_text_lossy().as_deref(), Some("a\nx"));
}

#[test]
fn display_rows_and_lines_map_back_and_forth_with_folds() {
    let screen: Vec<String> = (0..6).map(|i| format!("s{i}")).collect();
    let history: Vec<String> = (0..30).map(|i| format!("h{i}")).collect();
    let screen: Vec<&str> = screen.iter().map(String::as_str).collect();
    let history: Vec<&str> = history.iter().map(String::as_str).collect();
    let mut tab = tab_with(&screen, &history);
    // 行号 100..136：三个块，第一个从回滚缓冲开头之前就开始了，第三个折到屏幕上。
    let block = |id, prompt, output, end| Block {
        id,
        prompt,
        command: prompt,
        output: Some(output),
        end: Some(end),
        exit: Some(0),
        ..Block::default()
    };
    tab.blocks = vec![
        block(1, 90, 95, 110),
        block(2, 110, 111, 120),
        block(3, 120, 121, 134),
    ];
    tab.folded = vec![1, 2, 3];
    let len = tab.display_len();
    // 136 行，藏起 (110-100-1) + (120-111-1) + (134-121-1) = 9 + 8 + 12 行。
    assert_eq!(len, 36 - 29);
    for d in 0..len {
        let row = tab.row_at(d).unwrap();
        assert_eq!(tab.display_of(row.line(&tab)), d, "{d} {row:?}");
    }
    assert_eq!(tab.row_at(len), None);
    // 折起的那一段里的任何一行都落在那一段的显示行上。
    assert_eq!(tab.display_of(125), tab.display_of(121));
    // 看最新输出时网格从后往前排，最后一行是屏幕最后一行。
    assert_eq!(tab.view().last(), Some(&ViewRow::Line(135)));
    // 翻到最上面再展开：第一行不动。
    tab.scroll = tab.max_scroll();
    let top = tab.top();
    tab.set_folded(2, false);
    assert_eq!(tab.top(), top);
}

#[test]
fn a_reflow_keeps_a_scrolled_view_near_the_same_content() {
    let history: Vec<String> = (0..40).map(|i| format!("h{i}")).collect();
    let history: Vec<&str> = history.iter().map(String::as_str).collect();
    let mut tab = tab_with(&["a", "b"], &history);
    tab.scroll = 20;
    // 变窄后回滚缓冲折成两倍的行：往上翻的行数按比例换算，不回到底部。
    tab.apply(Frame {
        cols: 10,
        rows: 2,
        full: true,
        history: (0, 80),
        ..Frame::default()
    });
    assert_eq!(tab.scroll, 40);

    // 回滚缓冲被清空时回到底部。
    tab.apply(Frame {
        cols: 10,
        rows: 2,
        full: true,
        history: (0, 0),
        ..Frame::default()
    });
    assert_eq!(tab.scroll, 0);
}

#[test]
fn pruning_keeps_the_selection_and_the_rows_near_the_view() {
    let lines = || -> Vec<Line> {
        let line = |i| Line {
            text: format!("h{i}"),
            ..Line::default()
        };
        (0..400).map(line).collect()
    };
    // 没有选区：取回的行只留网格附近的，远处的都移除。
    let mut tab = tab_with(&["a", "b"], &[]);
    tab.history = (100, 500);
    tab.store_history(100, lines());
    tab.prune();
    assert!(tab.cache.contains_key(&499) && !tab.cache.contains_key(&130));

    // 选区用到的行不移除，选区之外远离网格的行同样移除。
    let mut tab = tab_with(&["a", "b"], &[]);
    tab.history = (100, 500);
    let point = |line| Point { line, col: 0 };
    tab.selection = Some(Selection {
        anchor: point(150),
        head: point(120),
        unit: Unit::Char,
    });
    tab.store_history(100, lines());
    tab.prune();
    assert!((120..=150).all(|line| tab.cache.contains_key(&line)));
    assert!(!tab.cache.contains_key(&119) && !tab.cache.contains_key(&151));
    assert!(tab.cache.contains_key(&499));
}

#[test]
fn words_and_lines_are_selected_across_soft_wraps() {
    let mut tab = tab_with(&["see src/ver", "y/long/pa", "th.rs:3 ok", "next"], &[]);
    tab.rows[0].wrapped = true;
    tab.rows[1].wrapped = true;
    let p = |line, col| Point { line, col };
    // 双击折成三行的路径中间一行：整条路径选中。
    assert_eq!(tab.word_at(p(101, 2)), Some((p(100, 4), p(102, 7))));
    // 词在行内结束时不越过软换行。
    assert_eq!(tab.word_at(p(100, 1)), Some((p(100, 0), p(100, 3))));
    assert_eq!(tab.word_at(p(102, 8)), Some((p(102, 8), p(102, 10))));
    assert_eq!(tab.word_at(p(103, 1)), Some((p(103, 0), p(103, 4))));

    // 三击其中任意一行：折行连在一起的整条逻辑行选中，不带下一行。
    assert_eq!(tab.logical_rows(101), (100, 102));
    assert_eq!(tab.logical_rows(103), (103, 103));
    tab.selection = Some(Selection {
        anchor: p(101, 2),
        head: p(101, 2),
        unit: Unit::Line,
    });
    assert_eq!(
        tab.selected_text().unwrap().unwrap(),
        "see src/very/long/path.rs:3 ok"
    );
}
