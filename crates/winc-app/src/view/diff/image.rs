//! 图片差异正文的绘制：左右两栏分别显示修改前后的图片，按栏宽等比缩放并居中，
//! 透明图片下铺棋盘格；一侧没有文件或解码失败时在栏内说明原因。

use super::*;
use winc_editor::diff_view::{ImageDiff, LEFT, RIGHT};
use winc_preview::image::Picture;

/// 图片四周的留白（逻辑像素）。
const MARGIN: f32 = 16.0;
/// 棋盘格的边长（逻辑像素），与图片预览相同。
const CHECKER: f32 = 8.0;
/// 每侧底部图片说明条的高度（逻辑像素）。
const CAPTION_H: f32 = 22.0;
/// 说明条中文字的高度（逻辑像素）。
const CAPTION_TEXT_H: f32 = 18.0;

/// 图片差异标题栏和段头上的尺寸摘要：两侧都有图片时写「宽×高 → 宽×高」，只有一侧时写那一侧。
pub(super) fn summary(image: &ImageDiff) -> Option<String> {
    let label = |p: &Picture| format!("{}×{}", p.width, p.height);
    match (&image.old.picture, &image.new.picture) {
        (Some(old), Some(new)) => Some(format!("{} → {}", label(old), label(new))),
        (None, Some(new)) => Some(label(new)),
        (Some(old), None) => Some(label(old)),
        (None, None) => None,
    }
}

/// 在 `body` 区域内绘制图片差异，裁到 `clip`；`body` 可以比 `clip` 高（合并差异标签里只露出
/// 一段），图片仍按整个 `body` 排版，滚动时只改变露出的部分。点击两侧的图片切换适应栏宽与
/// 原始大小，`hits` 中记下两侧的点击区域。
pub(super) fn draw_in(
    app: &mut App,
    frame: &mut Frame<'_>,
    view: &mut DiffView,
    body: Rect,
    clip: Rect,
    hits: &mut Vec<(Rect, DiffTarget)>,
) {
    let p = &*app.palette;
    let visible = body.intersect(clip);
    if visible.w <= 0.0 || visible.h <= 0.0 {
        return;
    }
    frame.surface(visible, p.editor_bg);
    // 左右两栏平分正文，中间一条分隔线。
    let gap = 1.0;
    let free = (body.w - gap).max(0.0);
    let left_w = (free / 2.0).floor();
    let left = Rect::new(body.x, body.y, left_w, body.h);
    let ribbon = Rect::new(left.right(), body.y, gap, body.h);
    let right = Rect::new(
        ribbon.right(),
        body.y,
        (body.right() - ribbon.right()).max(0.0),
        body.h,
    );
    let ribbon = ribbon.intersect(clip);
    if ribbon.w > 0.0 && ribbon.h > 0.0 {
        frame.rect(ribbon, p.separator);
    }
    let Some(image) = view.image.as_mut() else {
        return;
    };
    let panes = [left, right];
    // 两侧都有图片时用同一个缩放倍数，保留两张图的相对大小；只有一侧时单独适应栏。
    let scales = pane_scales(image, &panes);
    for side in [LEFT, RIGHT] {
        let pane = panes[side];
        let hit = pane.intersect(clip);
        if hit.w > 0.0 && hit.h > 0.0 {
            hits.push((hit, DiffTarget::Image(side)));
        }
        let picture = image.side(side).picture.clone();
        match picture {
            Some(picture) => {
                draw_picture(app, frame, image, side, &picture, pane, scales[side], clip)
            }
            None => {
                let error = image.side(side).error.clone();
                let message = match error {
                    Some(error) => t!("git-image-diff-decode-failed", error = error.as_str()),
                    None => t!("git-image-diff-missing").to_owned(),
                };
                draw_message(app, frame, pane, &message, clip);
            }
        }
    }
}

/// 一栏中用来显示图片的区域：去掉底部说明条和四周留白。
fn room(pane: Rect) -> Rect {
    let caption_h = CAPTION_H.min(pane.h);
    let area = Rect::new(pane.x, pane.y, pane.w, (pane.h - caption_h).max(0.0));
    area.inset(MARGIN, MARGIN)
}

/// 图片放进一栏的缩放倍数：按栏的宽高与图片尺寸等比缩放。
fn fit_scale(picture: &Picture, pane: Rect) -> f32 {
    let room = room(pane);
    if room.w <= 0.0 || room.h <= 0.0 {
        return 1.0;
    }
    let (w, h) = (picture.width.max(1) as f32, picture.height.max(1) as f32);
    (room.w / w).min(room.h / h)
}

/// 两侧图片各自的缩放倍数：适应栏宽时两侧取共同可用的最大倍数（保留相对大小），
/// 原始大小时都为 1。
fn pane_scales(image: &ImageDiff, panes: &[Rect; 2]) -> [f32; 2] {
    if !image.fit {
        return [1.0, 1.0];
    }
    let fits = [LEFT, RIGHT].map(|side| {
        image
            .side(side)
            .picture
            .as_ref()
            .map(|picture| fit_scale(picture, panes[side]))
    });
    match (fits[0], fits[1]) {
        (Some(a), Some(b)) => {
            let scale = a.min(b);
            [scale, scale]
        }
        (Some(a), None) => [a, a],
        (None, Some(b)) => [b, b],
        (None, None) => [1.0, 1.0],
    }
}

/// 在一侧栏中绘制图片，并在底部显示格式、原图尺寸和文件大小。
#[allow(clippy::too_many_arguments)]
fn draw_picture(
    app: &mut App,
    frame: &mut Frame<'_>,
    image: &mut ImageDiff,
    side: usize,
    picture: &Picture,
    pane: Rect,
    scale: f32,
    clip: Rect,
) {
    let p = &*app.palette;
    let caption_h = CAPTION_H.min(pane.h);
    let area = Rect::new(pane.x, pane.y, pane.w, (pane.h - caption_h).max(0.0));
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let (w, h) = (picture.width.max(1) as f32, picture.height.max(1) as f32);
    let size = ((w * scale).max(1.0), (h * scale).max(1.0));
    let rect = Rect::new(
        area.x + (area.w - size.0) / 2.0,
        area.y + (area.h - size.1) / 2.0,
        size.0,
        size.1,
    );
    let pane_clip = pane.intersect(clip);
    let visible = rect.intersect(pane_clip);
    if visible.w <= 0.0 || visible.h <= 0.0 {
        return;
    }
    let frame_scale = frame.scale();
    let physical = (
        (rect.w * frame_scale).round().max(1.0) as u32,
        (rect.h * frame_scale).round().max(1.0) as u32,
    );
    if picture.transparent {
        // 底色上隔一格叠一层悬停色，与图片预览的棋盘格相同。
        let (base, over) = (p.selected_inactive, p.hover);
        let mix = |b: f32, o: f32| b + (o - b) * over.a;
        let tinted = Color {
            r: mix(base.r, over.r),
            g: mix(base.g, over.g),
            b: mix(base.b, over.b),
            a: base.a,
        };
        frame.checker(rect, CHECKER, (tinted, base), pane_clip);
    }
    let Some(pixels) = image.raster(side, physical) else {
        return;
    };
    // 位置对齐到物理像素，与缩放后的位图一一对应。
    let x = (rect.x * frame_scale).round() / frame_scale;
    let y = (rect.y * frame_scale).round() / frame_scale;
    frame.pixels((x, y), pixels.width, pixels.height, &pixels.rgba, pane_clip);
    let caption = format!(
        "{} · {}×{} · {}",
        picture.format,
        picture.width,
        picture.height,
        winc_preview::image::size_label(picture.file_size)
    );
    draw_caption(app, frame, pane, &caption, pane_clip);
}

/// 在栏底部绘制说明条：圆角底色上写一行小字，过长时截短。
fn draw_caption(app: &App, frame: &mut Frame<'_>, pane: Rect, text: &str, clip: Rect) {
    let p = &*app.palette;
    let pad = DIFF_TEXT_PAD;
    let max_w = (pane.w - 2.0 * pad).max(0.0);
    if max_w <= 0.0 || clip.h <= 0.0 {
        return;
    }
    let font = app.fonts.ui_small;
    let text = ellipsize(frame, text, font, (max_w - 16.0).max(0.0));
    let w = (frame.measure(Font::ui(font), &text) + 16.0).min(max_w);
    let y = pane.bottom() - CAPTION_H + (CAPTION_H - CAPTION_TEXT_H) / 2.0;
    let rect = Rect::new(pane.x + pad, y, w, CAPTION_TEXT_H);
    frame.rect_clipped(rect, 4.0, p.editor_bg.alpha(0.85), clip);
    let inner = Rect::new(rect.x + 8.0, rect.y, (rect.w - 16.0).max(0.0), rect.h);
    let inner = inner.intersect(clip);
    if inner.w > 0.0 {
        ui_text_small(frame, app, inner.x, rect, &text, p.text_dim, inner);
    }
}

/// 在一侧栏中央绘制说明文字（该版本中没有图片，或图片无法解码）。
fn draw_message(app: &App, frame: &mut Frame<'_>, pane: Rect, message: &str, clip: Rect) {
    let p = &*app.palette;
    let pane_clip = pane.intersect(clip);
    if pane_clip.w <= 0.0 || pane_clip.h <= 0.0 {
        return;
    }
    let font = app.fonts.ui;
    let text = ellipsize(frame, message, font, (pane.w - 32.0).max(0.0));
    let w = frame.measure(Font::ui(font), &text);
    let row = Rect::new(pane.x, pane.y + (pane.h - 20.0) / 2.0, pane.w, 20.0);
    let x = pane.x + ((pane.w - w) / 2.0).max(0.0);
    ui_text(frame, app, x, row, &text, p.text_muted, pane_clip);
}
