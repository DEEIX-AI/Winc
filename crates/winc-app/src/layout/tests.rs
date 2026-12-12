//! `layout` 的测试：折行时标点的处理。

use super::*;

#[test]
fn cards_mode_restores_panel_spacing() {
    let layout =
        Layout::compute_with_cards(1000.0, 700.0, 240.0, 1.0, (0.0, 0.0), 40.0, 26.0, 0.0, true);
    assert_eq!(layout.sidebar.x, 6.0);
    assert_eq!(layout.top_bar.x - layout.sidebar.right(), 6.0);
    assert_eq!(layout.window.right() - layout.top_bar.right(), 6.0);
}

/// 结束标点不放在行首，开始括号不留在行尾；每个字符按 1 个单位宽计算。
#[test]
fn wrapped_text_keeps_punctuation_with_its_neighbours() {
    for (text, width, lines) in [
        ("你好，世界。", 2.0, &["你", "好，", "世", "界。"][..]),
        ("运行（测试）完成", 3.0, &["运行", "（测", "试）完", "成"]),
        (
            "已开启「Python」插件",
            9.0,
            &["已开启", "「Python」插", "件"],
        ),
    ] {
        let wrapped = wrap::wrap_text(text, width, |s| s.chars().count() as f32);
        assert_eq!(wrapped, lines, "{text}");
    }
}

#[test]
fn main_panels_have_compact_spacing_and_a_wide_sidebar_grip() {
    let layout = Layout::compute(1000.0, 700.0, 240.0, 1.0, (0.0, 0.0), 40.0, 26.0, 0.0);
    assert_eq!(layout.sidebar.x, 1.0);
    assert_eq!(layout.sidebar.y, 1.0);
    assert_eq!(layout.top_bar.x - layout.sidebar.right(), 1.0);
    assert_eq!(layout.window.right() - layout.top_bar.right(), 1.0);
    assert_eq!(layout.status.y - layout.sidebar.bottom(), 1.0);
    assert!(layout.splitter.w >= 6.0);
}

#[test]
fn hidden_sidebar_leaves_only_the_outer_margin() {
    let layout = Layout::compute(1000.0, 700.0, 240.0, 0.0, (0.0, 0.0), 40.0, 26.0, 0.0);
    assert_eq!(layout.top_bar.x, 1.0);
    assert_eq!(layout.splitter.w, 0.0);
}
