//! 图片差异正文的绘制：左右两栏分别显示修改前后的图片，按栏宽等比缩放并居中，
//! 透明图片下铺棋盘格；一侧没有文件或解码失败时在栏内说明原因。

use super::*;
use winc_editor::diff_view::ImageDiff;
use winc_preview::image::Picture;

/// 图片四周的留白（逻辑像素）。
const MARGIN: f32 = 16.0;
/// 棋盘格的边长（逻辑像素），与图片预览相同。
const CHECKER: f32 = 8.0;
/// 每侧底部图片说明条的高度（逻辑像素）。
const CAPTION_H: f32 = 22.0;
/// 说明条中文字的高度（逻辑像素）。
const CAPTION_TEXT_H: f32 = 18.0;

/// 绘制图片差异的正文。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, view: &mut DiffView, parts: &DiffParts) {
    let p = &*app.palette;
    frame.surface(parts.body, p.editor_bg);
    // 中间的分隔线。
    frame.rect(parts.ribbon, p.separator);
    let Some(image) = view.image.as_mut() else {
        return;
    };
    for side in [LEFT, RIGHT] {
        let pane = parts.panes[side].rect;
        let picture = image.side(side).picture.clone();
        match picture {
            Some(picture) => draw_picture(app, frame, image, side, &picture, pane),
            None => {
                let error = image.side(side).error.clone();
                let message = match error {
                    Some(error) => t!("git-image-diff-decode-failed", error = error.as_str()),
                    None => t!("git-image-diff-missing").to_owned(),
                };
                draw_message(app, frame, pane, &message);
            }
        }
    }
}

/// 在一侧栏中绘制图片，并在底部显示格式、原图尺寸和文件大小。
fn draw_picture(
    app: &mut App,
    frame: &mut Frame<'_>,
    image: &mut ImageDiff,
    side: usize,
    picture: &Picture,
    pane: Rect,
) {
    let p = &*app.palette;
    let caption_h = CAPTION_H.min(pane.h);
    let area = Rect::new(pane.x, pane.y, pane.w, (pane.h - caption_h).max(0.0));
    let room = area.inset(MARGIN, MARGIN);
    if room.w <= 0.0 || room.h <= 0.0 {
        return;
    }
    // 比栏小的小图按原大小显示（不放大），大图按比例缩小到栏内。
    let (w, h) = (picture.width.max(1) as f32, picture.height.max(1) as f32);
    let fit = (room.w / w).min(room.h / h).min(1.0);
    let size = ((w * fit).max(1.0), (h * fit).max(1.0));
    let rect = Rect::new(
        area.x + (area.w - size.0) / 2.0,
        area.y + (area.h - size.1) / 2.0,
        size.0,
        size.1,
    );
    let scale = frame.scale();
    let physical = (
        (rect.w * scale).round().max(1.0) as u32,
        (rect.h * scale).round().max(1.0) as u32,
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
        frame.checker(rect, CHECKER, (tinted, base), pane);
    }
    let Some(pixels) = image.raster(side, physical) else {
        return;
    };
    // 位置对齐到物理像素，与缩放后的位图一一对应。
    let x = (rect.x * scale).round() / scale;
    let y = (rect.y * scale).round() / scale;
    frame.pixels((x, y), pixels.width, pixels.height, &pixels.rgba, pane);
    let caption = format!(
        "{} · {}×{} · {}",
        picture.format,
        picture.width,
        picture.height,
        winc_preview::image::size_label(picture.file_size)
    );
    draw_caption(app, frame, pane, &caption);
}

/// 在栏底部绘制说明条：圆角底色上写一行小字，过长时截短。
fn draw_caption(app: &App, frame: &mut Frame<'_>, pane: Rect, text: &str) {
    let p = &*app.palette;
    let pad = DIFF_TEXT_PAD;
    let max_w = (pane.w - 2.0 * pad).max(0.0);
    if max_w <= 0.0 {
        return;
    }
    let font = app.fonts.ui_small;
    let text = ellipsize(frame, text, font, (max_w - 16.0).max(0.0));
    let w = (frame.measure(Font::ui(font), &text) + 16.0).min(max_w);
    let y = pane.bottom() - CAPTION_H + (CAPTION_H - CAPTION_TEXT_H) / 2.0;
    let rect = Rect::new(pane.x + pad, y, w, CAPTION_TEXT_H);
    frame.rect_clipped(rect, 4.0, p.editor_bg.alpha(0.85), pane);
    let clip = Rect::new(rect.x + 8.0, rect.y, (rect.w - 16.0).max(0.0), rect.h);
    ui_text_small(frame, app, clip.x, rect, &text, p.text_dim, clip);
}

/// 在一侧栏中央绘制说明文字（该版本中没有图片，或图片无法解码）。
fn draw_message(app: &App, frame: &mut Frame<'_>, pane: Rect, message: &str) {
    let p = &*app.palette;
    let font = app.fonts.ui;
    let text = ellipsize(frame, message, font, (pane.w - 32.0).max(0.0));
    let w = frame.measure(Font::ui(font), &text);
    let row = Rect::new(pane.x, pane.y + (pane.h - 20.0) / 2.0, pane.w, 20.0);
    let x = pane.x + ((pane.w - w) / 2.0).max(0.0);
    ui_text(frame, app, x, row, &text, p.text_muted, pane);
}
