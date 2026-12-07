//! 「全部更新」：对有可用更新的插件依次运行「从 Git 更新」。
//!
//! 每个插件仍然显示克隆进度和替换确认。一个插件结束（已替换、已是最新、失败或被取消）
//! 之后才开始下一个。

use super::*;

impl App {
    /// 返回正在「全部更新」时为 `true`。
    pub(crate) fn plugin_update_all_running(&self) -> bool {
        self.plugins
            .as_ref()
            .is_some_and(|plugins| plugins.updates.current.is_some())
    }

    /// 停止「全部更新」，不再开始其余的插件。
    pub(in crate::app) fn stop_plugin_update_all(&mut self) {
        if let Some(plugins) = &mut self.plugins {
            plugins.updates.queue.clear();
            plugins.updates.current = None;
        }
    }

    /// 依次更新全部有可用更新的插件。
    pub(in crate::app) fn update_all_plugins(&mut self) {
        if !self.plugins_enabled()
            || self.plugin_update_all_running()
            || self.overlays.form_dialog.is_some()
            || self.overlays.alert.is_some()
        {
            return;
        }
        let Some(catalog) = self.plugins.as_ref().and_then(|p| p.catalog.clone()) else {
            return;
        };
        let queue = catalog
            .plugins
            .iter()
            .filter(|plugin| self.plugin_update_hint(plugin).0)
            .filter_map(|plugin| Some(plugin.manifest.as_ref().ok()?.id.clone()))
            .collect();
        if let Some(plugins) = &mut self.plugins {
            plugins.updates.queue = queue;
        }
        self.next_plugin_update();
    }

    /// 开始「全部更新」中的下一个插件，没有剩余时结束。
    pub(in crate::app) fn next_plugin_update(&mut self) {
        loop {
            let Some(plugins) = &mut self.plugins else {
                return;
            };
            plugins.updates.current = None;
            let Some(id) = plugins.updates.queue.pop_front() else {
                self.refresh_plugins();
                return;
            };
            let folder = plugins.catalog.as_ref().and_then(|catalog| {
                catalog
                    .plugins
                    .iter()
                    .find(|plugin| {
                        !plugin.development
                            && plugin.owns_values()
                            && plugin.manifest.as_ref().is_ok_and(|m| m.id == id)
                    })
                    .map(|plugin| plugin.folder.clone())
            });
            let Some(folder) = folder else {
                continue;
            };
            plugins.updates.current = Some((id.clone(), Step::Cloning));
            self.request_redraw();
            self.update_plugin_from_git(&folder);
            // 没有当场完成也没有开始克隆时（例如已有对话框），跳过这个插件。
            let waiting = self.plugins.as_ref().is_some_and(|plugins| {
                plugins.git.cloning()
                    || plugins.updates.current.as_ref() != Some(&(id.clone(), Step::Cloning))
            });
            if waiting {
                return;
            }
        }
    }

    /// 当前插件的克隆结束且不再继续（已是最新、失败或被取消）时开始下一个。
    pub(in crate::app) fn plugin_update_clone_ended(&mut self) {
        let cloning = self
            .plugins
            .as_ref()
            .is_some_and(|plugins| matches!(plugins.updates.current, Some((_, Step::Cloning))));
        if cloning {
            self.next_plugin_update();
        }
    }

    /// 插件 `id` 的替换确认将要显示：属于「全部更新」时记下并返回 `true`。
    pub(in crate::app) fn plugin_update_confirming(&mut self, id: &str) -> bool {
        self.set_plugin_update_step(id, &[Step::Cloning], Step::Confirming)
    }

    /// 插件 `id` 开始替换：属于「全部更新」时记下。
    pub(in crate::app) fn plugin_update_installing(&mut self, id: &str) {
        self.set_plugin_update_step(id, &[Step::Cloning, Step::Confirming], Step::Installing);
    }

    /// 插件目录操作结束：`id` 为已安装插件的标识，失败时为 `None`。属于「全部更新」的替换
    /// 结束后开始下一个。
    pub(in crate::app) fn plugin_update_installed(&mut self, id: Option<&str>) {
        let finished = self.plugins.as_ref().is_some_and(|plugins| {
            matches!(&plugins.updates.current, Some((current, Step::Installing))
                if id.is_none_or(|id| id == current))
        });
        if finished {
            self.next_plugin_update();
        }
    }

    fn set_plugin_update_step(&mut self, id: &str, from: &[Step], to: Step) -> bool {
        let Some(plugins) = &mut self.plugins else {
            return false;
        };
        match &mut plugins.updates.current {
            Some((current, step)) if current == id && from.contains(step) => {
                *step = to;
                true
            }
            _ => false,
        }
    }
}
