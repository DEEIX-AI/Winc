//! 来源中有多个插件时的选择对话框。
//!
//! 对话框沿用插件输入对话框，每个插件是一行勾选框。无法安装的插件不能勾选，下方显示原因。
//! 确认后所选的插件经「全部更新」的队列依次安装，已安装的插件仍逐个显示替换确认。

use winc_config::Json;
use winc_config::plugin::{Input, InputType};

use super::inputs::{PluginFieldKind, PluginInputField, PluginInputMode};
use super::sources::{Candidate, PluginChoice, PluginFound};
use super::*;

/// 返回选择对话框中第 `index` 个插件的一行。
fn choice_field(index: usize, item: &Candidate) -> PluginInputField {
    let (title, description, problem) = match &item.plugin {
        Ok(plugin) => {
            let (id, version) = (plugin.id.as_str(), plugin.version.as_str());
            let description = match &plugin.old {
                Some((_, old)) => t!(
                    "settings-plugin-choose-detail-installed",
                    id = id,
                    version = version,
                    installed = old
                        .as_deref()
                        .unwrap_or_else(|| t!("settings-plugin-error"))
                ),
                None => t!("settings-plugin-choose-detail", id = id, version = version),
            };
            (plugin.name.clone(), description, None)
        }
        Err(reason) => (item.folder.clone(), String::new(), Some(reason.clone())),
    };
    let spec = Input {
        key: format!("plugin{index}"),
        title,
        description,
        kind: InputType::Boolean,
        default: None,
        required: false,
        remember: false,
        placeholder: String::new(),
        constraints: Default::default(),
        options: Vec::new(),
        option_labels: Vec::new(),
        extensions: Vec::new(),
    };
    let checked = Json::Bool(problem.is_none());
    let mut field =
        PluginInputField::new(PluginFieldKind::Input, spec, Some(&checked), None, false);
    field.disabled = problem.is_some();
    field.show_error = problem.is_some();
    field.error = problem;
    field
}

impl App {
    /// 处理准备「安装插件…」所选来源的结果。
    pub(in crate::app) fn plugin_found(&mut self, result: Result<PluginFound, String>) {
        match result {
            Ok(PluginFound::One(plugin)) => self.plugin_prepared(Ok(*plugin)),
            Ok(PluginFound::Several(choice)) => self.choose_plugins(*choice),
            Err(error) => self.plugin_prepared(Err(error)),
        }
    }

    /// 显示选择对话框，列出来源中的插件，默认勾选全部可以安装的插件。
    pub(in crate::app) fn choose_plugins(&mut self, choice: PluginChoice) {
        if !self.plugins_enabled() {
            return;
        }
        let fields = choice
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| choice_field(index, item))
            .collect();
        let source = choice.source.clone();
        let mode = PluginInputMode::Choose(Box::new(choice));
        let title = t!("settings-plugin-choose-title").to_owned();
        self.show_plugin_input_dialog(
            String::new(),
            source,
            title,
            mode,
            None,
            None,
            fields,
            false,
            false,
        );
        // 第一行无法安装时，焦点落在第一个可以操作的部件上。
        if let Some(dialog) = &mut self.overlays.plugin_input
            && let Some(&first) = dialog.focus_order().first()
        {
            dialog.focus = first;
        }
    }

    /// 依次安装选择对话框中勾选的插件。
    pub(in crate::app) fn install_chosen_plugins(
        &mut self,
        choice: PluginChoice,
        fields: &[PluginInputField],
    ) {
        let chosen: Vec<InstallPlugin> = choice
            .items
            .into_iter()
            .zip(fields)
            .filter(|(_, field)| field.checked && !field.disabled)
            .filter_map(|(item, _)| item.plugin.ok())
            .collect();
        self.queue_plugin_installs(chosen);
    }
}
