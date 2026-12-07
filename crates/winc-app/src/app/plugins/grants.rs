//! 插件菜单中的权限撤销与恢复。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::layout::PluginDoc;

impl App {
    fn approval_at(&self, path: &Path) -> Option<PluginApproval> {
        self.plugins
            .as_ref()?
            .catalog
            .as_ref()?
            .plugins
            .iter()
            .find(|plugin| plugin.folder == path)?
            .approval()
    }

    pub(in crate::app) fn plugin_menu_entries(&self, path: &Path) -> Vec<MenuEntry> {
        let mut entries = vec![
            MenuEntry::Item(MenuCommand::OpenPluginSettings, true),
            MenuEntry::Item(MenuCommand::OpenPluginFolder, true),
        ];
        entries.extend(self.plugin_doc_kinds(path).into_iter().map(|kind| {
            let command = match kind {
                PluginDoc::Overview => MenuCommand::ViewPluginOverview,
                PluginDoc::Readme => MenuCommand::ViewPluginReadme,
                PluginDoc::Changelog => MenuCommand::ViewPluginChangelog,
            };
            MenuEntry::Item(command, true)
        }));
        if self.plugin_git_source_at(path).is_some() {
            entries.push(MenuEntry::Item(MenuCommand::UpdatePluginFromGit, true));
        }
        entries.push(MenuEntry::Item(MenuCommand::RemovePlugin, true));
        if let Some(approval) = self.approval_at(path)
            && let Some(grants) =
                self.state
                    .plugin_grants(&approval.id, &approval.version, &approval.permissions)
        {
            entries.extend(
                approval
                    .permissions
                    .iter()
                    .enumerate()
                    .map(|(index, permission)| {
                        MenuEntry::Item(
                            MenuCommand::PluginGrant(index, !grants.contains(permission)),
                            true,
                        )
                    }),
            );
        }
        entries
    }

    pub(in crate::app) fn plugin_grant_label(&self, index: usize, grant: bool) -> String {
        let Some(MenuTarget::Plugin(path)) =
            self.overlays.context_menu.as_ref().map(|menu| &menu.target)
        else {
            return String::new();
        };
        let Some(label) = self
            .approval_at(path)
            .and_then(|approval| approval.permissions.get(index).map(Permission::label))
        else {
            return String::new();
        };
        if grant {
            t!("settings-plugin-grant", permission = label)
        } else {
            t!("settings-plugin-revoke", permission = label)
        }
    }

    pub(in crate::app) fn change_plugin_permission(
        &mut self,
        path: &Path,
        index: usize,
        grant: bool,
    ) {
        let Some(mut approval) = self.approval_at(path) else {
            return;
        };
        let Some(permission) = approval.permissions.get(index).cloned() else {
            return;
        };
        let Some(grants) =
            self.state
                .plugin_grants(&approval.id, &approval.version, &approval.permissions)
        else {
            return;
        };
        if grants.contains(&permission) == grant {
            return;
        }
        let label = permission.label();
        approval.change = Some((permission, grant));
        if grant {
            let message = t!("settings-plugin-grant", permission = label);
            self.show_confirm(
                &message,
                t!("settings-plugin-permission-detail"),
                t!("settings-plugin-grant-button"),
                move |ok| ok.then(|| UserEvent::PluginApproved(Box::new(approval.clone()))),
            );
        } else {
            self.approve_plugin(approval);
        }
    }
}
