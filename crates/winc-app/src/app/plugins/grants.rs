//! 插件菜单中的权限撤销与恢复，以及开发中的插件改变权限声明后的批准。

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
        let mut entries = vec![MenuEntry::Item(MenuCommand::OpenPluginFolder, true)];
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
                    .plugin_grants(approval.key(), &approval.version, &approval.permissions)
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
                .plugin_grants(approval.key(), &approval.version, &approval.permissions)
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

    /// 开发中的插件改了版本或权限声明后沿用原有的批准，插件不因此关闭。
    ///
    /// 新声明的权限不授予。插件开启着时，每个插件用一条提示请用户允许这些权限。
    pub(super) fn carry_development_approvals(&mut self) {
        let Some(catalog) = (self.plugins.as_ref()).and_then(|plugins| plugins.catalog.clone())
        else {
            return;
        };
        let mut carried = Vec::new();
        for plugin in catalog.plugins.iter().filter(|plugin| plugin.development) {
            let Some(approval) = plugin.approval() else {
                continue;
            };
            let (key, version, declared) =
                (approval.key(), &approval.version, &approval.permissions);
            if self.state.plugin_grants(key, version, declared).is_some() {
                continue;
            }
            let Some(added) = self.state.carry_plugin_approval(key, version, declared) else {
                continue;
            };
            let project = self
                .plugins
                .as_ref()
                .and_then(|plugins| plugins.project.as_ref());
            let on = status(plugin, &self.state, &self.config.plugins_active, project);
            if on == PluginStatus::On && !added.is_empty() {
                let labels: Vec<String> = added.iter().map(Permission::label).collect();
                let message = t!(
                    "settings-plugin-new-permissions",
                    name = plugin.name(),
                    permissions = labels.join(", ")
                );
                let action =
                    NoticeAction::GrantPluginPermissions(Box::new((approval.clone(), added)));
                self.notify_with(NoticeKind::Warning, message, action);
            }
            carried.push(approval);
        }
        if !carried.is_empty() {
            self.update_state(move |state| {
                for approval in &carried {
                    let (key, version) = (approval.key(), &approval.version);
                    state.carry_plugin_approval(key, version, &approval.permissions);
                }
            });
        }
    }

    /// 授予开发中的插件新声明的权限 `added`。插件此后又改了版本或权限声明时不做任何事。
    pub(in crate::app) fn grant_plugin_permissions(
        &mut self,
        approval: PluginApproval,
        added: Vec<Permission>,
    ) {
        if self.approval_at(&approval.folder).as_ref() != Some(&approval) {
            return;
        }
        self.update_state(move |state| {
            for permission in &added {
                let (key, version) = (approval.key(), &approval.version);
                state.set_plugin_grant(key, version, &approval.permissions, permission, true);
            }
        });
        self.refresh_plugins();
        self.request_redraw();
    }
}
