//! 插件行及插件设置的布局数据。

use super::*;

impl Listed {
    pub(super) fn plugin_row_height(
        &self,
        setting: Setting,
        row: Rect,
        editing: bool,
        measure: &mut dyn FnMut(&str, SettingsText) -> f32,
    ) -> Option<f32> {
        let base = Rect {
            h: SETTINGS_ROW_TALL,
            ..row
        };
        let control = control_rect(setting, base, editing);
        let (text, room) = if let Setting::Plugin(index) = setting {
            (
                self.plugin_details.get(index).map_or("", String::as_str),
                description_room(row, plugin_menu_rect(control)),
            )
        } else {
            return None;
        };
        let lines =
            crate::layout::wrap_text(text, room, |line| measure(line, SettingsText::Description));
        Some(SETTINGS_ROW_TALL + lines.len().saturating_sub(1) as f32 * SETTINGS_DESC_LINE)
    }
}
