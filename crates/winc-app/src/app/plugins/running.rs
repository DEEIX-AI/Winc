//! 本窗口中正在后台运行的插件命令：登记各次运行的取消句柄和运行途中的输出，供按钮显示运行
//! 状态、停止运行和随时写入输出记录。

use winc_editor::shell::Cancel;

use super::logs::LiveOutput;
use super::*;
use crate::layout::PluginRunsListed;

/// 一次正在后台运行的插件命令。
#[derive(Debug)]
pub(crate) struct RunningCommand {
    /// 本窗口内的运行编号。
    pub(crate) run: u64,
    /// 所属插件的标识。
    pub(crate) plugin: String,
    /// 命令的完整标识。
    pub(crate) command: String,
    /// 命令的标题。
    pub(crate) title: String,
    /// 取消这次运行的句柄。
    cancel: Cancel,
    /// 运行途中读到、尚未写入输出记录的输出。
    pub(in crate::app) live: LiveOutput,
}

/// 本窗口中正在后台运行的插件命令，按开始的先后排列。
#[derive(Debug, Default)]
pub(crate) struct Running {
    /// 下一次运行的编号。
    next: u64,
    commands: Vec<RunningCommand>,
}

impl Running {
    /// 登记插件 `plugin` 的命令 `command`（标题为 `title`）开始运行，运行途中的输出存入
    /// `live`，返回运行编号和取消句柄。
    pub(in crate::app) fn start(
        &mut self,
        plugin: &str,
        command: &str,
        title: &str,
        live: LiveOutput,
    ) -> (u64, Cancel) {
        self.next += 1;
        let cancel = Cancel::default();
        self.commands.push(RunningCommand {
            run: self.next,
            plugin: plugin.to_owned(),
            command: command.to_owned(),
            title: title.to_owned(),
            cancel: cancel.clone(),
            live,
        });
        (self.next, cancel)
    }

    /// 返回全部正在运行的命令，按开始的先后排列。
    pub(in crate::app) fn commands(&self) -> impl Iterator<Item = &RunningCommand> {
        self.commands.iter()
    }

    /// 移除已结束的运行 `run`，返回它的登记。
    pub(in crate::app) fn finish(&mut self, run: u64) -> Option<RunningCommand> {
        let index = self
            .commands
            .iter()
            .position(|command| command.run == run)?;
        Some(self.commands.remove(index))
    }

    /// 命令 `command`（完整标识）是否正在运行。
    pub(in crate::app) fn contains(&self, command: &str) -> bool {
        self.commands
            .iter()
            .any(|running| running.command == command)
    }

    /// 返回插件 `plugin` 正在运行的命令，按开始的先后排列。
    pub(in crate::app) fn of_plugin<'a>(
        &'a self,
        plugin: &'a str,
    ) -> impl Iterator<Item = &'a RunningCommand> {
        self.commands
            .iter()
            .filter(move |running| running.plugin == plugin)
    }

    /// 停止命令 `command`（完整标识）的全部运行，返回是否有正在运行的。
    pub(in crate::app) fn stop_command(&self, command: &str) -> bool {
        let mut found = false;
        for running in self
            .commands
            .iter()
            .filter(|running| running.command == command)
        {
            running.cancel.cancel();
            found = true;
        }
        found
    }

    /// 停止运行 `run`，返回它是否还在运行。
    pub(in crate::app) fn stop(&self, run: u64) -> bool {
        let found = self.commands.iter().find(|running| running.run == run);
        found.inspect(|running| running.cancel.cancel()).is_some()
    }
}

/// 返回已安装插件的标识，清单无法读取时为 `None`。
pub(super) fn installed_id(installed: &InstalledPlugin) -> Option<&str> {
    installed
        .manifest
        .as_ref()
        .ok()
        .map(|plugin| plugin.id.as_str())
}

impl App {
    /// 返回插件列表中第 `index` 个插件的标识。
    pub(in crate::app) fn plugin_id_at(&self, index: usize) -> Option<String> {
        let catalog = self.plugins.as_ref()?.catalog.as_ref()?;
        installed_id(catalog.plugins.get(index)?).map(str::to_owned)
    }

    /// 按正在运行的命令和输出记录重新列出各插件设置页「后台命令」一组的内容。
    pub(in crate::app) fn refresh_plugin_runs(&mut self) {
        let catalog = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.catalog.as_ref());
        let runs = &self.plugin_command_runs;
        let listed = catalog.map_or_else(Vec::new, |catalog| {
            (catalog.plugins.iter())
                .map(|installed| {
                    let id = installed_id(installed).unwrap_or_default();
                    PluginRunsListed {
                        running: (runs.running.of_plugin(id))
                            .map(|running| (running.run, running.title.clone()))
                            .collect(),
                        logged: runs.logs.runs(id),
                        commands: (installed.manifest.as_ref())
                            .is_ok_and(|plugin| !plugin.commands.is_empty()),
                    }
                })
                .collect()
        });
        self.settings.listed.plugin_runs = listed;
        // 选中的运行已结束时改选输出记录一行，不落到换到同一位置的其他运行上。
        if let Setting::PluginRun(plugin, run) = self.settings.selected
            && self.settings.listed.plugin_run(plugin, run).is_none()
        {
            self.settings.selected = Setting::PluginLog(plugin);
        }
    }

    /// 命令 `command`（完整标识）是否正在本窗口的后台运行，或在等待需要的程序的查找结果，
    /// 找到后开始运行。
    pub(in crate::app) fn plugin_command_running(&self, command: &str) -> bool {
        let runs = &self.plugin_command_runs;
        runs.running.contains(command) || runs.requires.waiting(command)
    }

    /// 停止命令 `command`（完整标识）在本窗口的全部后台运行，等待查找结果的不再开始运行，
    /// 返回是否有这样的运行。
    pub(in crate::app) fn stop_plugin_command(&mut self, command: &str) -> bool {
        let waiting = self.plugin_command_runs.requires.cancel(command);
        let found = self.plugin_command_runs.running.stop_command(command);
        self.request_redraw();
        found || waiting
    }

    /// 插件设置页正在运行的命令一行的「停止」：停止第 `plugin` 个插件的运行 `run`，运行已结束
    /// 时什么也不做。
    pub(in crate::app) fn stop_plugin_page_run(&mut self, plugin: usize, run: u64) {
        if self.settings.listed.plugin_run(plugin, run).is_some() {
            self.plugin_command_runs.running.stop(run);
            self.request_redraw();
        }
    }
}
