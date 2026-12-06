//! 设置页中的插件开关、设置项和选项。

mod page;

use winc_config::{Json, plugin};

use super::inputs::format_remembered_value;
use super::*;
use crate::layout::{PluginInputsListed, PluginValueRow};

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
        let project = self.editor.root();
        self.settings.listed.plugin_project = project.map(|path| {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            t!("settings-plugin-project-name", name = name.as_ref())
        });
        self.settings.listed.plugin_inputs = catalog
            .into_iter()
            .flat_map(|catalog| &catalog.plugins)
            .map(|installed| {
                installed.manifest.as_ref().ok().map_or_else(
                    PluginInputsListed::default,
                    |plugin| {
                        if !installed.owns_values() {
                            return PluginInputsListed {
                                has_inputs: !plugin.inputs.is_empty(),
                                ..Default::default()
                            };
                        }
                        let saved = self.state.plugin_inputs(project, &plugin.id);
                        let remembered = plugin
                            .inputs
                            .iter()
                            .filter(|input| input.remember)
                            .filter_map(|input| {
                                let value = saved?.get(&input.key)?;
                                input.accepts_type(value).then(|| {
                                    (input.title.clone(), format_remembered_value(input, value))
                                })
                            })
                            .collect();
                        PluginInputsListed {
                            has_inputs: !plugin.inputs.is_empty(),
                            has_rememberable: plugin.inputs.iter().any(|input| input.remember),
                            remembered,
                            confirmed: saved.is_some(),
                        }
                    },
                )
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
        self.sync_plugin_page();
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

    /// 插件行是否含有可展开的详细信息。
    pub(crate) fn plugin_has_details(&self, index: usize) -> bool {
        self.settings
            .listed
            .plugin_expandable
            .get(index)
            .copied()
            .unwrap_or(false)
    }

    /// 打开指定插件行的记住值编辑对话框。
    pub(in crate::app) fn open_plugin_inputs_edit(&mut self, index: usize) {
        let Some(plugin_id) = self
            .plugin_at(index)
            .and_then(|installed| installed.manifest.as_ref().ok())
            .map(|manifest| manifest.id.clone())
        else {
            return;
        };
        self.open_plugin_input_save(&plugin_id);
    }

    pub(in crate::app) fn expand_plugin_details(&mut self, index: usize) {
        if !self.plugin_has_details(index) {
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

    pub(in crate::app) fn plugin_setting(&self, row: Setting) -> Option<(&str, &plugin::Setting)> {
        let (installed, id, setting) = self.plugin_setting_definition(row)?;
        installed.owns_values().then_some((id, setting))
    }

    fn plugin_setting_definition(
        &self,
        setting: Setting,
    ) -> Option<(&InstalledPlugin, &str, &plugin::Setting)> {
        let Setting::PluginValue(plugin, index, kind) = setting else {
            return None;
        };
        let installed = self.plugin_at(plugin)?;
        let manifest = installed.manifest.as_ref().ok()?;
        let setting = manifest
            .settings
            .get(index)
            .filter(|setting| setting.kind == kind)?;
        Some((installed, &manifest.id, setting))
    }

    /// 返回设置项是否可编辑。
    pub(crate) fn plugin_value_editable(&self, row: Setting) -> bool {
        self.plugin_setting(row).is_some()
    }

    pub(in crate::app) fn plugin_value(&self, setting: Setting) -> Option<&Json> {
        let (installed, id, setting) = self.plugin_setting_definition(setting)?;
        let saved = installed
            .owns_values()
            .then(|| self.config.plugins_settings.get(id))
            .flatten();
        Some(setting.value(saved))
    }

    pub(in crate::app) fn plugin_value_changed(&self, row: Setting) -> bool {
        self.plugin_setting(row).is_some_and(|(id, setting)| {
            setting.value(self.config.plugins_settings.get(id)) != &setting.default
        })
    }

    pub(in crate::app) fn reset_plugin_value(&mut self, row: Setting) {
        self.settings_cancel_field();
        let Some((id, setting)) = self.plugin_setting(row) else {
            return;
        };
        let (id, key) = (id.to_owned(), setting.key.clone());
        let values = &mut self.config.plugins_settings;
        let Some(saved) = values.get_mut(&id) else {
            return;
        };
        if saved.remove(&key).is_none() {
            return;
        }
        if saved.is_empty() {
            values.remove(&id);
        }
        if matches!(self.settings.selected, Setting::PluginReset(..)) {
            self.settings.selected = row;
        }
        self.save_plugin_values();
    }

    pub(in crate::app) fn reset_plugin_settings(&mut self, index: usize) {
        self.settings_cancel_field();
        let Some(installed) = self.plugin_at(index) else {
            return;
        };
        if !installed.owns_values() {
            return;
        }
        let Ok(manifest) = &installed.manifest else {
            return;
        };
        let id = manifest.id.clone();
        if self.config.plugins_settings.remove(&id).is_some() {
            self.settings.selected = Setting::PluginHeader(index);
            self.save_plugin_values();
        }
    }

    /// 返回插件文本框或选项菜单显示的当前文字。
    pub(crate) fn plugin_value_text(&self, setting: Setting) -> Option<String> {
        let (installed, id, spec) = self.plugin_setting_definition(setting)?;
        let saved = installed
            .owns_values()
            .then(|| self.config.plugins_settings.get(id))
            .flatten();
        let value = spec.value(saved);
        if spec.kind == plugin::SettingType::Choice
            && let Some(text) = value.as_str()
        {
            return Some(spec.label_for(text).to_owned());
        }
        Some(plugin::setting_text(value))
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
        self.save_plugin_values();
    }

    pub(super) fn apply_plugin_setting_values(
        &mut self,
        plugin_id: &str,
        updates: &[(String, Json, Option<Json>)],
    ) {
        let mut changed = false;
        for (key, value, default) in updates {
            let is_default = default.as_ref() == Some(value);
            if is_default {
                if let Some(saved) = self.config.plugins_settings.get_mut(plugin_id)
                    && saved.remove(key).is_some()
                {
                    if saved.is_empty() {
                        self.config.plugins_settings.remove(plugin_id);
                    }
                    changed = true;
                }
            } else {
                let current = self
                    .config
                    .plugins_settings
                    .get(plugin_id)
                    .and_then(|saved| saved.get(key));
                if current != Some(value) {
                    self.config
                        .plugins_settings
                        .entry(plugin_id.to_owned())
                        .or_default()
                        .insert(key.clone(), value.clone());
                    changed = true;
                }
            }
        }
        if changed {
            self.save_plugin_values();
        }
    }

    pub(super) fn save_plugin_values(&mut self) {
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
