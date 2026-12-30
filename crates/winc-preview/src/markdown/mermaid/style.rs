//! 流程图只取可绘制的颜色和线宽，不保存或执行 CSS。

use std::collections::HashMap;

use super::{Flow, MAX_EDGES};
use crate::svg::syntax::{arguments, color};

/// 未指定的属性沿用主题配色和图形默认线宽。颜色为 RGBA。
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct FlowStyle {
    /// 节点底色。
    pub fill: Option<[u8; 4]>,
    /// 边框或连线颜色。
    pub stroke: Option<[u8; 4]>,
    /// 节点文字颜色。
    pub color: Option<[u8; 4]>,
    /// 边框或连线宽度，单位为逻辑像素。
    pub width: Option<f32>,
}

impl FlowStyle {
    fn parse(text: &str) -> Self {
        let mut style = Self::default();
        for pair in arguments(text) {
            let Some((key, value)) = pair.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "fill" => style.fill = color(value).or(style.fill),
                "stroke" => style.stroke = color(value).or(style.stroke),
                "color" => style.color = color(value).or(style.color),
                "stroke-width" => {
                    let px = value.strip_suffix("px").unwrap_or(value);
                    if let Ok(width) = px.parse::<f32>()
                        && width.is_finite()
                        && width >= 0.0
                    {
                        // 限制不可信输入的描边范围。
                        style.width = Some(width.min(32.0));
                    }
                }
                _ => {}
            }
        }
        style
    }

    fn overlay(&mut self, other: Self) {
        self.fill = other.fill.or(self.fill);
        self.stroke = other.stroke.or(self.stroke);
        self.color = other.color.or(self.color);
        self.width = other.width.or(self.width);
    }
}

/// 声明可以先于节点、类定义或连线出现。解析完整张图后再按名称和原始连线序号应用。
#[derive(Default)]
pub(super) struct Styles<'a> {
    definitions: HashMap<&'a str, FlowStyle>,
    classes: Vec<(&'a str, &'a str)>,
    nodes: HashMap<&'a str, FlowStyle>,
    links: HashMap<usize, FlowStyle>,
}

impl<'a> Styles<'a> {
    pub(super) fn declare_class(&mut self, ids: &'a str, class: &'a str) {
        self.classes.push((ids, class));
    }

    pub(super) fn declare(&mut self, keyword: &str, text: &'a str) {
        let Some((targets, value)) = text.split_once(char::is_whitespace) else {
            return;
        };
        if keyword == "class" {
            self.declare_class(targets, value.trim());
            return;
        }
        let style = FlowStyle::parse(value);
        for target in targets.split(',') {
            match keyword {
                "classDef" => self.definitions.entry(target).or_default().overlay(style),
                "style" => self.nodes.entry(target).or_default().overlay(style),
                "linkStyle" => {
                    if let Ok(i) = target.parse::<usize>()
                        && i < MAX_EDGES
                    {
                        self.links.insert(i, style);
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn apply(self, flow: &mut Flow, ids: &HashMap<String, usize>) {
        for (names, class) in self.classes {
            if let Some(&style) = self.definitions.get(class) {
                for name in names.split(',') {
                    if let Some(&i) = ids.get(name) {
                        flow.nodes[i].style.overlay(style);
                    }
                }
            }
        }
        // 节点自身的声明优先于类样式。
        for (name, style) in self.nodes {
            if let Some(&i) = ids.get(name) {
                flow.nodes[i].style.overlay(style);
            }
        }
        for (i, style) in self.links {
            if let Some(edge) = flow.edges.get_mut(i) {
                edge.style = style;
            }
        }
    }
}
