//! ASCII 图的布局、绘制和导出 SVG；解析见 `winc_preview::markdown::ascii`。
//!
//! 支持 `ascii` 代码块和纯文本代码块中识别出的 ASCII 图：方框节点、普通文字节点、横向
//! 连线（单线、双线和两端的箭头）和行与行之间的竖向连线。
//!
//! 每行节点从左到右排列，行与行之间按竖向连线对齐：连线两端的节点中心在同一条竖线上，
//! 连不上时画折线。图放在与代码块同色的圆角底卡上，下方一行是「显示/隐藏源码」和
//! 「下载 SVG」按钮，源码展开时再在下方排一个代码块。导出的 SVG 使用固定的浅色配色，
//! 不随主题变化。

use std::hash::Hash;

use cpui_render::{Color, Font, Rect, Stroke};
use winc_i18n::t;
use winc_preview::markdown::SourceMap;
use winc_preview::markdown::ascii::{self, Diagram as Ascii, End, Link};

use super::{Cx, Env, Item, Label, TEXT_RATIO};
use crate::{ASCII_SAVE, ASCII_SOURCE, Diagram, Flow as Laid, Scroller};

/// 方框的圆角半径（逻辑像素）。
const BOX_RADIUS: f32 = 4.0;
/// 方框边框的线宽（逻辑像素）。
const BOX_WIDTH: f32 = 1.25;
/// 连线的线宽（逻辑像素）。
const LINE_WIDTH: f32 = 1.25;
/// 底卡的圆角半径（逻辑像素），与代码块相同。
const CARD_RADIUS: f32 = 6.0;
/// 导出的 SVG 中底卡的圆角半径（逻辑像素）。
const SVG_RADIUS: f32 = 10.0;
/// 操作行按钮的高度（逻辑像素），与代码块右上角的按钮相同。
const ACTION: f32 = 28.0;

/// ASCII 图的配色，由预览的背景色和正文颜色混合得出，与 mermaid 图一样随主题变化。
#[derive(Clone, Copy)]
struct AsciiLook {
    /// 底卡的底色。
    card: Color,
    /// 方框的填充色。
    fill: Color,
    /// 方框的边框色。
    border: Color,
    /// 连线和箭头的颜色。
    line: Color,
    /// 文字颜色。
    text: Color,
}

impl AsciiLook {
    /// 按当前主题生成配色：底卡取代码块的底色，方框比底卡略亮（深色主题下略暗）。
    fn of(cx: &Cx<'_, '_>, env: Env) -> AsciiLook {
        let page = cx.surface;
        let ink = |t: f32| mix(page, env.color, t);
        AsciiLook {
            card: cx.colors.code_block,
            fill: mix(page, env.color, if cx.dark { 0.07 } else { 0.0 }),
            border: ink(if cx.dark { 0.34 } else { 0.3 }),
            line: ink(0.5),
            text: env.color,
        }
    }

    /// 导出 SVG 时使用的浅色配色，不随主题变化。
    fn export() -> AsciiLook {
        AsciiLook {
            card: Color::hex(0xf6f8fa),
            fill: Color::hex(0xffffff),
            border: Color::hex(0x8c959f),
            line: Color::hex(0x6e7781),
            text: Color::hex(0x1f2328),
        }
    }
}

/// 返回 `a` 与 `b` 按 `t`（0–1，0 为 `a`）线性混合的不透明颜色。
fn mix(a: Color, b: Color, t: f32) -> Color {
    let at = |x: f32, y: f32| x + (y - x) * t;
    Color {
        r: at(a.r, b.r),
        g: at(a.g, b.g),
        b: at(a.b, b.b),
        a: 1.0,
    }
}

/// 返回图的源码哈希，用于开合标识（见 `Cx::toggle_id`）。
fn source_id(source: &str) -> u64 {
    crate::memo::key(|h| ("ascii-source", source).hash(h))
}

/// 排好的一行。
struct RowLaid {
    /// 行左边缘相对图左边缘的横坐标。
    x: f32,
    /// 行上边缘的纵坐标。
    y: f32,
    /// 行宽。
    w: f32,
    /// 行高。
    h: f32,
}

/// 排好的一张图（坐标相对图的左上角）。
struct AsciiLaid {
    /// 各行的位置。
    rows: Vec<RowLaid>,
    /// 各节点排好的文字：`labels[行][节点]`。
    labels: Vec<Vec<Label>>,
    /// 各节点的位置：`rects[行][节点]`。
    rects: Vec<Vec<Rect>>,
    /// 图的宽度。
    width: f32,
    /// 图的高度。
    height: f32,
    /// 排版使用的字号（逻辑像素）。
    size: f32,
}

impl Cx<'_, '_> {
    /// 排一张 ASCII 图，左上角在 `(x, y)`、最宽 `width`；下方是操作行，源码展开时再排
    /// 一个代码块。认不出、不是图时返回 `None`（按代码块显示）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ascii(
        &mut self,
        lang: &str,
        source: &str,
        map: &SourceMap,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Vec<Item>,
        scrolls: &mut Vec<Scroller>,
    ) -> Option<Laid> {
        let diagram = ascii::parse(source)?;
        let (laid, card_h, id) = self.ascii_card(&diagram, source, x, y, width, env, out);
        let show_source = self.toggled.contains(&id);
        // 操作行：左侧「显示/隐藏源码」，右侧「下载 SVG」。
        let row_y = y + card_h + laid.size * 0.65;
        self.ascii_actions(id, show_source, x, row_y, width, out);
        let mut bottom = row_y + ACTION;
        if show_source {
            let code_y = bottom + laid.size * 0.75;
            let flow = self.code(lang, source, map, x, code_y, width, out, scrolls);
            bottom = code_y + flow.height;
        }
        Some(Laid {
            height: bottom - y,
            first_baseline: None,
        })
    }

    /// 在 `(x, y)` 处排 ASCII 图的预览（可编辑的预览中原文已在上方显示）：只有底卡和图，
    /// 不排操作行和代码块。
    pub(crate) fn ascii_preview(
        &mut self,
        source: &str,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Vec<Item>,
    ) -> Option<Laid> {
        let diagram = ascii::parse(source)?;
        let (_, card_h, _) = self.ascii_card(&diagram, source, x, y, width, env, out);
        Some(Laid {
            height: card_h,
            first_baseline: None,
        })
    }

    /// 画底卡和图，记下图的范围和源码；返回排版结果、底卡高度和开合标识。
    #[allow(clippy::too_many_arguments)]
    fn ascii_card(
        &mut self,
        diagram: &Ascii,
        source: &str,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Vec<Item>,
    ) -> (AsciiLaid, f32, u64) {
        let id = self.toggle_id(source_id(source));
        let look = AsciiLook::of(self, env);
        let laid = self.fit_ascii(diagram, look, width);
        let svg = self.ascii_svg(diagram, laid.size, width);
        let pad_y = laid.size * 1.6;
        let card_h = laid.height + pad_y * 2.0;
        // 底卡与代码块同色；图在卡内水平居中。
        out.push(Item::Fill {
            rect: Rect::new(x, y, width, card_h),
            color: look.card,
            radius: CARD_RADIUS,
        });
        let content_x = x + ((width - laid.width) / 2.0).max(0.0);
        self.draw_ascii(diagram, &laid, look, (content_x, y + pad_y), out);
        self.end_paragraph();
        out.push(Item::Code {
            rect: Rect::new(x, y, width, card_h),
            text: source.into(),
            chars: 0..0,
            diagram: Some(Diagram::Ascii {
                svg: svg.into(),
                id,
            }),
            command: false,
            source: None,
        });
        (laid, card_h, id)
    }

    /// 为全屏查看排版一张 ASCII 图：字号为正文中图的默认字号的 `zoom` 倍，不折行、不画
    /// 底卡。返回各项（左上角在原点）和宽高（逻辑像素）；认不出、不是图时返回 `None`。
    pub fn ascii_alone(
        &mut self,
        source: &str,
        zoom: f32,
        env: Env,
    ) -> Option<(Vec<Item>, f32, f32)> {
        let diagram = ascii::parse(source)?;
        let look = AsciiLook::of(self, env);
        let size = self.base * TEXT_RATIO * zoom;
        let laid = self.layout_ascii(&diagram, size, look, f32::INFINITY);
        let mut items = Vec::new();
        self.draw_ascii(&diagram, &laid, look, (0.0, 0.0), &mut items);
        Some((items, laid.width, laid.height))
    }

    /// 排一张 ASCII 图，过宽时缩小字号（不小于默认字号的 `FIT_MIN_SCALE` 倍）。
    fn fit_ascii(&mut self, diagram: &Ascii, look: AsciiLook, width: f32) -> AsciiLaid {
        let mut size = self.base * TEXT_RATIO;
        let min = size * super::FIT_MIN_SCALE;
        let mut laid = self.layout_ascii(diagram, size, look, width);
        // 最多缩小 5 次：折行不随字号严格按比例变化，一次缩小后可能仍然过宽。
        for _ in 0..5 {
            let room = (width - size * 2.4).max(size * 4.0);
            if laid.width <= room + 0.5 {
                break;
            }
            let next = (size * room / laid.width * 0.98).max(min);
            if next >= size {
                break;
            }
            size = next;
            laid = self.layout_ascii(diagram, size, look, width);
        }
        laid
    }

    /// 按字号 `size` 排一次 ASCII 图；`room` 是整张图可用的宽度，文字在卡内折行。
    fn layout_ascii(
        &mut self,
        diagram: &Ascii,
        size: f32,
        look: AsciiLook,
        room: f32,
    ) -> AsciiLaid {
        let s = size;
        let text_room = (room - s * 2.4).max(s * 8.0);
        // 各节点的文字和大小。
        let mut labels: Vec<Vec<Label>> = Vec::with_capacity(diagram.rows.len());
        let mut sizes: Vec<Vec<(f32, f32)>> = Vec::with_capacity(diagram.rows.len());
        let (box_px, box_py) = (s * 0.85, s * 0.42);
        for row in &diagram.rows {
            let mut row_labels = Vec::with_capacity(row.nodes.len());
            let mut row_sizes = Vec::with_capacity(row.nodes.len());
            for node in &row.nodes {
                let label = self.label(&node.text, s, look.text, text_room);
                let (w, h) = if node.boxed {
                    (label.w + box_px * 2.0, label.h + box_py * 2.0)
                } else {
                    (label.w, label.h)
                };
                row_labels.push(label);
                row_sizes.push((w, h));
            }
            labels.push(row_labels);
            sizes.push(row_sizes);
        }
        // 行内从左到右排列节点：有连线时留出箭头的长度。
        let arrow_len = s * 3.6;
        let node_gap = s * 1.2;
        let mut rows: Vec<RowLaid> = Vec::with_capacity(diagram.rows.len());
        let mut local: Vec<Vec<f32>> = Vec::with_capacity(diagram.rows.len());
        for (r, row) in diagram.rows.iter().enumerate() {
            let mut x = 0.0;
            let mut xs = Vec::with_capacity(row.nodes.len());
            for (i, &(w, _)) in sizes[r].iter().enumerate() {
                if i > 0 {
                    let linked = row.links.get(i - 1).copied().flatten().is_some();
                    x += if linked { arrow_len } else { node_gap };
                }
                xs.push(x);
                x += w;
            }
            let h = sizes[r].iter().map(|&(_, h)| h).fold(0.0, f32::max);
            rows.push(RowLaid {
                x: 0.0,
                y: 0.0,
                w: x,
                h,
            });
            local.push(xs);
        }
        // 行与行之间的间距：有竖向连线时留出箭头的高度。
        let gap_edge = s * 3.2;
        let gap_plain = s * 0.9;
        let mut y = 0.0;
        for (i, row) in rows.iter_mut().enumerate() {
            if i > 0 {
                let linked = diagram.edges.iter().any(|e| e.from == i - 1);
                y += if linked { gap_edge } else { gap_plain };
            }
            row.y = y;
            y += row.h;
        }
        let height = y;

        // 各行的水平偏移：竖向连线两端的节点中心对齐。互不相连的几组各自以第一行为 0 起算。
        let mut offset: Vec<Option<f32>> = vec![None; rows.len()];
        let mut component: Vec<usize> = vec![0; rows.len()];
        for start in 0..rows.len() {
            if offset[start].is_some() {
                continue;
            }
            offset[start] = Some(0.0);
            component[start] = start;
            for r in start..rows.len() {
                let Some(base) = offset[r] else { continue };
                for edge in diagram.edges.iter().filter(|e| e.from == r) {
                    if offset[edge.to].is_some() {
                        continue;
                    }
                    let a = attach_node(&diagram.rows[r], edge.col);
                    let b = attach_node(&diagram.rows[edge.to], edge.col);
                    let ax = local[r][a] + sizes[r][a].0 / 2.0;
                    let bx = local[edge.to][b] + sizes[edge.to][b].0 / 2.0;
                    offset[edge.to] = Some(base + ax - bx);
                    component[edge.to] = start;
                }
            }
        }
        // 各组的范围和总宽度；每组在总宽度内水平居中。
        let mut bounds: Vec<(f32, f32)> = vec![(f32::MAX, f32::MIN); rows.len()];
        for r in 0..rows.len() {
            let x = offset[r].unwrap_or(0.0);
            let (lo, hi) = &mut bounds[component[r]];
            *lo = lo.min(x);
            *hi = hi.max(x + rows[r].w);
        }
        let width = bounds
            .iter()
            .filter(|(lo, hi)| *lo <= *hi)
            .map(|(lo, hi)| hi - lo)
            .fold(0.0, f32::max);
        for r in 0..rows.len() {
            let (lo, hi) = bounds[component[r]];
            let shift = (width - (hi - lo)) / 2.0 - lo;
            rows[r].x = offset[r].unwrap_or(0.0) + shift;
        }
        // 各节点的位置：在行内垂直居中。
        let mut rects: Vec<Vec<Rect>> = Vec::with_capacity(rows.len());
        for (r, row) in rows.iter().enumerate() {
            let mut row_rects = Vec::with_capacity(diagram.rows[r].nodes.len());
            for i in 0..diagram.rows[r].nodes.len() {
                let (w, h) = sizes[r][i];
                row_rects.push(Rect::new(
                    row.x + local[r][i],
                    row.y + (row.h - h) / 2.0,
                    w,
                    h,
                ));
            }
            rects.push(row_rects);
        }
        AsciiLaid {
            rows,
            labels,
            rects,
            width,
            height,
            size: s,
        }
    }

    /// 把排好的 ASCII 图画到 `out`，图的左上角在 `at`。
    fn draw_ascii(
        &mut self,
        diagram: &Ascii,
        laid: &AsciiLaid,
        look: AsciiLook,
        at: (f32, f32),
        out: &mut Vec<Item>,
    ) {
        let (left, top) = at;
        let s = laid.size;
        // 先画连线，再画节点：方框和文字盖住连线的端点。
        for (r, row) in diagram.rows.iter().enumerate() {
            let y = top + laid.rows[r].y + laid.rows[r].h / 2.0;
            for (i, link) in row.links.iter().enumerate() {
                let Some(link) = link else { continue };
                let a = laid.rects[r][i];
                let b = laid.rects[r][i + 1];
                // 文字节点没有边框，连线与文字之间留一点空隙。
                let gap_a = if row.nodes[i].boxed { 0.0 } else { s * 0.4 };
                let gap_b = if row.nodes[i + 1].boxed { 0.0 } else { s * 0.4 };
                draw_link(
                    link,
                    left + a.right() + gap_a,
                    left + b.x - gap_b,
                    y,
                    s,
                    look.line,
                    out,
                );
            }
        }
        for edge in &diagram.edges {
            let a = attach_node(&diagram.rows[edge.from], edge.col);
            let b = attach_node(&diagram.rows[edge.to], edge.col);
            let (ra, rb) = (laid.rects[edge.from][a], laid.rects[edge.to][b]);
            let ax = left + ra.x + ra.w / 2.0;
            let bx = left + rb.x + rb.w / 2.0;
            let ay = top + ra.bottom() + s * 0.3;
            let by = top + rb.y - s * 0.3;
            draw_edge((ax, ay), (bx, by), edge.end, s, look.line, out);
        }
        for (r, row) in diagram.rows.iter().enumerate() {
            for (i, node) in row.nodes.iter().enumerate() {
                let rect = laid.rects[r][i];
                let rect = Rect::new(left + rect.x, top + rect.y, rect.w, rect.h);
                if node.boxed {
                    out.push(Item::Fill {
                        rect,
                        color: look.fill,
                        radius: BOX_RADIUS,
                    });
                    out.push(Item::path(
                        outline(rect, BOX_RADIUS),
                        BOX_WIDTH,
                        look.border,
                    ));
                }
                let cx = rect.x + rect.w / 2.0;
                let cy = rect.y + rect.h / 2.0;
                self.put_label(&laid.labels[r][i], cx, cy, out);
            }
        }
    }

    /// 在 `(x, y)` 处画图下方的操作行：左侧「显示/隐藏源码」胶囊按钮，右侧「下载 SVG」按钮。
    fn ascii_actions(
        &mut self,
        id: u64,
        shown: bool,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Vec<Item>,
    ) {
        let muted = self.colors.muted;
        let tint = self.colors.text.alpha(if self.dark { 0.1 } else { 0.06 });
        let size = self.base * 0.8125;
        let label = if shown {
            t!("preview-markdown-ascii-hide")
        } else {
            t!("preview-markdown-ascii-show")
        };
        let text_w = self.frame.measure(Font::new(self.prose, size), label);
        let (icon, gap, pad) = (12.0, 6.0, 10.0);
        let pill_w = (pad * 2.0 + icon + gap + text_w).round();
        let pill = Rect::new(x, y, pill_w, ACTION);
        out.push(Item::Fill {
            rect: pill,
            color: tint,
            radius: ACTION / 2.0,
        });
        // 图标 `</>`：左右两个尖括号和中间的斜线。
        let (cx, cy) = (pill.x + pad + icon / 2.0, pill.y + ACTION / 2.0);
        let strokes = vec![
            Stroke::Line(cx - 3.6, cy - 3.4, cx - 6.4, cy),
            Stroke::Line(cx - 6.4, cy, cx - 3.6, cy + 3.4),
            Stroke::Line(cx + 1.4, cy - 4.0, cx - 1.4, cy + 4.0),
            Stroke::Line(cx + 3.6, cy - 3.4, cx + 6.4, cy),
            Stroke::Line(cx + 6.4, cy, cx + 3.6, cy + 3.4),
        ];
        out.push(Item::path(strokes, 1.25, muted));
        out.push(Item::Text {
            x: pill.x + pad + icon + gap,
            baseline: (cy + size * 0.35).round(),
            text: label.into(),
            font: Font::new(self.prose, size),
            color: muted,
            span: None,
        });
        out.push(Item::Link {
            occurrence: out.len(),
            rect: pill,
            url: format!("{ASCII_SOURCE}{id:x}").into(),
            text: None,
            title: Some(label.into()),
        });
        // 下载按钮：与胶囊同高，靠右。
        let button = Rect::new(x + width - ACTION, y, ACTION, ACTION);
        out.push(Item::Fill {
            rect: button,
            color: tint,
            radius: 6.0,
        });
        let (bx, by) = (button.x + ACTION / 2.0, button.y + ACTION / 2.0);
        let strokes = vec![
            Stroke::Line(bx, by - 4.6, bx, by + 1.8),
            Stroke::Line(bx - 3.2, by - 0.8, bx, by + 2.2),
            Stroke::Line(bx + 3.2, by - 0.8, bx, by + 2.2),
            Stroke::Line(bx - 4.6, by + 4.4, bx + 4.6, by + 4.4),
            Stroke::Line(bx - 4.6, by + 4.4, bx - 4.6, by + 2.8),
            Stroke::Line(bx + 4.6, by + 4.4, bx + 4.6, by + 2.8),
        ];
        out.push(Item::path(strokes, 1.25, muted));
        out.push(Item::Link {
            occurrence: out.len(),
            rect: button,
            url: format!("{ASCII_SAVE}{id:x}").into(),
            text: None,
            title: Some(t!("preview-markdown-ascii-download").into()),
        });
    }

    /// 把一张 ASCII 图排成导出用的 SVG 源码：浅色配色，四周留白，带圆角底卡。
    fn ascii_svg(&mut self, diagram: &Ascii, size: f32, width: f32) -> String {
        let look = AsciiLook::export();
        let laid = self.layout_ascii(diagram, size, look, width);
        let pad = (size * 1.5).max(14.0);
        let (text_len, chars) = (self.text.len(), self.chars);
        let mut items = Vec::new();
        self.draw_ascii(diagram, &laid, look, (pad, pad), &mut items);
        // 导出用的排版不把文字留在块文字里。
        self.text.truncate(text_len);
        self.chars = chars;
        items_to_svg(
            &items,
            laid.width + pad * 2.0,
            laid.height + pad * 2.0,
            look.card,
        )
    }
}

/// 竖向连线连到一行里的哪个节点：连线所在列落在节点范围内的取该节点，否则取列最近的节点。
fn attach_node(row: &ascii::Row, col: usize) -> usize {
    row.nodes
        .iter()
        .position(|n| n.cols.start <= col && col <= n.cols.end)
        .unwrap_or_else(|| {
            row.nodes
                .iter()
                .enumerate()
                .min_by_key(|(_, n)| {
                    if col < n.cols.start {
                        n.cols.start - col
                    } else {
                        col.saturating_sub(n.cols.end)
                    }
                })
                .map_or(0, |(i, _)| i)
        })
}

/// 矩形 `r` 的轮廓（圆角半径为 `radius`）。
fn outline(r: Rect, radius: f32) -> Vec<Stroke> {
    if radius > 0.0 {
        Stroke::rounded_rect(Rect::new(r.x, r.y, r.w, r.h), radius).to_vec()
    } else {
        vec![
            Stroke::Line(r.x, r.y, r.right(), r.y),
            Stroke::Line(r.right(), r.y, r.right(), r.bottom()),
            Stroke::Line(r.right(), r.bottom(), r.x, r.bottom()),
            Stroke::Line(r.x, r.bottom(), r.x, r.y),
        ]
    }
}

/// 画一条横向连线：从 `x0` 到 `x1`，中心线在 `y`。双线画成两条平行线和开口的 V 形箭头，
/// 单线画成一条线和实心的三角箭头。
fn draw_link(link: &Link, x0: f32, x1: f32, y: f32, s: f32, color: Color, out: &mut Vec<Item>) {
    if x1 <= x0 {
        return;
    }
    if link.double {
        // 双线：两条平行线，箭头是两笔开口的 V 形。
        let (half, head_len, head_half) = (s * 0.21, s * 0.85, s * 0.57);
        let meet = head_len * (half / head_half);
        let start = if link.left { x0 + meet } else { x0 };
        let end = if link.right { x1 - meet } else { x1 };
        let mut strokes = Vec::new();
        if end > start {
            strokes.push(Stroke::Line(start, y - half, end, y - half));
            strokes.push(Stroke::Line(start, y + half, end, y + half));
        }
        if link.right {
            strokes.push(Stroke::Line(x1 - head_len, y - head_half, x1, y));
            strokes.push(Stroke::Line(x1, y, x1 - head_len, y + head_half));
        }
        if link.left {
            strokes.push(Stroke::Line(x0 + head_len, y - head_half, x0, y));
            strokes.push(Stroke::Line(x0, y, x0 + head_len, y + head_half));
        }
        if !strokes.is_empty() {
            out.push(Item::path(strokes, LINE_WIDTH, color));
        }
        return;
    }
    // 单线：实心三角箭头。
    let (head_len, head_half) = (s * 0.6, s * 0.34);
    let start = if link.left { x0 + head_len } else { x0 };
    let end = if link.right { x1 - head_len } else { x1 };
    if end > start {
        out.push(Item::path(
            vec![Stroke::Line(start, y, end, y)],
            LINE_WIDTH,
            color,
        ));
    }
    if link.right {
        out.push(Item::polygon(
            vec![
                (x1, y),
                (x1 - head_len, y - head_half),
                (x1 - head_len, y + head_half),
            ],
            color,
        ));
    }
    if link.left {
        out.push(Item::polygon(
            vec![
                (x0, y),
                (x0 + head_len, y - head_half),
                (x0 + head_len, y + head_half),
            ],
            color,
        ));
    }
}

/// 画一条竖向连线：从上端 `from` 到下端 `to`；两端横坐标不同时画成折线。
fn draw_edge(
    from: (f32, f32),
    to: (f32, f32),
    end: End,
    s: f32,
    color: Color,
    out: &mut Vec<Item>,
) {
    let ((ax, ay), (bx, by)) = (from, to);
    let (head_len, head_half) = (s * 0.6, s * 0.36);
    let (top_y, bottom_y) = match end {
        End::Up => (ay + head_len, by),
        End::Down => (ay, by - head_len),
        End::None => (ay, by),
    };
    let mut strokes = Vec::new();
    if (ax - bx).abs() < 0.5 {
        if bottom_y > top_y {
            strokes.push(Stroke::Line(ax, top_y, bx, bottom_y));
        }
    } else {
        let mid = (ay + by) / 2.0;
        let first = if end == End::Up { top_y } else { ay };
        let last = if end == End::Down { bottom_y } else { by };
        strokes.push(Stroke::Line(ax, first, ax, mid));
        strokes.push(Stroke::Line(ax, mid, bx, mid));
        strokes.push(Stroke::Line(bx, mid, bx, last));
    }
    if !strokes.is_empty() {
        out.push(Item::path(strokes, LINE_WIDTH, color));
    }
    match end {
        End::Down => out.push(Item::polygon(
            vec![
                (bx, by),
                (bx - head_half, by - head_len),
                (bx + head_half, by - head_len),
            ],
            color,
        )),
        End::Up => out.push(Item::polygon(
            vec![
                (ax, ay),
                (ax - head_half, ay + head_len),
                (ax + head_half, ay + head_len),
            ],
            color,
        )),
        End::None => {}
    }
}

/// 把排好的各项写成 SVG 源码：底色、圆角矩形、折线、多边形和文字，坐标按逻辑像素。
fn items_to_svg(items: &[Item], width: f32, height: f32, card: Color) -> String {
    let w = num(width);
    let h = num(height);
    let mut out = String::with_capacity(512 + items.len() * 96);
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n"
    ));
    out.push_str(&format!(
        "<rect width=\"{w}\" height=\"{h}\" rx=\"{}\" fill=\"{}\"/>\n",
        num(SVG_RADIUS),
        hex(card)
    ));
    for item in items {
        match item {
            Item::Fill {
                rect,
                color,
                radius,
            } => {
                out.push_str(&format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{} fill=\"{}\"/>\n",
                    num(rect.x),
                    num(rect.y),
                    num(rect.w),
                    num(rect.h),
                    if *radius > 0.0 {
                        format!(" rx=\"{}\"", num(*radius))
                    } else {
                        String::new()
                    },
                    hex(*color)
                ));
            }
            Item::Path {
                strokes,
                width,
                color,
                ..
            } => {
                let mut d = String::new();
                for &stroke in strokes.iter() {
                    match stroke {
                        Stroke::Line(ax, ay, bx, by) => {
                            d.push_str(&format!(
                                "M{} {}L{} {}",
                                num(ax),
                                num(ay),
                                num(bx),
                                num(by)
                            ));
                        }
                        Stroke::Circle(cx, cy, r) => {
                            d.push_str(&format!(
                                "M{} {}a{} {} 0 1 0 {} 0a{} {} 0 1 0 {} 0Z",
                                num(cx - r),
                                num(cy),
                                num(r),
                                num(r),
                                num(2.0 * r),
                                num(r),
                                num(r),
                                num(-2.0 * r)
                            ));
                        }
                        Stroke::Arc(cx, cy, r, from, to) => {
                            let (sx, sy) = (cx + r * from.cos(), cy + r * from.sin());
                            let (ex, ey) = (cx + r * to.cos(), cy + r * to.sin());
                            let large = usize::from((to - from).abs() > std::f32::consts::PI);
                            d.push_str(&format!(
                                "M{} {}A{} {} 0 {} 1 {} {}",
                                num(sx),
                                num(sy),
                                num(r),
                                num(r),
                                large,
                                num(ex),
                                num(ey)
                            ));
                        }
                        _ => {}
                    }
                }
                if !d.is_empty() {
                    out.push_str(&format!(
                        "<path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n",
                        hex(*color),
                        num(*width)
                    ));
                }
            }
            Item::Polygon { points, color, .. } => {
                let points: Vec<String> = points
                    .iter()
                    .map(|&(x, y)| format!("{},{}", num(x), num(y)))
                    .collect();
                out.push_str(&format!(
                    "<polygon points=\"{}\" fill=\"{}\"/>\n",
                    points.join(" "),
                    hex(*color)
                ));
            }
            Item::Text {
                x,
                baseline,
                text,
                font,
                color,
                ..
            } => {
                out.push_str(&format!(
                    "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" fill=\"{}\">{}</text>\n",
                    num(*x),
                    num(*baseline),
                    SVG_FONT,
                    num(font.size),
                    hex(*color),
                    escape_xml(text)
                ));
            }
            _ => {}
        }
    }
    out.push_str("</svg>\n");
    out
}

/// 导出的 SVG 中文字使用的字体：优先系统界面字体，依次回退到常见的中文字体。
const SVG_FONT: &str = "system-ui, -apple-system, 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif";

/// 返回最多两位小数的数字文字，去掉末尾的零。
fn num(v: f32) -> String {
    let v = if v.abs() < 0.005 { 0.0 } else { v };
    let text = format!("{v:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" || text.is_empty() {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// 不透明颜色的 `#rrggbb` 写法。
fn hex(color: Color) -> String {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", c(color.r), c(color.g), c(color.b))
}

/// XML 文字转义。
fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}
