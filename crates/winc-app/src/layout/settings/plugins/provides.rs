//! 插件设置页「提供」一组的数据与排版：插件提供的各类贡献及插件启动的程序。

use super::*;

/// 名称一列最多占行宽的比例，其余留给内容。
const LABEL_SHARE: f32 = 0.34;

/// 名称一列与内容之间的间距（逻辑像素）。
const LABEL_GAP: f32 = 16.0;

/// 相邻两类贡献之间额外的行距（逻辑像素）。
pub(crate) const PROVIDES_GAP: f32 = 4.0;

/// 「提供」一组中的一类贡献。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProvidesLine {
    /// 种类及数目，如「命令（6）」。
    pub(crate) label: String,
    /// 所列的名称或说明。
    pub(crate) value: String,
}

/// 「提供」一行的排版：名称一列的宽度与内容的左边缘，以及各类内容折行后的各行。
pub(crate) struct ProvidesLayout<'a> {
    /// 名称一列的宽度（逻辑像素）。
    pub(crate) label_w: f32,
    /// 内容的左边缘相对名称一列左边缘的距离（逻辑像素）。
    pub(crate) value_dx: f32,
    /// 各类内容折行后的各行，与 [`ProvidesLine`] 一一对应。
    pub(crate) values: Vec<Vec<&'a str>>,
}

impl ProvidesLayout<'_> {
    /// 返回整行的高度：各类至少占一行，相邻两类之间留 [`PROVIDES_GAP`]，上下各留 8 逻辑像素。
    pub(crate) fn height(&self) -> f32 {
        let lines: usize = self.values.iter().map(|lines| lines.len().max(1)).sum();
        let gaps = self.values.len().saturating_sub(1);
        lines as f32 * SETTINGS_DESC_LINE + gaps as f32 * PROVIDES_GAP + 16.0
    }
}

/// 按行 `row` 的宽度排版 `lines`，`measure` 量出小字号文字的宽度，与绘制时相同。
pub(crate) fn provides_layout<'a>(
    row: Rect,
    lines: &'a [ProvidesLine],
    mut measure: impl FnMut(&str) -> f32,
) -> ProvidesLayout<'a> {
    let room = (row.w - SETTINGS_INSET * 2.0).max(0.0);
    let widest = (lines.iter())
        .map(|line| measure(&line.label))
        .fold(0.0, f32::max);
    let label_w = widest.min(room * LABEL_SHARE).ceil();
    let value_dx = label_w + LABEL_GAP;
    let value_w = (room - value_dx).max(0.0);
    let values = (lines.iter())
        .map(|line| crate::layout::wrap_text(&line.value, value_w, &mut measure))
        .collect();
    ProvidesLayout {
        label_w,
        value_dx,
        values,
    }
}

impl Listed {
    /// 返回插件设置页的「提供」一组，插件清单无法读取时为 `None`。
    pub(super) fn plugin_provides_section(&self, plugin: usize) -> Option<Section> {
        self.plugin_provides
            .get(plugin)
            .filter(|lines| !lines.is_empty())?;
        Some(Section {
            title: Some(t!("settings-plugin-provides")),
            items: vec![Setting::PluginProvides(plugin)],
        })
    }

    /// 返回「提供」一行的高度。
    pub(super) fn plugin_provides_height(
        &self,
        plugin: usize,
        row: Rect,
        measure: &mut dyn FnMut(&str, SettingsText) -> f32,
    ) -> Option<f32> {
        let lines = self.plugin_provides.get(plugin)?;
        let layout = provides_layout(row, lines, |text| measure(text, SettingsText::Description));
        Some(layout.height())
    }
}
