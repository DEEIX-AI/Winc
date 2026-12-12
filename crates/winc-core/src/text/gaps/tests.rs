//! 带虚拟宽度的列换算与自动换行的测试。

use ropey::Rope;

use super::*;
use crate::text::wrap::{breaks_gapped, cell_in_row_gapped};

/// 光标位置不含该列之前的虚拟宽度；字符绘制在虚拟宽度之后，制表位从虚拟宽度之后算起；点击
/// 虚拟内容落在其后字符的列上；三种换算的结果一致。
#[test]
fn gapped_cells_place_carets_before_the_gap() {
    let text = Rope::from_str("a\t中b");
    let line = text.slice(..);
    let chars: Vec<char> = line.chars().collect();
    // 第 1 列（制表符）之前 2 列，第 3 列（`b`）之前 3 列，行尾 4 列。
    let gaps = Gaps(&[(1, 2), (3, 3), (4, 4)]);
    let cells = prefix_cells_gapped(&chars, 4, gaps);
    // `a` 占 0；提示占 1..3，制表符从 3 排到制表位 4；`中` 占 4..6；提示占 6..9，`b` 占 9。
    assert_eq!(cells, [0, 1, 4, 6, 10]);
    for (col, &cell) in cells.iter().enumerate() {
        assert_eq!(col_to_cell_gapped(line, col, 4, gaps), cell, "列 {col}");
    }
    let layout = Gapped {
        rule: CellRule::plain(4),
        gaps,
    };
    for (cell, col) in [
        (0, 0),
        (1, 1),
        (2, 1),
        (3, 1),
        (5, 2),
        (6, 3),
        (8, 3),
        (9, 3),
        (10, 4),
        (20, 4),
    ] {
        assert_eq!(layout.cell_to_col(line, cell), col, "显示列 {cell}");
    }
    assert_eq!((gaps.at(3), gaps.at(2), gaps.before(4)), (3, 0, 5));
    assert_eq!(
        prefix_cells_gapped(&chars, 4, Gaps::NONE),
        crate::text::prefix_cells(&chars, 4)
    );
}

/// 虚拟宽度参与断行，且与其后的字符在同一段；段内位置与按整行计算的结果相符。
#[test]
fn gapped_breaks_keep_the_gap_with_the_next_char() {
    let text = Rope::from_str("let value = 1;");
    let chars: Vec<char> = text.chars().collect();
    let plain = breaks_gapped(&chars, 14, 4, Gaps::NONE);
    assert_eq!(plain.rows(), 1);
    // `value` 之后的提示占 5 列，`= 1;` 放不下，移到第二段，提示仍在第一段末尾的 `value` 之后。
    let gaps = Gaps(&[(9, 5)]);
    let wrapped = breaks_gapped(&chars, 14, 4, gaps);
    assert_eq!(wrapped.starts, [10]);
    // 提示记在 `value` 之后的空格上：空格与提示一起留在第一段。
    let line = text.slice(..);
    assert_eq!(cell_in_row_gapped(line, &wrapped, 9, 4, gaps), 9);
    assert_eq!(cell_in_row_gapped(line, &wrapped, 12, 4, gaps), 2);
    // 提示记在 `=` 上时，提示随 `=` 进入第二段，位于段首。
    let gaps = Gaps(&[(10, 5)]);
    let wrapped = breaks_gapped(&chars, 14, 4, gaps);
    assert_eq!(wrapped.starts, [10]);
    assert_eq!(cell_in_row_gapped(line, &wrapped, 10, 4, gaps), 0);
    assert_eq!(cell_in_row_gapped(line, &wrapped, 11, 4, gaps), 6);
}
