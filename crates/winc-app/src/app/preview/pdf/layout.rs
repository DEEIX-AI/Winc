//! PDF 单页、双页和分页模式共用的页面布局。

use super::{GAP, MAX_PAGE_WIDTH, PAD, TWO_PAGE_MIN_WIDTH};
use cpui_render::Rect;
use winc_preview::pdf::PageSize;

/// 每行由左页和可选的右页组成。两页文档直接并排，三页起封面单独成行。
/// 横页单独成行，避免和竖页并排时过度缩小。
pub(super) fn page_rows(pages: &[PageSize], two_page: bool) -> Vec<(usize, Option<usize>)> {
    if !two_page || pages.len() <= 1 {
        return (0..pages.len()).map(|i| (i, None)).collect();
    }
    let is_wide = |i: usize| pages[i].width > pages[i].height * 1.1;
    let mut rows = Vec::with_capacity(pages.len());
    let mut i = 0;
    if pages.len() >= 3 {
        rows.push((0, None));
        i = 1;
    }
    while i < pages.len() {
        if i + 1 < pages.len() && !is_wide(i) && !is_wide(i + 1) {
            rows.push((i, Some(i + 1)));
            i += 2;
        } else {
            rows.push((i, None));
            i += 1;
        }
    }
    rows
}

/// 同一行的两页共用纵坐标。直接查相邻页，避免每帧为高亮缩略图重新分组。
pub(crate) fn spread_of(rects: &[Rect], page: usize) -> (usize, Option<usize>) {
    let Some(rect) = rects.get(page) else {
        return (page, None);
    };
    if page > 0 && rects[page - 1].y == rect.y {
        (page - 1, Some(page))
    } else {
        (
            page,
            rects
                .get(page + 1)
                .filter(|r| r.y == rect.y)
                .map(|_| page + 1),
        )
    }
}

/// 分页时只保留当前行的矩形，绘制、命中测试和缩放共用同一坐标系。
pub(super) fn isolate_row(rects: &mut [Rect], page: usize, height: f32) -> f32 {
    let (first, second) = spread_of(rects, page);
    let Some(left) = rects.get(first) else {
        return 0.0;
    };
    let h = second.map_or(left.h, |i| left.h.max(rects[i].h));
    let y = ((height - h) / 2.0).max(GAP);
    for (i, rect) in rects.iter_mut().enumerate() {
        if i == first || Some(i) == second {
            rect.y = y;
        } else {
            *rect = Rect::default();
        }
    }
    h + 2.0 * GAP
}

/// 各页在内容中的位置（逻辑像素，相对内容左上角），以及内容的宽度和高度。
///
/// 适宽按最宽行计算缩放比例，整页同时受视口高度限制。
/// 双页模式在正文宽度小于 [`TWO_PAGE_MIN_WIDTH`] 时回退到单列。
pub(super) fn page_rects_with(
    pages: &[PageSize],
    width: f32,
    height: f32,
    zoom: f32,
    fit_page: bool,
    two_page: bool,
) -> (Vec<Rect>, f32, f32) {
    let spread = two_page && width >= TWO_PAGE_MIN_WIDTH;
    let rows = page_rows(pages, spread);
    let has_pair = rows.iter().any(|&(_, b)| b.is_some());
    let gap_pad = if has_pair { GAP } else { 0.0 };
    let widest_row = rows
        .iter()
        .map(|&(a, b)| match b {
            Some(b) => pages[a].width + pages[b].width,
            None => pages[a].width,
        })
        .fold(0.0, f64::max)
        .max(1.0);
    let avail_w = (width - PAD * 2.0 - gap_pad).max(1.0);
    let pad_y = if fit_page && height > 0.0 { GAP } else { PAD };
    let row_gap = if fit_page && height > 0.0 { PAD } else { GAP };
    // 整页时较矮的横页也占满一屏，避免跳转到该页时露出下一行。
    let min_height = if fit_page && zoom >= 1.0 {
        (height - 2.0 * pad_y).max(0.0)
    } else {
        0.0
    };
    let scale = if fit_page && height > 0.0 {
        let tallest_row = rows
            .iter()
            .map(|&(a, b)| match b {
                Some(b) => pages[a].height.max(pages[b].height),
                None => pages[a].height,
            })
            .fold(0.0, f64::max)
            .max(1.0);
        let avail_h = (height - pad_y * 2.0).max(1.0);
        let scale_w = f64::from(avail_w) / widest_row;
        let scale_h = f64::from(avail_h) / tallest_row;
        scale_w.min(scale_h) * f64::from(zoom)
    } else {
        let max_w = if has_pair {
            MAX_PAGE_WIDTH * 2.0
        } else {
            MAX_PAGE_WIDTH
        };
        let shown = avail_w.clamp(1.0, max_w) * zoom;
        f64::from(shown) / widest_row
    };
    let max_content_row = rows
        .iter()
        .map(|&(a, b)| match b {
            Some(b) => ((pages[a].width + pages[b].width) * scale) as f32 + GAP,
            None => (pages[a].width * scale) as f32,
        })
        .fold(0.0, f32::max);
    let content = width.max(max_content_row + PAD * 2.0);
    let mut rects = vec![Rect::default(); pages.len()];
    let mut y = pad_y;
    for (a, b) in rows {
        let (wa, ha) = (
            (pages[a].width * scale) as f32,
            (pages[a].height * scale) as f32,
        );
        if let Some(b) = b {
            let (wb, hb) = (
                (pages[b].width * scale) as f32,
                (pages[b].height * scale) as f32,
            );
            let row_w = wa + GAP + wb;
            let x = (content - row_w) / 2.0;
            rects[a] = Rect::new(x, y, wa, ha);
            rects[b] = Rect::new(x + wa + GAP, y, wb, hb);
            y += ha.max(hb).max(min_height) + row_gap;
        } else {
            rects[a] = Rect::new((content - wa) / 2.0, y, wa, ha);
            y += ha.max(min_height) + row_gap;
        }
    }
    (rects, content, y - row_gap + pad_y)
}

#[cfg(test)]
mod tests {
    use super::super::PdfPreview;
    use super::*;

    fn portrait() -> PageSize {
        PageSize {
            width: 600.0,
            height: 800.0,
        }
    }

    fn landscape() -> PageSize {
        PageSize {
            width: 900.0,
            height: 600.0,
        }
    }

    #[test]
    fn two_page_rows_pair_two_page_doc_and_keep_cover_on_longer_doc() {
        let two = [portrait(), portrait()];
        assert_eq!(page_rows(&two, true), vec![(0, Some(1))]);

        let four = [portrait(), portrait(), portrait(), portrait()];
        assert_eq!(
            page_rows(&four, true),
            vec![(0, None), (1, Some(2)), (3, None)]
        );
        let (rects, ..) = page_rects_with(&four, 1200.0, 800.0, 1.0, false, true);
        assert_eq!(spread_of(&rects, 1), (1, Some(2)));
        assert_eq!(spread_of(&rects, 2), (1, Some(2)));
        assert_eq!(spread_of(&rects, 0), (0, None));
    }

    #[test]
    fn two_page_rows_isolate_landscape_pages() {
        let mixed = [portrait(), portrait(), landscape(), portrait(), portrait()];
        assert_eq!(
            page_rows(&mixed, true),
            vec![(0, None), (1, None), (2, None), (3, Some(4))]
        );
    }

    #[test]
    fn fit_page_constrains_height_and_two_page_falls_back_when_narrow() {
        let pages = [portrait(), portrait(), portrait()];
        let (fit_rects, _, _) = page_rects_with(&pages, 1200.0, 500.0, 1.0, true, false);
        assert!(fit_rects[0].h <= 500.0 - GAP * 2.0 + 0.01);

        let (wide_rects, _, _) = page_rects_with(&pages, 1200.0, 800.0, 1.0, false, true);
        assert!((wide_rects[1].y - wide_rects[2].y).abs() < 0.01);
        assert!(wide_rects[2].x > wide_rects[1].x + wide_rects[1].w);

        let (narrow_rects, _, _) = page_rects_with(&pages, 400.0, 800.0, 1.0, false, true);
        assert!(narrow_rects[2].y > narrow_rects[1].y + narrow_rects[1].h);
    }

    #[test]
    fn paged_view_scrolls_to_the_bottom_and_restores_the_active_page() {
        let pages = [portrait(), portrait(), portrait()];
        let mut pdf = PdfPreview::default();
        pdf.area = Rect::new(0.0, 0.0, 800.0, 500.0);
        pdf.paged = true;
        pdf.current = 2;
        let (rects, _) = pdf.lay_out(&pages, 800.0);
        assert!(pdf.scroll_in_row(2000.0));
        assert!(!pdf.scroll_in_row(1.0));
        assert_eq!(rects[2].bottom() - pdf.scroll, pdf.area.h - GAP);
        pdf.lay_out(&pages, 800.0);
        pdf.restore = pdf.place;
        pdf.current = 0;
        pdf.scroll = 0.0;
        pdf.lay_out(&pages, 800.0);
        assert_eq!(pdf.current, 2);
        assert!((pdf.scroll - pdf.max_scroll()).abs() < 0.01);
        pdf.lay_out(&pages[..1], 800.0);
        assert_eq!(pdf.current, 0);
    }

    #[test]
    fn fit_page_does_not_leak_next_page() {
        let pages = [portrait(), portrait(), portrait()];
        let vh = 600.0;
        let (rects, _, _) = page_rects_with(&pages, 1200.0, vh, 1.0, true, false);
        assert!((rects[0].h - (vh - GAP * 2.0)).abs() < 0.01);
        let scroll = (rects[1].y - GAP).max(0.0);
        // 整页模式定位到页首时不应露出下一页。
        assert!(rects[2].y - scroll >= vh - 0.01);
        let mixed = [portrait(), landscape(), portrait()];
        let (rects, ..) = page_rects_with(&mixed, 600.0, vh, 1.0, true, false);
        assert!(rects[2].y - rects[1].y >= vh - 0.01);
    }
}
