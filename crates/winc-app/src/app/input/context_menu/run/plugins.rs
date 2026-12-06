//! 执行插件设置页菜单中的命令。

use super::*;

impl App {
    pub(super) fn run_install_plugin_command(&mut self, command: MenuCommand) {
        match command {
            MenuCommand::PickPluginFolder => self.pick(Pick::PluginFolder),
            MenuCommand::PickPluginArchive => self.pick(Pick::PluginArchive),
            MenuCommand::InstallPluginGit => self.open_plugin_git_dialog(),
            MenuCommand::BrowseCommunityPlugins => self.open_community_plugins(),
            _ => {}
        }
    }

    pub(super) fn run_plugin_menu_command(&mut self, command: MenuCommand, path: PathBuf) {
        match command {
            MenuCommand::OpenPluginFolder => self.open_plugin_folder(path),
            MenuCommand::UpdatePluginFromGit => self.update_plugin_from_git(&path),
            MenuCommand::RemovePlugin => self.ask_remove_plugin(&path),
            MenuCommand::PluginGrant(index, grant) => {
                self.change_plugin_permission(&path, index, grant)
            }
            _ => {}
        }
    }

    pub(super) fn run_community_plugin_command(&mut self, command: MenuCommand, index: usize) {
        match command {
            MenuCommand::InstallCommunityPlugin => self.install_community_plugin(index),
            MenuCommand::OpenCommunityPluginUrl => self.open_community_plugin_url(index),
            _ => {}
        }
    }

    pub(super) fn run_plugin_choice_command(&mut self, command: MenuCommand, row: Setting) {
        if let MenuCommand::PluginChoice(index) = command {
            self.choose_plugin_value(row, index);
        }
    }
}
