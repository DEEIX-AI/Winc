//! 插件设置页「后台命令」一组：本窗口中正在运行的命令及其「停止」按钮，以及输出记录。

use super::*;

/// 插件设置页「后台命令」一组的内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PluginRunsListed {
    /// 本窗口中正在运行的命令：运行编号和标题，按开始的先后排列。
    pub(crate) running: Vec<(u64, String)>,
    /// 本窗口的输出记录中有几次运行。
    pub(crate) logged: usize,
    /// 插件是否声明了命令。没有命令、也没有运行记录的插件不显示这一组。
    pub(crate) commands: bool,
}

impl Listed {
    /// 返回插件设置页的「后台命令」一组，插件没有命令也没有运行记录时为 `None`。
    pub(super) fn plugin_runs_section(&self, plugin: usize) -> Option<Section> {
        let runs = self.plugin_runs.get(plugin)?;
        if !runs.commands && runs.logged == 0 && runs.running.is_empty() {
            return None;
        }
        let mut items: Vec<Setting> = (0..runs.running.len())
            .map(|index| Setting::PluginRun(plugin, index))
            .collect();
        items.push(Setting::PluginLog(plugin));
        Some(Section {
            title: Some(t!("settings-plugin-runs")),
            items,
        })
    }

    /// 返回插件 `plugin` 第 `index` 个正在运行的命令的运行编号和标题。
    pub(crate) fn plugin_run(&self, plugin: usize, index: usize) -> Option<&(u64, String)> {
        self.plugin_runs.get(plugin)?.running.get(index)
    }

    /// 返回插件 `plugin` 的输出记录中有几次运行。
    pub(crate) fn plugin_logged(&self, plugin: usize) -> usize {
        self.plugin_runs.get(plugin).map_or(0, |runs| runs.logged)
    }
}
