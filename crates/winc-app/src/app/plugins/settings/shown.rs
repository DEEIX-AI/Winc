//! 插件设置页「按钮与命令」一组的内容：按当前标签判断插件声明的每个按钮和命令是否显示，不显示
//! 时说明原因。

use winc_config::plugin::ButtonLocation;

use winc_config::plugin::Platforms;

use super::super::hidden::{self, Clause, Hidden, Need, Shown};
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

/// 同一按钮或命令按系统分开写的各条：清单中的序号与整组适用的系统。
struct Variants {
    rows: Vec<usize>,
    platforms: Platforms,
}

/// 把 `items` 中键相同、适用系统互不重叠的各条合成一组，各组按其第一条在清单中的顺序排列。
/// `items` 依次给出每条的键和适用的系统，没有限定系统的条目自成一组。
fn variants<K: PartialEq>(items: impl Iterator<Item = (K, Option<Platforms>)>) -> Vec<Variants> {
    let mut groups: Vec<(K, Variants)> = Vec::new();
    for (row, (key, platforms)) in items.enumerate() {
        let joined = platforms.and_then(|platforms| {
            let group = groups.iter_mut().find(|(seen, group)| {
                *seen == key
                    && !group.platforms.is_empty()
                    && platforms.without(group.platforms) == platforms
            });
            group.map(|(_, group)| (group, platforms))
        });
        match joined {
            Some((group, platforms)) => {
                group.rows.push(row);
                group.platforms = group.platforms.union(platforms);
            }
            None => groups.push((
                key,
                Variants {
                    rows: vec![row],
                    platforms: platforms.unwrap_or_default(),
                },
            )),
        }
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

/// 不显示的原因是否只是运行主机的系统不在适用的系统之中。
fn other_system(hidden: Hidden) -> bool {
    matches!(
        hidden,
        Hidden::Platform(_)
            | Hidden::When(Clause::Platforms)
            | Hidden::Command(_, Need::Platform | Need::When(Clause::Platforms))
    )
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
    /// 同一按钮或命令按系统分开写的各条合为一行，见 [`variants`]。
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
        let buttons = (plugin.buttons.iter()).map(|button| {
            (
                (button.title.as_str(), button.location),
                button.when.platforms,
            )
        });
        for group in variants(buttons) {
            let button = &plugin.buttons[group.rows[0]];
            let shown = (group.rows.iter()).filter_map(|&row| {
                let location = plugin.buttons[row].location;
                blocked.or_else(|| self.plugin_button_shown(index, row, location))
            });
            if let Some(line) = self.variant_line(
                &button.title,
                button_kind(button.location),
                (shown.collect(), &group),
                &button.when,
            ) {
                lines.push(line);
            }
        }
        let commands =
            (plugin.commands.iter()).map(|command| (command.id.as_str(), Some(command.platforms)));
        for group in variants(commands) {
            let command = &plugin.commands[group.rows[0]];
            let shown = (group.rows.iter()).filter_map(|&row| {
                blocked.or_else(|| self.plugin_command_shown(index, &plugin.id, row))
            });
            if let Some(line) = self.variant_line(
                &command.run.name,
                t!("settings-plugin-shown-command"),
                (shown.collect(), &group),
                &command.when,
            ) {
                lines.push(line);
            }
        }
        lines
    }

    /// 返回一组按系统分开写的按钮或命令合成的一行。`shown` 为组中各条的显示情况：有一条显示时
    /// 按这一条说明，否则按第一条不是因系统不符而不显示的说明。各条都因系统不符而不显示时，
    /// 原因列出整组适用的系统。组中有多条时种类后写出整组适用的系统。没有可说明的条目时为
    /// `None`。
    fn variant_line(
        &self,
        title: &str,
        kind: &str,
        (shown, group): (Vec<Result<Shown, Hidden>>, &Variants),
        when: &winc_config::plugin::When,
    ) -> Option<PluginShownLine> {
        let first = *shown.first()?;
        let chosen = (shown.iter().find(|shown| shown.is_ok()))
            .or_else(|| (shown.iter()).find(|shown| !shown.is_err_and(other_system)))
            .copied();
        let several = group.rows.len() > 1;
        let names = hidden::platform_names(group.platforms);
        let kind = match several {
            true => t!(
                "settings-plugin-shown-systems",
                kind = kind,
                platforms = names.as_str()
            ),
            false => kind.to_owned(),
        };
        let mut line = self.shown_line(title, &kind, chosen.unwrap_or(first), when);
        if several && chosen.is_none() {
            line.detail = t!("settings-plugin-hidden-platform", platforms = names);
        }
        Some(line)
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
