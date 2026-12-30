//! `<image>` 元素引用的内嵌图片，以及 SVG 文件所在目录里的图片。SVG 图片的绘制见 `embedded`。

use std::path::PathBuf;

use super::*;

/// 已读取的图片。
#[derive(Debug, Clone)]
pub(super) enum Loaded {
    /// 解码后的位图。
    Raster(Arc<Pixels>),
    /// SVG 图片的文本。
    Svg(Arc<str>),
}

impl<'a, 'input> Parser<'a, 'input> {
    /// 处理 `<image>`：内嵌（`data:` URL）或同目录的图片。
    ///
    /// 解码后的位图一直保留到绘图释放。一张 SVG 中各不相同的位图合计不超过单张图片解码的上限
    /// （按 RGBA 计），超出的不绘制并记入 `missing`。
    pub(super) fn image(
        &mut self,
        node: Node<'a, 'input>,
        props: &Props,
        ctm: Affine,
        out: &mut Vec<Item>,
    ) {
        if !props.visible {
            return;
        }
        let Some(link) = node
            .attribute((XLINK, "href"))
            .or_else(|| node.attribute("href"))
            .map(str::trim)
        else {
            return;
        };
        let loaded = if let Some(cached) = self.preloaded.and_then(|map| map.get(link)) {
            Some(Loaded::Raster(Arc::clone(cached)))
        } else {
            match self.images.get(link) {
                Some(cached) => cached.clone(),
                None => {
                    let budget = self.image_limit.unwrap_or(crate::image::PIXELS_MAX) * 4;
                    let loaded = self.load_image(link).filter(|loaded| {
                        let Loaded::Raster(p) = loaded else {
                            return true;
                        };
                        let bytes = self.image_bytes + p.rgba.len() as u64;
                        if bytes > budget {
                            self.miss(winc_i18n::t!("preview-svg-missing-images-too-large"));
                            return false;
                        }
                        self.image_bytes = bytes;
                        true
                    });
                    self.images.insert(link, loaded.clone());
                    loaded
                }
            }
        };
        let pixels = match loaded {
            Some(Loaded::Raster(pixels)) => pixels,
            Some(Loaded::Svg(text)) => {
                if self.embedded_svg(node, &text, ctm, out).is_err() {
                    self.miss(winc_i18n::t!("preview-svg-missing-image-undecodable"));
                }
                return;
            }
            None => return,
        };
        let size = (pixels.width as f32, pixels.height as f32);
        let Some((place, clip)) = self.place_image(node, size, ctm) else {
            return;
        };
        self.shapes += 1;
        let item = Item::Image(ImageItem {
            pixels,
            transform: place.then(ctm),
            pixelated: props.pixelated,
        });
        push_group(
            out,
            (1.0, filter::Blend::Normal),
            clip,
            None,
            None,
            vec![item],
        );
    }

    /// 返回把原始大小为 (`iw`, `ih`) 的图片放进 `<image>` 元素 `node` 的变换，以及 `slice`（铺满）
    /// 时裁掉超出部分的裁剪；元素没有面积时返回 `None`。
    pub(super) fn place_image(
        &self,
        node: Node<'a, 'input>,
        (iw, ih): (f32, f32),
        ctm: Affine,
    ) -> Option<(Affine, Option<Arc<Clip>>)> {
        let (vw, vh) = self.viewport;
        let x = len_attr(node, "x", vw);
        let y = len_attr(node, "y", vh);
        let given = |name: &str, reference: f32| {
            node.attribute(name)
                .filter(|v| v.trim() != "auto")
                .and_then(|v| length(v, reference))
        };
        // 只写了一边时，另一边按图片的宽高比推算；两边都没写时取图片原始大小。
        let (w, h) = match (given("width", vw), given("height", vh)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * ih / iw),
            (None, Some(h)) => (h * iw / ih, h),
            (None, None) => (iw, ih),
        };
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let aspect = aspect(node.attribute("preserveAspectRatio"));
        let place = fit([0.0, 0.0, iw, ih], aspect, w, h).then(Affine::translate(x, y));
        let clip = aspect.slice.then(|| rect_clip(x, y, w, h, ctm));
        Some((place, clip))
    }

    /// 读取 `<image>` 引用的图片：`data:` URL、`file://` 路径，或相对 `base` 的文件路径。
    ///
    /// 网络上的图片、SVG 图片中的 SVG 图片、找不到或无法解码的图片不绘制，并记入 `missing`。
    fn load_image(&mut self, link: &str) -> Option<Loaded> {
        if self.image_limit == Some(0) {
            self.miss(winc_i18n::t!("preview-svg-missing-image-undecodable"));
            return None;
        }
        let bytes = if let Some(data) = link.strip_prefix("data:") {
            let (meta, payload) = data.split_once(',')?;
            if meta.ends_with(";base64") {
                base64(payload)?
            } else {
                percent_decode(payload)
            }
        } else {
            let base = self.base?;
            if link.contains("://") && !link.starts_with("file://") {
                self.miss(winc_i18n::t!("preview-svg-missing-remote-images"));
                return None;
            }
            let path = link.strip_prefix("file://").unwrap_or(link);
            let path = percent_decode(path);
            let path = std::str::from_utf8(&path).ok()?;
            // 网络路径不读取，原因见 `winc_backend::names_host`。
            if winc_backend::names_host(path) {
                self.miss(winc_i18n::t!("preview-svg-missing-remote-images"));
                return None;
            }
            let full = if winc_backend::is_remote(base) {
                winc_backend::resolve(base, path)?
            } else if cfg!(windows)
                && matches!(path.as_bytes(), [b'/', drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
            {
                PathBuf::from(&path[1..])
            } else {
                base.join(path)
            };
            // 只读取普通文件，且大小不超过 `crate::image::FILE_MAX`：`href="/dev/zero"` 或管道的
            // 读取没有尽头。
            let file = winc_backend::fs::metadata(&full)
                .ok()
                .filter(|m| m.is_file() && m.len <= crate::image::FILE_MAX);
            match file.and_then(|_| winc_backend::fs::read(&full).ok()) {
                Some(bytes) => bytes,
                None => {
                    self.miss(winc_i18n::t!("preview-svg-missing-image-not-found"));
                    return None;
                }
            }
        };
        if bytes.trim_ascii_start().starts_with(b"<") {
            if self.embedded {
                self.miss(winc_i18n::t!("preview-svg-missing-nested-svg"));
                return None;
            }
            if bytes.len() > MAX_EMBEDDED {
                self.miss(winc_i18n::t!("preview-svg-missing-images-too-large"));
                return None;
            }
            let text = String::from_utf8(bytes).ok();
            if text.is_none() {
                self.miss(winc_i18n::t!("preview-svg-missing-image-undecodable"));
            }
            return text.map(|text| Loaded::Svg(text.into()));
        }
        if let Some(limit) = self.image_limit
            && crate::image::check_header(&bytes, limit).is_err()
        {
            self.miss(winc_i18n::t!("preview-svg-missing-image-undecodable"));
            return None;
        }
        match crate::image::decode_bytes(&bytes) {
            Ok(pixels) => Some(Loaded::Raster(Arc::new(pixels))),
            Err(_) => {
                self.miss(winc_i18n::t!("preview-svg-missing-image-undecodable"));
                None
            }
        }
    }
}
