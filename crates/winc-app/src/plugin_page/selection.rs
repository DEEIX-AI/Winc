//! 沿已排好的行定位文本。按下时记录容器路径，拖动时只访问该路径和指针附近的文字。

use super::*;
use crate::app::plugins::pages::PluginPage;
use crate::app::preview::markdown::laid::line_box;
use cpui_render::{Direction, FontSystem};
use std::ops::Range;
use winc_typeset::Item;

/// 指针与文字的对应方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Aim {
    /// 离指针最近的字符边界。
    Near,
    /// 指针须在文字上，取最近的字符边界。
    Edge,
    /// 指针须在文字上，取所在字符的起点。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Char,
}

impl PageRow {
    /// 当前行所属节点的选区，位置为原文字节偏移。
    pub(crate) fn selected(&self, page: &PluginPage) -> Option<Range<usize>> {
        let selection = page.view.selection.as_ref()?;
        (selection.target == *self.target.as_ref()?).then(|| selection.range())
    }

    fn offset(&self, pick: &mut Pick<'_>, x: f32, y: f32) -> Option<usize> {
        let size = pick.size;
        let index = |top: f32, line: f32, len: usize| {
            Some((((y - top) / line).floor().max(0.0) as usize).min(len.checked_sub(1)?))
        };
        let caret = |font, text: &str, left| {
            if pick.strict && (x < left || x > left + pick.fonts.measure(font, text)) {
                return None;
            }
            if pick.hover {
                return (!text.is_empty()).then_some(0);
            }
            let dir = Direction::of(text);
            let at = pick.fonts.index_at(font, text, dir, x - left);
            if pick.under
                && let Some(before) = text[..at].chars().next_back()
            {
                let start = at - before.len_utf8();
                let side = |at| pick.fonts.caret_x(font, text, dir, at) <= x - left;
                if side(start) != side(at) {
                    return Some(start);
                }
            }
            Some(at)
        };
        match &self.kind {
            RowKind::Text(lines) | RowKind::Muted(lines) => {
                let i = index(0.0, text_line(size), lines.len())?;
                let (start, text) = lines.iter().nth(i)?;
                Some(start + caret(Font::ui(size), text, 0.0)?)
            }
            RowKind::Rich(lines) => {
                let pad = if lines.tone.is_some() { TONE_PAD } else { 0.0 };
                if pick.strict && (y < pad || y >= self.h - pad) {
                    return None;
                }
                let i = index(pad, rich_line(size, lines.mono), lines.len())?;
                let mut runs = lines.runs(i);
                let mut run = runs.next()?;
                for next in runs {
                    if pad + next.x > x {
                        break;
                    }
                    run = next;
                }
                if run.text.is_empty() {
                    return (!pick.strict).then_some(run.start);
                }
                let font = rich_font(size, lines.mono, lines.style(run.span)?);
                Some(run.start + caret(font, run.text, pad + run.x)?)
            }
            RowKind::Code(lines, _) => {
                if pick.strict && (y < CODE_PAD_Y || y >= self.h - CODE_PAD_Y) {
                    return None;
                }
                let i = index(CODE_PAD_Y, code_line(size), lines.len())?;
                let runs = lines.row(i);
                if runs.is_empty() {
                    return (!pick.strict).then(|| lines.start(i));
                }
                let k = runs
                    .partition_point(|run| CODE_PAD_X + run.x <= x)
                    .saturating_sub(1);
                let run = runs.get(k)?;
                Some(run.start + caret(Font::mono(code_size(size)), &run.text, CODE_PAD_X + run.x)?)
            }
            RowKind::Typeset(row) => pick.typeset(row, x, y),
            _ => None,
        }
    }
}

struct Pick<'a> {
    hover: bool,
    activate: Option<Arc<str>>,
    page: &'a PluginPage,
    fonts: &'a FontSystem,
    size: f32,
    shown: &'a mut Vec<u32>,
    left: f32,
    scale: f32,
    mouse: (f32, f32),
    clip: Rect,
    strict: bool,
    under: bool,
}

/// 排版块第 `at` 项所在表格的横向滚动距离。
fn scrolled(page: &PluginPage, row: &TypesetRow, at: usize) -> f32 {
    row.laid.scroller_of(at).map_or(0.0, |s| {
        page.view
            .hscroll
            .get(&(row.key, s as u16))
            .copied()
            .unwrap_or_default()
            .clamp(0.0, row.laid.scrolls[s].max())
    })
}

impl Pick<'_> {
    fn typeset(&mut self, row: &TypesetRow, x: f32, y: f32) -> Option<usize> {
        let block = &row.laid;
        let mut best = None;
        let mut distance = (f32::INFINITY, f32::INFINITY);
        let margin = 2.0 * self.size;
        block.visible(y - margin, y + margin, self.shown);
        let scroll = |at| scrolled(self.page, row, at);
        // 只在指针所在列内寻找最近的文字，避免换行较多的相邻单元格截获拖动。
        let column = self.shown.iter().find_map(|&item| {
            let at = item as usize;
            let Item::Table { rect, cols, .. } = &block.items[at] else {
                return None;
            };
            let point = x + scroll(at);
            if !rect.contains(point, y) {
                return None;
            }
            let mut left = rect.x;
            for width in cols.iter() {
                let right = left + width;
                if point < right {
                    return Some(left..right);
                }
                left = right;
            }
            None
        });
        for &item in self.shown.iter() {
            let at = item as usize;
            let Item::Text {
                x: left,
                baseline,
                text,
                font,
                span: Some(span),
                ..
            } = &block.items[at]
            else {
                continue;
            };
            if span.source.is_none() {
                continue;
            }
            if column.as_ref().is_some_and(|col| !col.contains(left)) {
                continue;
            }
            let off = scroll(at);
            let (top, h) = line_box(*baseline, font.size);
            let local = x + off - left;
            let width: f32 = span.advances.iter().sum();
            let d = (
                (top - y).max(y - top - h).max(0.0),
                (-local).max(local - width).max(0.0),
            );
            if d >= distance || self.strict && d != (0.0, 0.0) {
                continue;
            }
            if self.hover {
                return Some(0);
            }
            let mut pen = 0.0;
            let n = span
                .advances
                .iter()
                .take_while(|&&w| {
                    let before = pen;
                    pen += w;
                    local >= before + if self.under { w } else { w * 0.5 }
                })
                .count();
            best = span.source_of(text, n).map(|byte| row.base + byte);
            distance = d;
        }
        best
    }

    fn row(
        &mut self,
        laid: &Laid,
        mut top: f32,
        mut route: Option<&mut Vec<usize>>,
        depth: usize,
    ) -> Option<(Arc<TextTarget>, usize, Rect)> {
        let (x, y) = self.mouse;
        let saved = route.as_ref().and_then(|r| r.get(depth)).copied();
        let dragging = saved.is_some();
        let index = if let Some(i) = saved {
            i
        } else {
            let mut hit = None;
            laid.visit(1, y - top, y - top + 0.01, &mut |i, row| {
                if (self.left + row.x..self.left + row.x + row.w).contains(&x) {
                    // 外层范围先于内层范围，后命中的节点更接近指针。
                    if let RowKind::Activation(id) = &row.kind {
                        if !self.hover {
                            self.activate = Some(id.clone());
                        }
                    } else {
                        hit = Some(i);
                    }
                }
            });
            let i = hit?;
            if let Some(r) = &mut route {
                r.push(i);
            }
            i
        };
        let row = laid.rows.get(index)?;
        let left = self.left + row.x;
        if let RowKind::Container {
            key,
            content,
            pad,
            end,
            ..
        } = &row.kind
        {
            let track = Rect::new(left, top + row.y, row.w, row.h).inset(0.0, *pad);
            self.clip = self.clip.intersect(track);
            if self.clip.h <= 0.0 || !dragging && !self.clip.contains(x, y) {
                return None;
            }
            let max = (content.h - track.h).max(0.0);
            let offset = key
                .as_ref()
                .map_or(0.0, |key| self.page.view.offset(key, max, *end));
            top = track.y - (offset * self.scale).round() / self.scale;
            return self.row(content, top, route, depth + 1);
        }
        let target = row.target.clone()?;
        let rows = match &row.kind {
            RowKind::Typeset(t) => {
                let first = index.checked_sub(t.index)?;
                laid.rows.get(first..first + t.count)?
            }
            _ => std::slice::from_ref(row),
        };
        let first = rows.first()?;
        let last = rows.last()?;
        let bounds = Rect::new(left, top + first.y, first.w, last.y + last.h - first.y);
        let y = if y < self.clip.y && bounds.y < self.clip.y {
            self.clip.y
        } else if y >= self.clip.bottom() && bounds.bottom() > self.clip.bottom() {
            (self.clip.bottom() - 0.01).max(self.clip.y)
        } else {
            y
        };
        let i = rows
            .partition_point(|r| top + r.y + r.h < y)
            .min(rows.len() - 1);
        let row = &rows[i];
        let byte = if dragging && y < bounds.y {
            0
        } else if dragging && y >= bounds.bottom() {
            usize::MAX
        } else {
            let local = (y - top - row.y).clamp(0.0, row.h);
            row.offset(self, x - left, local).or(match &row.kind {
                RowKind::Typeset(t) if dragging => Some(t.base),
                _ => None,
            })?
        };
        Some((target, byte, bounds))
    }
}

/// 节点留白可以激活，只有文字参与选区定位。
pub(crate) struct PagePoint {
    /// 节点、原文字节位置、节点范围和各级视口的交集。
    pub text: Option<(Arc<TextTarget>, usize, Rect, Rect)>,
    /// 指针下最内层的可激活节点。
    pub activate: Option<Arc<str>>,
}

impl PageLayout {
    /// 悬停时不记录路径，只检查文字范围。
    pub(crate) fn text_at(
        &mut self,
        page: &PluginPage,
        fonts: &FontSystem,
        area: Rect,
        mouse: (f32, f32),
        mut route: Option<&mut Vec<usize>>,
        aim: Aim,
    ) -> Option<PagePoint> {
        let (left, origin, scale) = self.placement;
        let top = origin - (page.scroll.clamp(0.0, self.max_scroll) * scale).round() / scale;
        let index = if let Some(&i) = route.as_ref().and_then(|r| r.first()) {
            i
        } else {
            let i = self
                .blocks
                .partition_point(|b| top + b.y + b.laid.h <= mouse.1);
            if let Some(r) = &mut route {
                r.push(i);
            }
            i
        };
        let block = self.blocks.get(index)?;
        let mut pick = Pick {
            hover: route.is_none(),
            activate: None,
            page,
            fonts,
            size: self.key.font[0],
            shown: &mut self.shown,
            left,
            scale,
            mouse,
            clip: area,
            strict: aim != Aim::Near,
            under: aim == Aim::Char,
        };
        let text = pick
            .row(&block.laid, top + block.y, route, 1)
            .map(|(target, byte, bounds)| (target, byte, bounds, pick.clip));
        (text.is_some() || pick.activate.is_some()).then_some(PagePoint {
            text,
            activate: pick.activate,
        })
    }

    /// 返回节点原文的 `range` 起点处的横坐标、基线和字号，以及起点是否露在外面：横向滚动到
    /// 所在区域之外时为假。`route` 和 `bounds` 是节点的路径和范围，`baseline` 计算一行界面文字
    /// 或代码的基线。
    #[cfg(target_os = "macos")]
    pub(crate) fn text_origin(
        &self,
        page: &PluginPage,
        fonts: &FontSystem,
        (route, bounds): (&[usize], Rect),
        range: &Range<usize>,
        baseline: impl Fn(Rect, Font) -> f32,
    ) -> Option<(f32, f32, f32, bool)> {
        let (&block, path) = route.split_first()?;
        let (&last, path) = path.split_last()?;
        let mut laid = &self.blocks.get(block)?.laid;
        for &at in path {
            let RowKind::Container { content, .. } = &laid.rows.get(at)?.kind else {
                return None;
            };
            laid = content;
        }
        let row = laid.rows.get(last)?;
        let size = self.key.font[0];
        let place = |font: Font, (text, start): (&str, usize), (x, y, h): (f32, f32, f32)| {
            let caret = |at: usize| {
                let at = at.saturating_sub(start).min(text.len());
                fonts.caret_x(font, text, Direction::of(text), at)
            };
            let line = Rect::new(bounds.x + x, bounds.y + y, bounds.w, h);
            let left = caret(range.start).min(caret(range.end));
            (line.x + left, baseline(line, font), font.size, true)
        };
        let before = |start: usize| start <= range.start;
        match &row.kind {
            RowKind::Text(lines) | RowKind::Muted(lines) => {
                let lines = lines.iter().enumerate();
                let (i, (start, text)) = lines.take_while(|(_, l)| before(l.0)).last()?;
                let h = text_line(size);
                Some(place(Font::ui(size), (text, start), (0.0, i as f32 * h, h)))
            }
            RowKind::Rich(lines) => {
                let pad = if lines.tone.is_some() { TONE_PAD } else { 0.0 };
                let (i, run) = (0..lines.len())
                    .flat_map(|i| lines.runs(i).map(move |run| (i, run)))
                    .take_while(|(_, run)| before(run.start))
                    .last()?;
                let font = rich_font(size, lines.mono, lines.style(run.span)?);
                let h = rich_line(size, lines.mono);
                let at = (pad + run.x, pad + i as f32 * h, h);
                Some(place(font, (run.text, run.start), at))
            }
            RowKind::Code(lines, _) => {
                let (i, run) = (lines.iter().enumerate())
                    .flat_map(|(i, runs)| runs.iter().map(move |run| (i, run)))
                    .take_while(|(_, run)| before(run.start))
                    .last()?;
                let h = code_line(size);
                let at = (CODE_PAD_X + run.x, CODE_PAD_Y + i as f32 * h, h);
                Some(place(
                    Font::mono(code_size(size)),
                    (&run.text, run.start),
                    at,
                ))
            }
            RowKind::Typeset(hit) => {
                let first = last.checked_sub(hit.index)?;
                let rows = laid.rows.get(first..first + hit.count)?;
                let from = rows
                    .partition_point(|r| matches!(&r.kind, RowKind::Typeset(t) if before(t.base)));
                rows[from.checked_sub(1)?..].iter().find_map(|r| {
                    let RowKind::Typeset(t) = &r.kind else {
                        return None;
                    };
                    let from = range.start.saturating_sub(t.base);
                    let found = t.laid.items.iter().enumerate().filter_map(|(i, item)| {
                        let Item::Text {
                            text,
                            span: Some(span),
                            ..
                        } = item
                        else {
                            return None;
                        };
                        let k = span.chars_before(text, from);
                        (k < span.advances.len()).then_some((span.source_of(text, k)?, i, k))
                    });
                    let (_, i, k) = found.min()?;
                    let Item::Text {
                        x,
                        baseline,
                        font,
                        span: Some(span),
                        ..
                    } = &t.laid.items[i]
                    else {
                        return None;
                    };
                    let left = x + span.advances[..k].iter().sum::<f32>() - scrolled(page, t, i);
                    let top = bounds.y + r.y - rows[0].y;
                    let shown = t.laid.scroller_of(i).is_none_or(|s| {
                        let rect = t.laid.scrolls[s].rect;
                        (rect.x..rect.right()).contains(&left)
                    });
                    Some((bounds.x + left, top + baseline, font.size, shown))
                })
            }
            _ => None,
        }
    }
}
