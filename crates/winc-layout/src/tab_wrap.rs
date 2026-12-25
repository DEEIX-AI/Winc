//! 多行标签栏的纯函数排版：整颗换行、行数上限、溢出折叠和激活标签可见性。

use cpui_render::Rect;
use winc_theme::{BUTTON, TAB_GAP, TAB_HEIGHT, TAB_INSET, TOP_BAR};

/// 新建按钮和「⌄」之间的间距（与单行模式一致）。
const LIST_GAP: f32 = 2.0;
/// 标签排版区域右端与固定新建按钮之间的间距（与单行模式一致）。
const NEW_TAB_GAP: f32 = 6.0;

/// 多行标签栏的一次排版结果。
#[derive(Debug, Clone, PartialEq)]
pub struct TabWrapLayout {
    /// 各可见行的外接矩形，供裁剪、命中和 Windows 客户区判定使用。
    pub view: Rect,
    /// 可见标签的 `(文档下标, 胶囊矩形)`，按从左到右、从上到下的绘制顺序排列；激活标签若被
    /// 上提则位于最后一个可见行的末尾。
    pub visible: Vec<(usize, Rect)>,
    /// 被折叠标签的文档下标，按文档顺序排列，不含激活标签。
    pub folded: Vec<usize>,
    /// 占用的行数（至少 1 行），标签栏总高为 `rows * TOP_BAR`。
    pub rows: usize,
    /// 首行右端的新建按钮矩形。
    pub new_tab: Rect,
    /// 存在被折叠标签时首行右端的「⌄」折叠入口矩形。
    pub list: Option<Rect>,
}

#[derive(Clone, Copy)]
struct RowGeom {
    first_x: f32,
    rest_x: f32,
    first_w: f32,
    rest_w: f32,
    y: f32,
}

impl RowGeom {
    fn row_w(&self, row: usize) -> f32 {
        if row == 0 { self.first_w } else { self.rest_w }
    }

    fn row_x(&self, row: usize) -> f32 {
        if row == 0 { self.first_x } else { self.rest_x }
    }
}

/// 把标签整颗贪心排成最多 `max_rows` 行，放不下的折叠。
///
/// 第 1 行的可用范围是 `first`（起点让开左端导航按钮），并从其宽度里预留首行右端固定的「新建」
/// （有折叠时连同「⌄」）按钮的位置，`first.right()` 是首行按钮列的右缘；第 2 行起各行的可用范围是
/// `rest`，左右都不为首行的按钮让位，直接占满该行宽。
///
/// 先按不预留「⌄」试算第 1 行宽度：放得下则确定不出现「⌄」；放不下则预留「⌄」后重算一次，保证
/// 「⌄」的出现与否在一帧内确定，不随绘制来回抖动。
///
/// 当前激活标签 `active`（下标按 `widths`）若落在被折叠部分，则从最后一个可见行末尾移出若干标签
/// 到折叠集，直到放得下激活标签并把它追加到该行末尾；其余可见标签的相对顺序不变，底层文档顺序
/// 由调用方保持不变。
pub fn wrap_tab_rows(
    widths: &[f32],
    first: Rect,
    rest: Rect,
    max_rows: usize,
    active: Option<usize>,
) -> TabWrapLayout {
    let max_rows = max_rows.max(1);
    let button_y = first.y + (TOP_BAR - BUTTON) / 2.0;
    let first_right = first.right();
    let plain_reserve = NEW_TAB_GAP + BUTTON;
    let list_reserve = 2.0 * BUTTON + LIST_GAP + NEW_TAB_GAP;

    if widths.is_empty() {
        return TabWrapLayout {
            view: Rect::new(
                first.x,
                first.y,
                (first.w - plain_reserve).max(0.0),
                TOP_BAR,
            ),
            visible: Vec::new(),
            folded: Vec::new(),
            rows: 1,
            new_tab: Rect::new(first_right - BUTTON, button_y, BUTTON, BUTTON),
            list: None,
        };
    }

    // 第一遍：第 1 行只为「新建」让位，不为「⌄」让位。放得下则确定不出现「⌄」。
    let plain_geom = RowGeom {
        first_x: first.x,
        rest_x: rest.x,
        first_w: (first.w - plain_reserve).max(0.0),
        rest_w: rest.w.max(0.0),
        y: first.y,
    };
    let packed = pack_rows(widths, plain_geom);
    if packed.len() <= max_rows {
        let (visible, row_count) = place_rows(&packed, widths, plain_geom);
        return TabWrapLayout {
            view: wrap_view(row_count, plain_geom),
            visible,
            folded: Vec::new(),
            rows: row_count,
            new_tab: Rect::new(first_right - BUTTON, button_y, BUTTON, BUTTON),
            list: None,
        };
    }

    // 第二遍：确定有折叠，首行预留「新建」和「⌄」后重排；第 2 行起仍用 `rest` 的满宽。
    let list_geom = RowGeom {
        first_w: (first.w - list_reserve).max(0.0),
        ..plain_geom
    };
    let packed = pack_rows(widths, list_geom);
    let rows = max_rows.min(packed.len()).max(1);
    let mut shown_rows: Vec<Vec<usize>> = packed[..rows].to_vec();
    let mut folded: Vec<usize> = packed[rows..].concat();

    if let Some(at) = active
        && at < widths.len()
        && let Some(pos) = folded.iter().position(|&i| i == at)
        && let Some(last) = shown_rows.last_mut()
    {
        folded.remove(pos);
        let last_w = list_geom.row_w(rows - 1);
        let active_w = widths[at].min(last_w).max(0.0);
        loop {
            let used = row_used_width(widths, last, last_w);
            if last.is_empty() || used + TAB_GAP + active_w <= last_w {
                break;
            }
            if let Some(victim) = last.pop() {
                folded.push(victim);
            }
        }
        last.push(at);
    }

    // 折叠菜单按文档顺序列出，且不重复。
    folded.sort_unstable();
    folded.dedup();

    let (visible, row_count) = place_rows(&shown_rows, widths, list_geom);
    let list_x = first_right - BUTTON;
    let new_tab_x = list_x - LIST_GAP - BUTTON;
    TabWrapLayout {
        view: wrap_view(row_count, list_geom),
        visible,
        folded,
        rows: row_count,
        new_tab: Rect::new(new_tab_x, button_y, BUTTON, BUTTON),
        list: Some(Rect::new(list_x, button_y, BUTTON, BUTTON)),
    }
}

/// 各可见行可用排版区域的外接矩形（比最宽一行的右端略窄或更宽都由各自行宽决定）。
fn wrap_view(rows: usize, geom: RowGeom) -> Rect {
    let count = rows.max(1);
    let min_x = (0..count)
        .map(|r| geom.row_x(r))
        .fold(f32::INFINITY, f32::min);
    let max_right = (0..count)
        .map(|r| geom.row_x(r) + geom.row_w(r))
        .fold(f32::NEG_INFINITY, f32::max);
    Rect::new(
        min_x,
        geom.y,
        (max_right - min_x).max(0.0),
        TOP_BAR * count as f32,
    )
}

/// 贪心把下标排入若干行；第 0 行宽 `first_w`，其余行宽 `rest_w`，每行至少放一个标签。
fn pack_rows(widths: &[f32], geom: RowGeom) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut used = 0.0_f32;
    for (i, &raw_w) in widths.iter().enumerate() {
        let row_w = geom.row_w(rows.len());
        let w = raw_w.min(row_w).max(0.0);
        if !current.is_empty() && used + TAB_GAP + w > row_w {
            rows.push(std::mem::take(&mut current));
            let next_w = raw_w.min(geom.rest_w).max(0.0);
            used = next_w;
            current.push(i);
        } else {
            used = if current.is_empty() {
                w
            } else {
                used + TAB_GAP + w
            };
            current.push(i);
        }
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}

/// 计算一行标签排开后的总宽度（不含行尾间距）。
fn row_used_width(widths: &[f32], row: &[usize], row_w: f32) -> f32 {
    if row.is_empty() {
        return 0.0;
    }
    let sum: f32 = row.iter().map(|&i| widths[i].min(row_w).max(0.0)).sum();
    sum + TAB_GAP * (row.len() - 1) as f32
}

/// 把各行下标换算成胶囊矩形；每行高 `TOP_BAR`，胶囊在其中按 `TAB_INSET` 偏移。
fn place_rows(rows: &[Vec<usize>], widths: &[f32], geom: RowGeom) -> (Vec<(usize, Rect)>, usize) {
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let row_w = geom.row_w(r);
        let mut x = geom.row_x(r);
        let top = geom.y + r as f32 * TOP_BAR + TAB_INSET;
        for &i in row {
            let w = widths[i].min(row_w).max(0.0);
            out.push((i, Rect::new(x, top, w, TAB_HEIGHT)));
            x += w + TAB_GAP;
        }
    }
    (out, rows.len().max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_row_wrap_folds_overflow_and_keeps_every_tab_once() {
        // 首行因左侧导航比后续行窄：first 宽 170、起点 x=40；第 2 行起用 rest 宽 240、起点 x=10。
        // 50px 宽的标签在每行放的数量不同，用于检验后续行确实向左右两端扩展。
        let widths = vec![50.0_f32; 15];
        let first = Rect::new(40.0, 6.0, 170.0, TOP_BAR);
        let rest = Rect::new(10.0, 6.0, 240.0, TOP_BAR);
        // 激活下标 12（排在靠后的行），测试它被上提到可见末行且不在折叠列表。
        let layout = wrap_tab_rows(&widths, first, rest, 2, Some(12));

        assert_eq!(layout.rows, 2);
        assert_eq!(layout.view.h, 2.0 * TOP_BAR);
        assert!(layout.list.is_some(), "有折叠标签时必须出现折叠入口");

        let mut seen: Vec<usize> = layout.visible.iter().map(|(i, _)| *i).collect();
        seen.extend(layout.folded.iter().copied());
        seen.sort_unstable();
        assert_eq!(seen, (0..15).collect::<Vec<_>>(), "每个标签恰好出现一次");

        let visible_ids: Vec<usize> = layout.visible.iter().map(|(i, _)| *i).collect();
        assert!(visible_ids.contains(&12), "激活标签必须保持可见");
        assert!(!layout.folded.contains(&12), "折叠菜单不重复列出激活标签");
        let others: Vec<usize> = visible_ids.iter().copied().filter(|&i| i != 12).collect();
        assert!(others.windows(2).all(|w| w[0] < w[1]));

        let (row0_x, row1_x, row0_right, row1_right) = {
            let mut row0_x = f32::INFINITY;
            let mut row1_x = f32::INFINITY;
            let mut row0_right = f32::NEG_INFINITY;
            let mut row1_right = f32::NEG_INFINITY;
            for &(_, rect) in &layout.visible {
                assert_eq!(rect.h, TAB_HEIGHT);
                assert!(
                    (layout.view.y..layout.view.bottom()).contains(&rect.y),
                    "所有胶囊都在多行区域内"
                );
                if (rect.y - (first.y + TAB_INSET)).abs() < 0.01 {
                    row0_x = row0_x.min(rect.x);
                    row0_right = row0_right.max(rect.right());
                } else {
                    row1_x = row1_x.min(rect.x);
                    row1_right = row1_right.max(rect.right());
                }
            }
            (row0_x, row1_x, row0_right, row1_right)
        };
        assert!((row0_x - first.x).abs() < 0.01, "首行从导航右侧起排");
        assert!(
            (row1_x - rest.x).abs() < 0.01,
            "第 2 行左端放开到整行左边界"
        );
        assert!(row1_right > row0_right, "第 2 行右端比首行更宽、向右扩展");

        let list = layout.list.unwrap();
        assert!((list.y + list.h / 2.0 - (first.y + TOP_BAR / 2.0)).abs() < 0.01);
        assert!(
            (list.right() - first.right()).abs() < 0.01,
            "折叠按钮在首行右端"
        );

        // 后续行宽度足够放下全部标签时，不出现折叠入口也不折叠任何标签。
        let wide = wrap_tab_rows(
            &widths,
            Rect::new(first.x, 6.0, 1200.0, TOP_BAR),
            Rect::new(0.0, 6.0, 1200.0, TOP_BAR),
            2,
            Some(0),
        );
        assert_eq!(wide.rows, 1);
        assert!(wide.list.is_none());
        assert!(wide.folded.is_empty());
        assert_eq!(wide.visible.len(), 15);
    }
}
