//! `` ```svg `` 代码块：把 SVG 源码按图片排版。
//!
//! SVG 由应用一侧按显示大小绘制（见 `winc_preview::svg`），这里把源码写成 `data:image/svg+xml`
//! 的地址，交给图片的排版和缓存：与文件里 `.svg` 的图片走同一条路，按 SVG 自己的大小显示，宽于
//! 一栏时按比例缩小。源码有错、画不出来时返回 `None`，由调用方改为显示代码。

use super::*;

impl Cx<'_, '_> {
    /// 在 `(x, y)` 处按图片排版 SVG 源码 `source`（宽 `width`，居中）。
    ///
    /// 读不出、画不了时返回 `None`；还在读取时为一行空的高度，读到后由预览重排。
    pub(super) fn svg(
        &mut self,
        source: &str,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Vec<Item>,
    ) -> Option<Flow> {
        let inline =
            winc_preview::markdown::svg::paragraph(winc_preview::markdown::svg::image(source));
        let image_path = self.image_path;
        let path = image_path(&inline.images.first()?.url)?;
        // 读不出或画不了（源码有错）：按代码块显示源码。
        if matches!(self.images.get(&path), Some(ImageSlot::Failed)) {
            return None;
        }
        let para = self.body_para(env);
        Some(self.flow(&inline, x, y, width, para, out))
    }
}

/// 围栏代码块的语言 `lang` 是否为 SVG（`` ```svg ``、`` ```SVG ``）。
pub(crate) fn is_svg(lang: &str) -> bool {
    lang.eq_ignore_ascii_case("svg")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_svg_fence_language_is_a_picture() {
        for lang in ["svg", "SVG", "Svg"] {
            assert!(is_svg(lang), "{lang}");
        }
        for lang in ["", "xml", "svgz", "mermaid", "html"] {
            assert!(!is_svg(lang), "{lang}");
        }
    }
}
