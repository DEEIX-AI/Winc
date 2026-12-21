//! Project and file tree menus.

use super::*;

impl App {
    /// 文件树工具栏「⋯」的菜单：列出收起的各个工具，按工具栏中的顺序排列。
    pub(in crate::app) fn tree_tools_menu(&self) -> Vec<MenuEntry> {
        winc_layout::folded_tools(self.hits.tree_tools.len())
            .iter()
            .map(|&tool| {
                let command = match tool {
                    TreeTool::NewFile => MenuCommand::NewFile,
                    TreeTool::NewFolder => MenuCommand::NewFolder,
                    TreeTool::Refresh => MenuCommand::TreeRefresh,
                    TreeTool::CollapseAll => MenuCommand::TreeCollapseAll,
                    TreeTool::Locate => MenuCommand::TreeLocate,
                };
                MenuEntry::Item(command, true)
            })
            .collect()
    }

    /// 处理对项目名的点击：在项目名下方弹出最近项目菜单。
    pub(in crate::app) fn open_project_menu(&mut self) {
        self.git_discover();
        self.git_scan_repositories();
        let hit = self.hits.project;
        self.open_button_menu(MenuButton::Project, MenuTarget::Project, menu_below(hit));
    }
}
