//! 命令「打开助理」：在快速打开的卡片里列出本机已安装的 AI 编程助理 CLI（见 [`found`]），键入
//! 文字筛选；选中后在侧边面板新开一个终端，运行它的启动指令。

use winc_i18n::t;

use super::found::{self, Agent};
use crate::app::input::palette::{matched, needle, rate};
use crate::app::terminal::{DEFAULT_HEIGHT, Dock};
use crate::app::{App, Focus};

/// 面板中列出的助理。
#[derive(Debug, Default)]
pub(crate) struct AgentList {
    /// 找到的助理，按 [`found::agents`] 的顺序。
    pub(crate) found: Vec<Agent>,
}

impl AgentList {
    /// 名字后面淡色写出的说明：可执行文件的路径。
    pub(crate) fn detail(&self, agent: &Agent) -> String {
        winc_editor::display_path(&agent.path, None)
    }
}

impl App {
    /// 命令「打开助理」：在面板中列出找到的助理。
    pub(in crate::app) fn open_agent_picker(&mut self) {
        self.finish_name_input();
        let shell = self.format.formatter.shell();
        let path = shell.path_now().or_else(|| std::env::var_os("PATH"));
        let found = found::agents(path.as_deref());
        let picker = &mut self.overlays.picker;
        picker.places = None;
        picker.branch_rows = None;
        picker.location_rows = None;
        picker.folders = false;
        picker.recent_files = false;
        picker.vim_list = None;
        picker.remote = None;
        picker.languages = false;
        picker.snippets = false;
        picker.notices = false;
        picker.python = None;
        picker.agents = Some(AgentList { found });
        picker.open = true;
        picker.doc = self.editor.active().map(|d| d.id);
        picker.input.set_text("");
        self.set_focus(Focus::Picker);
        self.picker_refresh();
        self.overlays.picker.selected = 0;
        self.relayout();
        self.picker_reveal();
        self.reset_blink();
        self.request_redraw();
    }

    /// 按查询筛选：没有查询时按顺序列出，否则按名字匹配排序。
    pub(in crate::app) fn agent_picker_refresh(&mut self) {
        let query = self.overlays.picker.input.text().to_owned();
        let Some(list) = self.overlays.picker.agents.as_ref() else {
            return;
        };
        let needle = needle(&query);
        let mut ranked: Vec<(u32, usize)> = list
            .found
            .iter()
            .enumerate()
            .filter_map(|(hit, agent)| match needle.is_empty() {
                true => Some((0, hit)),
                false => rate(&needle, agent.name).map(|score| (score, hit)),
            })
            .collect();
        ranked.sort_by_key(|&(score, hit)| (score, hit));
        self.overlays.picker.hits = ranked.into_iter().map(|(_, hit)| hit).collect();
    }

    /// 第 `row` 行（`Picker::hits` 中的下标）的名字中命中查询的字符下标，绘制时标出。
    pub(crate) fn agent_matched(&self, row: usize) -> Vec<usize> {
        let picker = &self.overlays.picker;
        let needle = needle(picker.input.text());
        let Some(list) = picker.agents.as_ref() else {
            return Vec::new();
        };
        (picker.hits.get(row))
            .and_then(|&hit| list.found.get(hit))
            .map_or_else(Vec::new, |agent| matched(&needle, agent.name))
    }

    /// 在侧边面板新开一个终端，运行选中助理的启动指令。
    pub(in crate::app) fn agent_picker_accept(&mut self) {
        let picker = &self.overlays.picker;
        let Some(agent) = picker
            .hits
            .get(picker.selected)
            .and_then(|&hit| picker.agents.as_ref()?.found.get(hit))
        else {
            return;
        };
        let name = agent.name;
        let command = agent.command.to_owned();
        self.close_picker();
        self.open_other_dock_for_agent();
        self.new_terminal_tab_with(Vec::new(), Some(command));
        self.flash(t!("terminal-agent-opened", name = name));
    }

    /// 展开侧边面板（不影响默认面板），焦点放进去，供新建助理的终端标签使用。
    fn open_other_dock_for_agent(&mut self) {
        self.hide_aux_tab(Dock::Other);
        let group = self.ensure_terminal_dock_group(Dock::Other);
        self.blur_terminal_tab();
        self.rotate_terminal_group(group);
        self.reveal_terminal_dock(Dock::Other);
        self.set_dock_open(Dock::Other, true);
        if self.terminal.height <= 0.0 {
            self.terminal.height = DEFAULT_HEIGHT;
        }
        self.set_focus(Focus::Terminal);
    }
}
