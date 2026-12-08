//! 插件设置页「提供」一组的绘制：左列为贡献的种类与数目，右列为名称，过长时折行。

use super::*;
use crate::layout::{PROVIDES_GAP, provides_layout};

/// 绘制插件 `plugin` 的「提供」一行，排版与布局计算行高时相同。
pub(super) fn draw_provides(
    app: &App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    plugin: usize,
    clip: Rect,
) {
    let Some(lines) = app.settings.listed.plugin_provides.get(plugin) else {
        return;
    };
    let p = &*app.palette;
    let small = Font::ui(app.fonts.ui_small);
    let layout = provides_layout(row.row, lines, |text| frame.measure(small, text));
    let x = row.row.x + SETTINGS_INSET;
    let mut line = Rect::new(x, row.row.y + 8.0, layout.label_w, SETTINGS_DESC_LINE);
    for (item, values) in lines.iter().zip(&layout.values) {
        let label = ellipsize(frame, &item.label, app.fonts.ui_small, layout.label_w);
        ui_text_small(frame, app, x, line, &label, p.text, line.intersect(clip));
        let value_x = x + layout.value_dx;
        for value in values {
            ui_text_small(frame, app, value_x, line, value, p.text_muted, clip);
            line.y += SETTINGS_DESC_LINE;
        }
        if values.is_empty() {
            line.y += SETTINGS_DESC_LINE;
        }
        line.y += PROVIDES_GAP;
    }
}
