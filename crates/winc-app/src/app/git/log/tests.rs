//! 日志模块的测试：提交时间的显示和本地时间的换算，改动的文件按目录分组的排法。

use super::*;

/// 日志标签的标题，测试中与 [`log_title`] 在默认语言下的结果比较。
#[cfg(unix)]
pub(crate) const LOG_TITLE: &str = "Git 日志";

#[test]
fn local_text_converts_with_the_offset() {
    let at = naive_seconds("2026-10-26 14:32").unwrap() - 8 * 3600;
    assert_eq!(local_text(at, 8 * 3600), "2026-10-26 14:32");
    assert_eq!(local_text(at, 0), "2026-10-26 06:32");
    assert_eq!(civil_from_days(days_from_civil(2000, 2, 29)), (2000, 2, 29));
}

#[test]
fn civil_dates_round_trip() {
    for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (2026, 10, 26), (2026, 12, 31)] {
        assert_eq!(civil_from_days(days_from_civil(y, m, d)), (y, m, d));
    }
    assert_eq!(days_from_civil(1970, 1, 2), 1);
}

/// 当前文本的行号换算成 `HEAD` 中的行号：改动之后的按增减的行数平移，改动里的换成这段在
/// `HEAD` 中的开头，新加的行换成它前面的一行。
#[test]
fn caret_lines_map_back_to_head() {
    use super::filter::head_line;
    use winc_core::diff::LineHunk;
    // 第 2 行后插入两行（新 2..4），原第 6 行改成两行（旧 6..7，新 8..10）。
    let hunks = [
        LineHunk {
            old: 2..2,
            new: 2..4,
        },
        LineHunk {
            old: 6..7,
            new: 8..10,
        },
    ];
    assert_eq!(head_line(&hunks, 1), 1);
    assert_eq!(head_line(&hunks, 2), 1);
    assert_eq!(head_line(&hunks, 3), 1);
    assert_eq!(head_line(&hunks, 5), 3);
    assert_eq!(head_line(&hunks, 9), 6);
    assert_eq!(head_line(&hunks, 10), 7);
}

/// 分支面板拖到比默认宽度宽得多时写得下长分支名：宽度够时按请求的宽度排，超过上限按上限收住；
/// 详情并排时先让出列表和详情的最小宽度，上限随之降低。
#[test]
fn the_branch_panel_can_be_dragged_past_its_default_width() {
    let editor = Rect::new(0.0, 0.0, 1600.0, 800.0);
    // 详情收起时只需给提交列表留出最小宽度。
    let parts = log_parts(editor, (None, 0.0), (Some(1000.0), 1.0));
    assert_eq!(parts.branches_w, 1000.0);
    assert_eq!(parts.branches.w, 1000.0);
    // 超过上限的部分按上限收住。
    let parts = log_parts(editor, (None, 0.0), (Some(1400.0), 1.0));
    assert_eq!(parts.branches_w, 1000.0);
    // 详情并排时先让出列表和详情的最小宽度：1600 − 360 − 300。
    let parts = log_parts(editor, (Some(300.0), 1.0), (Some(1400.0), 1.0));
    assert_eq!(parts.branches_w, 940.0);
    // 更窄的编辑区只剩 `编辑区宽度 - 列表最小宽度 - 详情最小宽度`。
    let narrow = Rect::new(0.0, 0.0, 1200.0, 800.0);
    let parts = log_parts(narrow, (Some(300.0), 1.0), (Some(1400.0), 1.0));
    assert_eq!(parts.branches_w, 540.0);
}
