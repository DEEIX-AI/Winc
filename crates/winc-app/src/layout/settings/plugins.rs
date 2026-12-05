//! 插件行及插件设置的布局数据。

use super::*;

/// 插件名称在展开箭头后留出的宽度，也是子项文字的缩进。
pub(crate) const PLUGIN_SETTING_INDENT: f32 = 12.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PluginValueRow {
    pub(crate) kind: winc_config::plugin::SettingType,
    pub(crate) title: String,
    pub(crate) description: String,
}

impl Listed {
    pub(crate) fn plugin_value(&self, setting: Setting) -> Option<&PluginValueRow> {
        let Setting::PluginValue(plugin, index, _) = setting else {
            return None;
        };
        self.plugin_values.get(plugin)?.get(index)
    }

    pub(super) fn plugin_value_rows(&self, plugin: usize) -> impl Iterator<Item = Setting> {
        self.plugin_values
            .get(plugin)
            .into_iter()
            .flatten()
            .enumerate()
            .map(move |(index, row)| Setting::PluginValue(plugin, index, row.kind))
    }

    pub(super) fn search_plugins(&self, whole: bool, named: impl Fn(&str) -> bool) -> Vec<Setting> {
        let mut rows = Vec::new();
        for plugin in 0..self.plugins {
            let values: Vec<_> = self
                .plugin_value_rows(plugin)
                .filter(|&setting| {
                    self.plugin_value(setting)
                        .is_some_and(|row| whole || named(&row.title))
                })
                .collect();
            if whole || !values.is_empty() {
                rows.push(Setting::Plugin(plugin));
                rows.extend(values);
            }
        }
        rows
    }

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
            let text = &self.plugin_value(setting)?.description;
            if text.is_empty() {
                return Some(SETTINGS_ROW);
            }
            let room = (description_room(row, control) - PLUGIN_SETTING_INDENT).max(0.0);
            (text.as_str(), room)
        };
        let lines =
            crate::layout::wrap_text(text, room, |line| measure(line, SettingsText::Description));
        Some(SETTINGS_ROW_TALL + lines.len().saturating_sub(1) as f32 * SETTINGS_DESC_LINE)
    }
}
