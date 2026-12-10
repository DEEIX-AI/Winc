//! 图标在物理像素网格上的摆放：让图标里的横线与竖线落在整数物理像素上，边缘不再发虚。
//!
//! CPUI 的图标集后续会提供同样的接口，届时本模块整体删除，改用它的实现。

use cpui_icons::{GRID, Shape, Shapes};

/// 一个图标的笔画数上限。
const MAX_STROKES: usize = 40;

/// 图标可以取的大小（相对原大小的倍数），按与原大小的接近程度排列。
const SIZES: &[f32] = &[1.0, 0.99, 1.01, 0.98, 1.02];

/// 图标内沿一个方向的一条直线：在网格上的位置与长度。
type Stem = (f32, f32);

/// 图标在一个方向上的全部直线。
#[derive(Clone, Copy)]
struct Stems {
    items: [Stem; MAX_STROKES],
    len: usize,
}

impl Stems {
    fn push(&mut self, stem: Stem) {
        if let Some(slot) = self.items.get_mut(self.len) {
            *slot = stem;
            self.len += 1;
        }
    }

    /// 返回在 `room` 范围内、不超过半个像素的位移，以及位移后剩余的模糊量。
    ///
    /// 笔宽为 `width`，网格每格 `unit` 个物理像素，网格原点在整数像素上；位移使这些直线的边缘
    /// 尽量落在整数像素上。
    fn place(&self, unit: f32, width: f32, room: (f32, f32)) -> (f32, f32) {
        let stems = &self.items[..self.len];
        // 笔画两条边各自留下的半透明像素量。
        let blur = |at: f32| {
            let part = |edge: f32| (edge - edge.floor()) * (edge.ceil() - edge);
            part(at - width / 2.0) + part(at + width / 2.0)
        };
        let left = |by: f32| -> f32 {
            let each = stems
                .iter()
                .map(|&(at, length)| length * blur(at * unit + by));
            each.sum()
        };
        // 模糊量在某条边正好落到整数像素时最小，因此只试这些位移。
        let mut best = (0.0f32, left(0.0));
        for &(at, _) in stems {
            for edge in [at * unit - width / 2.0, at * unit + width / 2.0] {
                let by = edge.round() - edge;
                if by < room.0 || by > room.1 {
                    continue;
                }
                let blurred = left(by);
                let nearer = blurred < best.1 + 1e-3 && by.abs() < best.0.abs();
                if blurred < best.1 - 1e-3 || nearer {
                    best = (by, blurred);
                }
            }
        }
        best
    }
}

/// 图标的摆放：大小与位移。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Placement {
    /// 图标的大小，相对原大小的倍数：1，或在 0.98 到 1.02 之间。
    pub scale: f32,
    /// 图标左上角相对原位置的位移，单位为物理像素。
    pub offset: (f32, f32),
}

/// 返回图标 `shapes` 的摆放：图标边长 `side` 个物理像素，左上角在整数像素上，笔宽 `width`
/// 个物理像素，使直线的边缘尽量落在整数像素上。
///
/// 位移不超过半个像素，大小的变化不超过 2% 且不超过一个像素；描出的笔画不越出图标的方框。
pub(super) fn placement(shapes: &Shapes, side: f32, width: f32) -> Placement {
    let none = Stems {
        items: [(0.0, 0.0); MAX_STROKES],
        len: 0,
    };
    let [mut across, mut down] = [none; 2];
    let mut dots = [none; 2];
    // 图形在网格上横向与纵向的范围；曲线按其整圆计。
    let mut reach = [(f32::MAX, f32::MIN); 2];
    let mut extend = |x: f32, y: f32| {
        for (axis, v) in reach.iter_mut().zip([x, y]) {
            *axis = (axis.0.min(v), axis.1.max(v));
        }
    };
    for shape in shapes {
        match *shape {
            Shape::Line { from, to } => {
                extend(from.0, from.1);
                extend(to.0, to.1);
                // 曲线只在转折处贴着网格，因此由直线决定位置。
                if from.0 == to.0 {
                    across.push((from.0, (to.1 - from.1).abs()));
                }
                if from.1 == to.1 {
                    down.push((from.1, (to.0 - from.0).abs()));
                }
            }
            // 一个像素左右的圆点：不落在像素中心就会摊到几个像素上。
            Shape::Circle { center, radius }
                if (width * GRID / side + 2.0 * radius) * side <= 1.5 * GRID =>
            {
                extend(center.0, center.1);
                dots[0].push((center.0, 1.0));
                dots[1].push((center.1, 1.0));
            }
            Shape::Circle { center, radius } | Shape::Arc { center, radius, .. } => {
                extend(center.0 - radius, center.1 - radius);
                extend(center.0 + radius, center.1 + radius);
            }
        }
    }
    // 某个方向没有直线时，按圆点定位，与一像素宽的线一样落在像素中心。
    let mut widths = [width; 2];
    for ((stems, dots), width) in [&mut across, &mut down]
        .into_iter()
        .zip(dots)
        .zip(&mut widths)
    {
        if stems.len == 0 && dots.len > 0 {
            (*stems, *width) = (dots, 1.0);
        }
    }
    let mut best = (1.0, (0.0, 0.0), f32::MAX);
    // 无论图标多大，放大或缩小都不超过一个像素。
    for size in SIZES
        .iter()
        .copied()
        .filter(|s| (s - 1.0).abs() * side <= 1.0)
    {
        let unit = size * side / GRID;
        // 以图标中心为基准缩放。
        let inset = (1.0 - size) * side / 2.0;
        let place = |stems: &Stems, (from, to): (f32, f32), wide: f32| {
            let mut moved = *stems;
            for stem in &mut moved.items[..moved.len] {
                stem.0 += inset / unit;
            }
            // 笔画不越出图标的方框；笔宽 `width` 是 `side` 下的值，随图标缩放。
            let half = width * GRID / side / 2.0;
            let low = -((from - half) * unit + inset);
            let high = side - ((to + half) * unit + inset);
            moved.place(unit, wide, (low.min(0.0), high.max(0.0)))
        };
        let (x, blur_x) = place(&across, reach[0], widths[0]);
        let (y, blur_y) = place(&down, reach[1], widths[1]);
        // 换一种大小必须有明显收益。
        if blur_x + blur_y < best.2 * 0.9 {
            best = (size, (x + inset, y + inset), blur_x + blur_y);
        }
    }
    Placement {
        scale: best.0,
        offset: best.1,
    }
}

#[cfg(test)]
mod tests {
    use cpui_icons::IconName;

    use super::*;

    #[test]
    fn a_straight_line_gets_an_edge_on_a_whole_pixel() {
        // 笔宽 1.25 逻辑像素，在 100%、125%、150%、200% 缩放下，边长 16 逻辑像素的减号。
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let (side, width) = (16.0 * scale, 1.25 * scale);
            let place = placement(&IconName::Minus.shapes(), side, width);
            let y = place.offset.1 + 12.0 * place.scale * side / GRID;
            let whole = |edge: f32| (edge - edge.round()).abs() < 1e-3;
            assert!(
                whole(y - width / 2.0) || whole(y + width / 2.0),
                "×{scale}: 线在 {y}"
            );
        }
    }
}
