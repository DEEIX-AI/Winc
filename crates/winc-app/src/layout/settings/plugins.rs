//! 插件行及插件设置的布局数据。

use super::*;

/// 插件名称在展开箭头后留出的宽度，也是子项文字的缩进。
pub(crate) const PLUGIN_SETTING_INDENT: f32 = 12.0;

/// 社区插件列表中单行的展示数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommunityPluginRow {
    /// 仓库全名（`owner/name`）。
    pub(crate) full_name: String,
    /// 经过清理和截断的简介。
    pub(crate) description: String,
    /// 星标数与最近推送日期。
    pub(crate) meta: String,
    /// 仓库主页地址。
    pub(crate) html_url: String,
    /// 该仓库是否已记录在 `pluginSources` 中。
    pub(crate) installed: bool,
}

/// 社区插件列表子视图当前展示状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum CommunityView {
    /// 正在请求列表。
    #[default]
    Loading,
    /// 已加载仓库列表，可能为空。
    Loaded(Vec<CommunityPluginRow>),
    /// 加载失败的原因。
    Error(String),
}

/// 设置布局中用于社区插件子视图的数据。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CommunityListed {
    /// 是否正在插件页中显示社区插件子视图。
    pub(crate) open: bool,
    /// 当前列表状态。
    pub(crate) view: CommunityView,
}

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
        match setting {
            Setting::Plugin(index) => {
                let text = self.plugin_details.get(index).map_or("", String::as_str);
                let room = description_room(row, plugin_menu_rect(control));
                let lines = crate::layout::wrap_text(text, room, |line| {
                    measure(line, SettingsText::Description)
                });
                Some(SETTINGS_ROW_TALL + lines.len().saturating_sub(1) as f32 * SETTINGS_DESC_LINE)
            }
            Setting::CommunityRefresh => {
                let room = description_room(row, control);
                let lines = crate::layout::wrap_text(
                    t!("settings-plugin-community-notice"),
                    room,
                    |line| measure(line, SettingsText::Description),
                );
                Some(SETTINGS_ROW_TALL + lines.len().saturating_sub(1) as f32 * SETTINGS_DESC_LINE)
            }
            Setting::CommunityRetry => {
                let text = match &self.community.view {
                    CommunityView::Error(message) => message.as_str(),
                    _ => "",
                };
                let room = description_room(row, control);
                let lines = crate::layout::wrap_text(text, room, |line| {
                    measure(line, SettingsText::Description)
                });
                Some(SETTINGS_ROW_TALL + lines.len().saturating_sub(1) as f32 * SETTINGS_DESC_LINE)
            }
            Setting::CommunityPlugin(index) => {
                let CommunityView::Loaded(items) = &self.community.view else {
                    return None;
                };
                let item = items.get(index)?;
                let room = description_room(row, plugin_menu_rect(control));
                let desc_lines = if item.description.is_empty() {
                    0
                } else {
                    crate::layout::wrap_text(&item.description, room, |line| {
                        measure(line, SettingsText::Description)
                    })
                    .len()
                };
                let sub_lines = desc_lines + 2;
                Some(SETTINGS_ROW_TALL + sub_lines.saturating_sub(1) as f32 * SETTINGS_DESC_LINE)
            }
            Setting::PluginValue(..) => {
                let text = &self.plugin_value(setting)?.description;
                if text.is_empty() {
                    return Some(SETTINGS_ROW);
                }
                let room = (description_room(row, control) - PLUGIN_SETTING_INDENT).max(0.0);
                let lines = crate::layout::wrap_text(text, room, |line| {
                    measure(line, SettingsText::Description)
                });
                Some(SETTINGS_ROW_TALL + lines.len().saturating_sub(1) as f32 * SETTINGS_DESC_LINE)
            }
            _ => None,
        }
    }
}
