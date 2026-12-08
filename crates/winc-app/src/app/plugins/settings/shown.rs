//! 插件设置页「按钮与命令」一组的内容：按当前标签判断插件声明的每个按钮和命令是否显示，不显示
//! 时说明原因。

use winc_config::plugin::ButtonLocation;

use super::super::hidden::{self, Hidden, Shown};
use super::*;
use crate::layout::PluginShownLine;

/// 返回栏 `bar` 上按钮的种类名称。
fn button_kind(bar: ButtonLocation) -> &'static str {
    match bar {
        ButtonLocation::TabBar => t!("settings-plugin-shown-tab-bar"),
        ButtonLocation::Toolbar => t!("settings-plugin-shown-toolbar"),
        ButtonLocation::StatusBar => t!("settings-plugin-shown-status-bar"),
    }
}

impl App {
    /// 按当前标签重新判断打开着的插件设置页中各按钮和命令是否显示，内容改变时重绘。
    pub(crate) fn refresh_plugin_shown(&mut self) {
        let page = self
            .settings
            .listed
            .plugin_page
            .filter(|_| self.settings.open);
        let lines = page.map_or_else(Vec::new, |index| self.plugin_shown_lines(index));
        if self.settings.listed.plugin_shown != lines {
            self.settings.listed.plugin_shown = lines;
            self.request_redraw();
        }
    }

    /// 返回插件目录中第 `index` 个插件的「按钮与命令」各行：先按清单顺序列出按钮，再列出命令。
    fn plugin_shown_lines(&self, index: usize) -> Vec<PluginShownLine> {
        let Some(plugins) = &self.plugins else {
            return Vec::new();
        };
        let Some(installed) = (plugins.catalog.as_ref()).and_then(|c| c.plugins.get(index)) else {
            return Vec::new();
        };
        let Ok(plugin) = &installed.manifest else {
            return Vec::new();
        };
        let global = &self.config.plugins_active;
        let blocked = hidden::blocked(installed, &self.state, global, plugins.project.as_ref());
        let blocked = blocked.map(|blocked| Err(Hidden::Blocked(blocked)));
        let mut lines = Vec::new();
        for (row, button) in plugin.buttons.iter().enumerate() {
            let shown = blocked.or_else(|| self.plugin_button_shown(index, row, button.location));
            if let Some(shown) = shown {
                let kind = button_kind(button.location);
                lines.push(self.shown_line(&button.title, kind, shown, &button.when));
            }
        }
        for (row, command) in plugin.commands.iter().enumerate() {
            let shown = blocked.or_else(|| self.plugin_command_shown(index, &plugin.id, row));
            if let Some(shown) = shown {
                let kind = t!("settings-plugin-shown-command");
                lines.push(self.shown_line(&command.run.name, kind, shown, &command.when));
            }
        }
        lines
    }

    /// 返回插件目录中第 `plugin` 个插件（标识为 `id`）清单里第 `row` 个命令在命令面板中的显示
    /// 情况，沿用命令面板筛选命令的判断。命令不在已收集的贡献中时为 `None`。
    fn plugin_command_shown(
        &self,
        plugin: usize,
        id: &str,
        row: usize,
    ) -> Option<Result<Shown, Hidden>> {
        let all = self.contributions()?;
        if let Some(&(_, hidden)) = all.skipped_commands.get(&(plugin, row)) {
            return Some(Err(hidden));
        }
        let index = (all.commands.iter())
            .position(|command| command.plugin_id == id && command.row == row)?;
        let need = self
            .plugin_command_context()
            .unavailable(&all.commands[index]);
        Some(need.map_or(Ok(Shown::Palette), |need| Err(Hidden::Command(index, need))))
    }

    /// 返回一行的内容。`when` 为按钮或命令自身的显示条件，用于说明其中不成立的一项。
    fn shown_line(
        &self,
        title: &str,
        kind: &str,
        shown: Result<Shown, Hidden>,
        when: &winc_config::plugin::When,
    ) -> PluginShownLine {
        let detail = match shown {
            Ok(Shown::Bar) => String::new(),
            Ok(Shown::More) => t!("settings-plugin-shown-more").to_owned(),
            Ok(Shown::Palette) => t!("settings-plugin-shown-palette").to_owned(),
            Err(hidden) => self.hidden_text(hidden, when),
        };
        PluginShownLine {
            title: title.to_owned(),
            kind: kind.to_owned(),
            shown: shown.is_ok(),
            detail,
        }
    }
}
