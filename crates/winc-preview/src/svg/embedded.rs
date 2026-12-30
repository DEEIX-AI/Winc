//! `<image>` 引用的 SVG 图片（如 shields.io 徽章中的图标）：展开为图元，按显示大小绘制。

use super::*;

impl<'a, 'input> Parser<'a, 'input> {
    /// 把文本为 `text` 的 SVG 图片展开到 `<image>` 元素 `node` 所在的位置。
    ///
    /// 图片是独立的文档：不继承外层的样式，也不能读取外部文件。各项用量与外层文档合并计算，
    /// 许多张图片合计仍受同一组上限约束。
    ///
    /// # Errors
    ///
    /// XML 语法错误或根元素不是 `<svg>` 时返回原因。
    pub(super) fn embedded_svg(
        &mut self,
        node: Node<'a, 'input>,
        text: &str,
        ctm: Affine,
        out: &mut Vec<Item>,
    ) -> Result<(), String> {
        // 先按原文长度检查，超过上限之后不再展开实体；展开后的长度才计入用量。
        if self.embedded_bytes + text.len() > MAX_EMBEDDED {
            self.miss(winc_i18n::t!("preview-svg-missing-images-too-large"));
            return Ok(());
        }
        let text = dtd::expand(text)?;
        self.embedded_bytes += text.len();
        let document = document(&text)?;
        let root = document.root_element();
        let (width, height, view_box) = root_size(root);
        let Some((place, slice)) = self.place_image(node, (width, height), ctm) else {
            return Ok(());
        };
        let ctm = place.then(ctm);

        let mut sheet = css::Sheet::default();
        let (ids, unknown_css) = index(root, &mut sheet);
        let mut inner = Parser {
            ids,
            sheet: &sheet,
            viewport: (view_box[2], view_box[3]),
            missing: std::mem::take(&mut self.missing),
            shapes: self.shapes,
            elements: self.elements,
            effect_work: self.effect_work,
            filter_work: self.filter_work,
            inside_effect: self.inside_effect,
            patterns: self.patterns,
            base: None,
            image_limit: self.image_limit,
            images: HashMap::new(),
            preloaded: None,
            image_bytes: self.image_bytes,
            embedded: true,
            embedded_bytes: self.embedded_bytes,
            ramps: HashMap::new(),
            active: Vec::new(),
            glyphs: self.glyphs.clone(),
        };
        if unknown_css {
            inner.miss(winc_i18n::t!("preview-svg-missing-selectors"));
        }
        let aspect = aspect(root.attribute("preserveAspectRatio"));
        let view = fit(view_box, aspect, width, height).then(ctm);
        let mut items = Vec::new();
        inner.root(root, BLACK, view, &mut items);

        self.missing = inner.missing;
        self.shapes = inner.shapes;
        self.elements = inner.elements;
        self.effect_work = inner.effect_work;
        self.filter_work = inner.filter_work;
        self.image_bytes = inner.image_bytes;

        // 图片的内容不超出自己的边界；`slice` 时再裁到元素的区域。
        let edge = rect_clip(0.0, 0.0, width, height, ctm);
        let normal = (1.0, filter::Blend::Normal);
        let mut image = Vec::new();
        push_group(&mut image, normal, Some(edge), None, None, items);
        push_group(out, normal, slice, None, None, image);
        Ok(())
    }
}
