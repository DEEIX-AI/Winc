//! 图标的测试：左右翻转的图标是普通图标关于中心的镜像。

use super::*;

/// 返回图标笔画中离网格中线最近的一条竖线的位置。
fn middle_vertical(flip: bool) -> f32 {
    let (cx, cy) = (100.0, 60.0);
    let strokes = if flip {
        shape_flipped(Icon::Sidebar, (cx, cy), grid(FRAME), 0.0)
    } else {
        shape(Icon::Sidebar, (cx, cy), grid(FRAME), 0.0)
    };
    strokes
        .as_slice()
        .iter()
        .filter_map(|stroke| match *stroke {
            // 竖线：两端的 x 相同。
            Stroke::Line(x0, _, x1, _) if (x0 - x1).abs() < 0.01 => Some(x0),
            _ => None,
        })
        .min_by(|a, b| (a - cx).abs().total_cmp(&(b - cx).abs()))
        .expect("侧栏图标里有一条竖线")
}

#[test]
fn a_flipped_icon_is_the_mirror_of_the_normal_one() {
    let (cx, cy) = (100.0, 60.0);
    let mirror = |x: f32| 2.0 * cx - x;

    for icon in [Icon::Sidebar, Icon::SidebarCollapsed] {
        let normal = shape(icon, (cx, cy), grid(FRAME), 0.0);
        let flipped = shape_flipped(icon, (cx, cy), grid(FRAME), 0.0);
        assert_eq!(normal.as_slice().len(), flipped.as_slice().len());
        for (plain, turned) in normal.as_slice().iter().zip(flipped.as_slice()) {
            match (*plain, *turned) {
                (Stroke::Line(x0, y0, x1, y1), Stroke::Line(u0, v0, u1, v1)) => {
                    assert_eq!((u0, v0), (mirror(x0), y0));
                    assert_eq!((u1, v1), (mirror(x1), y1));
                }
                (Stroke::Circle(x, y, r), Stroke::Circle(u, v, s)) => {
                    assert_eq!((u, v, s), (mirror(x), y, r));
                }
                (Stroke::Arc(x, y, r, from, to), Stroke::Arc(u, v, s, start, end)) => {
                    assert_eq!((u, v, s), (mirror(x), y, r));
                    // 起止角换成 180° 减之后起点角仍小于终点角，圆弧的走向不变。
                    assert!((start - (PI - to)).abs() < 1e-4, "{start} {to}");
                    assert!((end - (PI - from)).abs() < 1e-4, "{end} {from}");
                    assert!(start < end);
                }
                _ => panic!("翻转前后笔画种类不同"),
            }
        }
    }
}

#[test]
fn the_flipped_sidebar_icon_puts_the_divider_on_the_right() {
    let (cx, _) = (100.0, 60.0);
    assert!(middle_vertical(false) < cx);
    assert!(middle_vertical(true) > cx);
}
