//! 文件里写的 `<svg>`：整段作为一个内嵌图片显示。
//!
//! 与 `` ```svg `` 代码块（由 `winc-typeset` 排版，见 `winc_typeset::svg`）的效果相同：SVG 源码写成
//! `data:image/svg+xml;base64,…` 的地址，交给按地址读图的一方绘制（见 [`crate::svg`]）。写成代码
//! 块时源码留在代码框里、点击即可修改；直接写在正文里的 `<svg>` 是文档内容的一部分，编辑时显示
//! 原文（见 `winc_typeset` 的 `RawKind::Html`）。

use std::ops::Range;

use super::{IMAGE_MARK, Image};

/// 返回原文中 `at` 处的 `<svg>` 元素的范围（含首尾标签）。
///
/// `at` 处不是 `<svg>` 的开头，或者没有对应的 `</svg>`（写了一半、被空行截断）时为 `None`，按普通
/// 标签处理，其中的文字照旧显示。
pub(crate) fn element(source: &str, at: usize) -> Option<Range<usize>> {
    let after = source.get(at..)?.strip_prefix("<svg")?;
    if !after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
        return None;
    }
    let open = super::html::tag_end(source, at)?;
    // `<svg/>`、`<svg />`：自己闭合，没有内容。
    if source.get(..open)?.ends_with("/>") {
        return Some(at..open);
    }
    let mut depth = 1usize;
    let mut i = open;
    while let Some(offset) = source.get(i..)?.find('<') {
        let tag = i + offset;
        let rest = &source[tag..];
        let closing = rest.starts_with("</svg")
            && rest
                .get(5..)
                .is_some_and(|r| r.starts_with(|c: char| c.is_whitespace() || c == '>'));
        let opening = rest.starts_with("<svg")
            && rest.get(4..).is_some_and(|r| {
                r.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/')
            });
        if !closing && !opening {
            i = tag + 1;
            continue;
        }
        let end = super::html::tag_end(source, tag)?;
        if closing {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(at..end);
            }
        } else if !source.get(..end)?.ends_with("/>") {
            depth += 1;
        }
        i = end;
    }
    None
}

/// 返回 SVG 源码 `source` 对应的图片：按 SVG 自己的大小显示，与文件里的 `.svg` 图片相同。
pub fn image(source: &str) -> Image {
    Image {
        url: crate::image::encode_data_url("image/svg+xml", source.as_bytes()),
        ..Image::default()
    }
}

/// 返回只含 `image` 的行内文字：图片占一个 [`IMAGE_MARK`]，居中显示（与 Mermaid 图相同）。
///
/// 排版一侧（`winc-typeset`）把 `` ```svg `` 代码块按图片排出时也用它，图片的排版和缓存只有一条
/// 路径。
pub fn paragraph(image: Image) -> super::Inline {
    let mut inline = super::Inline::default();
    inline.text.push(IMAGE_MARK);
    inline.runs.push(super::Run {
        end: inline.text.len(),
        style: super::Style::default(),
    });
    inline.images.push(image);
    inline.align = super::Align::Center;
    inline
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 地址解码后交给按地址读图的一方，按 SVG 声明的尺寸画出图案：围栏块和正文里的 `<svg>`
    /// 都靠这一步从源码变成像素。
    #[test]
    fn the_encoded_source_is_drawn_by_the_image_side() {
        let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2" fill="#ff0000"/></svg>"##;
        let image = image(source);
        let (is_svg, bytes) = crate::image::decode_data_url(&image.url).expect("图片地址");
        assert!(is_svg);
        let picture = crate::svg::load(std::str::from_utf8(&bytes).unwrap(), None, None)
            .expect("示例能画出来");
        assert_eq!(
            (picture.width, picture.height, picture.format),
            (4, 2, "SVG")
        );
        let pixels = picture.render(4, 2);
        let rgba = &pixels.rgba;
        assert_eq!(rgba.len(), 4 * 2 * 4);
        assert!(
            rgba.chunks(4)
                .all(|px| px[0] > 200 && px[1] < 60 && px[2] < 60 && px[3] > 200),
            "{rgba:?}"
        );
    }

    /// `<svg>` 的范围含首尾标签，嵌套的 `<svg>`、`<svg/>`、写了一半的元素都对。
    #[test]
    fn elements_are_matched_by_depth_and_tags() {
        let inner = r#"<svg width="4" height="4"><svg width="2" height="2"/></svg>"#;
        let source = format!("前{inner}后");
        let range = element(&source, "前".len()).expect("嵌套的 <svg>");
        assert_eq!(&source[range], inner);
        let empty = "<svg/>";
        assert_eq!(element(empty, 0).map(|range| &empty[range]), Some("<svg/>"));
        assert!(element("<svg width=\"4\"><text>x</text>", 0).is_none());
        assert!(element("<svgz/>", 0).is_none());
    }
}
