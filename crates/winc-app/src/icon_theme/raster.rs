//! 把图标画成位图：SVG 用 Winc 自己的 SVG 绘制，位图解码后缩放，字体中的字符用 swash 画。

use std::path::Path;

use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;
use winc_preview::image::{Pixels, decode_bytes, resize};
use winc_preview::svg::Drawing;

/// 图标文件的大小上限（字节）：图标通常只有几 KB。
const FILE_LIMIT: u64 = 4 << 20;

/// 把图标文件 `path`（SVG 或 PNG 等位图）画成 `px` × `px` 的位图；读不出、画不出时返回 `None`。
///
/// 不是正方形的图标按比例缩放，居中放在正方形里。
#[allow(clippy::disallowed_methods, reason = "图标主题安装在本机配置目录")]
pub(super) fn file(path: &Path, px: u32) -> Option<Pixels> {
    if std::fs::metadata(path).ok()?.len() > FILE_LIMIT {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let svg = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
    if svg {
        let text = std::str::from_utf8(&bytes)
            .ok()?
            .trim_start_matches('\u{feff}');
        // 不给基准目录：SVG 里引用的外部文件一概不读，内嵌的 `data:` 图片照常显示。
        let drawing = Drawing::parse(text, None, None).ok()?;
        Some(drawing.render(px, px))
    } else {
        Some(fit(&decode_bytes(&bytes).ok()?, px))
    }
}

/// 把位图 `pixels` 按比例缩放进 `px` × `px` 的正方形，居中。
fn fit(pixels: &Pixels, px: u32) -> Pixels {
    let (w, h) = (pixels.width.max(1), pixels.height.max(1));
    if w == px && h == px {
        return pixels.clone();
    }
    let scale = px as f32 / w.max(h) as f32;
    let (sw, sh) = (
        ((w as f32 * scale).round() as u32).clamp(1, px),
        ((h as f32 * scale).round() as u32).clamp(1, px),
    );
    let scaled = resize(pixels, sw, sh);
    let mut out = vec![0; (px * px * 4) as usize];
    let (ox, oy) = ((px - sw) / 2, (px - sh) / 2);
    for row in 0..sh {
        let from = (row * sw * 4) as usize;
        let to = (((row + oy) * px + ox) * 4) as usize;
        let len = (sw * 4) as usize;
        out[to..to + len].copy_from_slice(&scaled.rgba[from..from + len]);
    }
    Pixels {
        width: px,
        height: px,
        rgba: out,
    }
}

/// 用字体 `font`（TrueType / OpenType 数据）中的字符 `ch` 画 `px` × `px` 的图标：字号 `em`
/// （像素），颜色 `0xRRGGBB`，字形的墨迹居中。字体里没有这个字符时返回 `None`。
pub(super) fn glyph(font: &[u8], ch: char, em: f32, px: u32, color: u32) -> Option<Pixels> {
    let font = FontRef::from_index(font, 0)?;
    let id = font.charmap().map(ch);
    if id == 0 {
        return None;
    }
    let mut context = ScaleContext::new();
    let mut scaler = context.builder(font).size(em).hint(false).build();
    let image = Render::new(&[Source::Outline])
        .format(Format::Alpha)
        .render(&mut scaler, id)?;
    let (w, h) = (image.placement.width as i32, image.placement.height as i32);
    if w == 0 || h == 0 || image.data.len() < (w * h) as usize {
        return None;
    }
    let size = px as i32;
    let (ox, oy) = ((size - w) / 2, (size - h) / 2);
    let [_, r, g, b] = color.to_be_bytes();
    let mut rgba = vec![0; (px * px * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (tx, ty) = (x + ox, y + oy);
            if !(0..size).contains(&tx) || !(0..size).contains(&ty) {
                continue;
            }
            let at = ((ty * size + tx) * 4) as usize;
            let alpha = image.data[(y * w + x) as usize];
            rgba[at..at + 4].copy_from_slice(&[r, g, b, alpha]);
        }
    }
    Some(Pixels {
        width: px,
        height: px,
        rgba,
    })
}
