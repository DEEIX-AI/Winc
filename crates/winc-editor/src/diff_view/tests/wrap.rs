//! 两侧宽度不同时的断行、滚动对齐与布局切换。

use super::*;

fn check_alignment(v: &DiffView, left: usize, right: usize) {
    let rows = [v.row_of(LEFT, left) as f64, v.row_of(RIGHT, right) as f64];
    let positions = [LEFT, RIGHT].map(|s| v.pos_of(s, rows[s]));
    assert_eq!(positions[LEFT], positions[RIGHT], "lines {left}, {right}");
    let map = v.unified_map();
    assert_eq!(
        map.aligned_pos(LEFT, rows[LEFT]),
        map.aligned_pos(RIGHT, rows[RIGHT])
    );
    for side in [LEFT, RIGHT] {
        assert_eq!(v.row_at(side, positions[side]), rows[side]);
    }
}

#[test]
fn an_empty_side_does_not_limit_the_other_sides_wrap_width() {
    let text = format!("{}\n", "a".repeat(60));
    for (old, new, side) in [("", text.as_str(), RIGHT), (text.as_str(), "", LEFT)] {
        let mut v = view(old, new);
        let mut widths = [8; 2];
        widths[side] = 30;
        assert!(v.set_wrap(Some((widths, 4))));
        assert!(!v.set_wrap(Some((widths, 4))));
        assert_eq!(v.breaks(side, 0).rows(), 2);
        assert_eq!(v.rows[side].len(), 2);
        assert_eq!(v.scroll_rows(), 2);
        assert_eq!(v.hunk_span(0), 0.0..2.0);
    }
}

#[test]
fn unchanged_lines_align_with_independent_wrap_widths() {
    let text = "abcdefghijklmnopqrstuvwx\nshort\nabcdefghijklmnopqrstuvwx\n";
    let mut v = view(text, text);
    v.set_wrap(Some(([8, 24], 4)));
    assert_eq!(v.rows[LEFT].len(), 7);
    assert_eq!(v.rows[RIGHT].len(), 3);
    assert_eq!(v.scroll_rows(), 7);
    for line in 0..=3 {
        check_alignment(&v, line, line);
    }
    // 行中间也可以反算滚动位置，右侧不会提前越过较窄左侧的后续段。
    for step in 0..28 {
        let pos = f64::from(step) / 4.0;
        for side in [LEFT, RIGHT] {
            assert!((v.pos_of(side, v.row_at(side, pos)) - pos).abs() < 1e-9);
        }
    }
    assert_eq!(v.hunk_at_pos(4.0), None);
}

#[test]
fn independent_wrapping_preserves_hunk_navigation_and_fold_alignment() {
    let common = "abcdefghijklmnopqrstuvwx\n".repeat(24);
    let old = format!("{common}old\n{common}deleted\n{common}");
    let new = format!("{common}new value\n{common}{common}");
    let mut v = view(&old, &new);
    v.set_wrap(Some(([8, 24], 4)));
    for expanded in [false, true] {
        if expanded {
            v.unfold_all(0);
        }
        for &(left, right) in &v.fold_rows {
            assert_eq!(v.pos_of(LEFT, left as f64), v.pos_of(RIGHT, right as f64));
        }
        for (h, change) in v.hunks.iter().enumerate() {
            let pos = v.hunk_pos(h);
            assert_eq!(v.hunk_at_pos(pos), Some(h));
            assert_eq!(v.hunk_at_pos(v.hunk_span(h).end + 1.0), Some(h));
            assert_eq!(v.row_at(LEFT, pos), v.hunk_rows[LEFT][h].start as f64);
            assert_eq!(v.row_at(RIGHT, pos), v.hunk_rows[RIGHT][h].start as f64);
            // 纯删除处右侧没有显示行，pos_of 按约定取改动开头；检查下一行的对应关系。
            check_alignment(&v, change.old.end + 1, change.new.end + 1);
        }
        check_alignment(&v, line_total(&v.old.text), line_total(&v.new.text));
    }
}

#[test]
fn switching_to_unified_and_back_restores_independent_widths() {
    let old = "abcdefghijklmnopqrstuvwx\nold\nabcdefghijklmnopqrstuvwx\n";
    let new = "abcdefghijklmnopqrstuvwx\nnew value\nabcdefghijklmnopqrstuvwx\n";
    let mut v = view(old, new);
    v.set_wrap(Some(([8, 24], 4)));
    let split_rows = v.rows.clone();
    let split_total = v.scroll_rows();
    v.set_unified(true);
    assert_eq!(v.wrap(LEFT), v.wrap(RIGHT));
    let mut equal = view(old, new);
    equal.set_wrap(Some(([8, 8], 4)));
    equal.set_unified(true);
    assert_eq!(v.rows, equal.rows);
    assert_eq!(v.scroll_rows(), equal.scroll_rows());
    for row in 0..v.scroll_rows() {
        assert_eq!(v.unified_row(row), equal.unified_row(row));
    }
    v.set_unified(false);
    assert_eq!(v.rows, split_rows);
    assert_eq!(v.scroll_rows(), split_total);
    v.set_wrap(None);
    assert_eq!(v.rows, view(old, new).rows);
}

#[test]
fn independent_wrapping_keeps_code_folds_and_cell_mapping() {
    let text = concat!(
        "fn main() {\n",
        "\tlet 消息 = \"很长的内容，用来检查不同宽度下的换行与光标位置\";\n",
        "    work();\n}\n",
    );
    let mut v = view(text, text);
    v.set_wrap(Some(([16, 48], 4)));
    for side in [LEFT, RIGHT] {
        let breaks = v.breaks(side, 1);
        for part in 0..breaks.rows() {
            let col = breaks.start_of(part);
            let row = v.row_of_col(side, 1, col);
            assert_eq!(row, v.row_of(side, 1) + part);
            let chars: Vec<_> = v.side(side).text.line(1).chars().collect();
            let cell = text::prefix_cells(&chars, 4)[col];
            assert_eq!(v.cell_in_row(side, row, breaks.indent_of(part)), cell);
        }
    }
    v.run_code_fold((LEFT, 0), crate::FoldCommand::Toggle, 0, 4);
    check_alignment(&v, 0, 0);
    check_alignment(&v, 4, 4);
    v.run_code_fold((LEFT, 0), crate::FoldCommand::UnfoldAll, 0, 4);
    check_alignment(&v, 2, 2);
    v.set_wrap(Some(([48, 16], 4)));
    check_alignment(&v, 2, 2);
    let mut next = view(text, text);
    next.inherit(&v);
    assert_eq!(next.rows, v.rows);
    assert_eq!(next.wrap(LEFT), v.wrap(LEFT));
}
