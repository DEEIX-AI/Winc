//! 设置页中的插件开关、设置项和选项。

use winc_config::{Json, plugin};

use super::*;
use crate::layout::PluginValueRow;

impl App {
    pub(super) fn refresh_plugin_values(&mut self) {
        let catalog = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.catalog.as_ref());
        self.settings.listed.plugin_values = catalog
            .into_iter()
            .flat_map(|catalog| &catalog.plugins)
            .map(|installed| {
                installed
                    .manifest
                    .as_ref()
                    .ok()
                    .filter(|_| !installed.overridden && installed.duplicate.is_none())
                    .map_or_else(Vec::new, |plugin| {
                        plugin
                            .settings
                            .iter()
                            .map(|setting| PluginValueRow {
                                kind: setting.kind,
                                title: setting.title.clone(),
                                description: setting.description.clone(),
                            })
                            .collect()
                    })
            })
            .collect();
        let expanded = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.expanded.as_deref());
        self.settings.listed.expanded_plugin = catalog.and_then(|catalog| {
            catalog
                .plugins
                .iter()
                .position(|plugin| Some(plugin.folder.as_path()) == expanded)
        });
    }

    /// 该插件是否显示开关。
    pub(crate) fn plugin_has_switch(&self, index: usize) -> bool {
        self.plugins
            .as_ref()
            .and_then(|plugins| plugins.on.get(index))
            .is_some_and(|status| {
                matches!(
                    status,
                    PluginStatus::On | PluginStatus::Off | PluginStatus::ProjectOff
                )
            })
    }

    /// 插件行是否含有可展开的设置。
    pub(crate) fn plugin_has_settings(&self, index: usize) -> bool {
        self.settings
            .listed
            .plugin_values
            .get(index)
            .is_some_and(|rows| !rows.is_empty())
    }

    pub(in crate::app) fn expand_plugin_settings(&mut self, index: usize) {
        if !self.plugin_has_settings(index) {
            return;
        }
        let Some(path) = self.plugin_at(index).map(|plugin| plugin.folder.clone()) else {
            return;
        };
        let Some(plugins) = &mut self.plugins else {
            return;
        };
        plugins.expanded = (plugins.expanded.as_ref() != Some(&path)).then_some(path);
        self.settings.listed.expanded_plugin = plugins.expanded.as_ref().map(|_| index);
        self.settings.selected = Setting::Plugin(index);
        self.settings.cache = None;
        self.settings.scroll_base = None;
        self.request_redraw();
    }

    pub(in crate::app) fn plugin_setting(
        &self,
        setting: Setting,
    ) -> Option<(&str, &plugin::Setting)> {
        let Setting::PluginValue(plugin, index, kind) = setting else {
            return None;
        };
        let installed = self.plugin_at(plugin)?;
        if installed.overridden || installed.duplicate.is_some() {
            return None;
        }
        let manifest = installed.manifest.as_ref().ok()?;
        let setting = manifest
            .settings
            .get(index)
            .filter(|setting| setting.kind == kind)?;
        Some((&manifest.id, setting))
    }

    pub(in crate::app) fn plugin_value(&self, setting: Setting) -> Option<&Json> {
        let (id, setting) = self.plugin_setting(setting)?;
        Some(setting.value(self.config.plugins_settings.get(id)))
    }

    /// 返回插件文本框或选项菜单的当前值。
    pub(crate) fn plugin_value_text(&self, setting: Setting) -> Option<String> {
        self.plugin_value(setting).map(plugin::setting_text)
    }

    pub(in crate::app) fn set_plugin_value(&mut self, row: Setting, value: Json) {
        let Some((id, setting)) = self.plugin_setting(row) else {
            return;
        };
        if !setting.accepts(&value) || setting.value(self.config.plugins_settings.get(id)) == &value
        {
            return;
        }
        let (id, key) = (id.to_owned(), setting.key.clone());
        self.config
            .plugins_settings
            .entry(id)
            .or_default()
            .insert(key, value);
        self.refresh_plugins();
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn choose_plugin_value(&mut self, row: Setting, index: usize) {
        if let Some(value) = self
            .plugin_setting(row)
            .and_then(|(_, setting)| setting.options.get(index))
            .cloned()
        {
            self.set_plugin_value(row, Json::String(value));
        }
    }

    pub(in crate::app) fn commit_plugin_field(&mut self, row: Setting) {
        let Some((_, setting)) = self.plugin_setting(row) else {
            return;
        };
        let Some((_, field)) = self.settings.editing.as_ref() else {
            return;
        };
        let Some(value) = setting.from_input(field.text()) else {
            self.settings.error = Some((row, t!("settings-plugin-invalid-value").to_owned()));
            self.request_redraw();
            return;
        };
        self.settings_cancel_field();
        self.set_plugin_value(row, value);
    }
}
