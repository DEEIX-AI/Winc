//! 从 Git 仓库安装与更新插件的对话框状态和后台克隆流程。

use std::sync::atomic::{AtomicU8, Ordering};

use winc_config::plugin::{PluginGitUrlError, relative_path, validate_git_url};
use winc_editor::format::Cancel;
#[cfg(test)]
use winc_editor::git::Git;

use super::install::{create_temp_dir, invalid, io_problem, prepare_from_git};
use super::*;
use crate::app::git::clone::NO_PROGRESS;
use crate::app::git::form::{FormDialog, FormKind, FormPlan};
use crate::app::git::unusable;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::layout::DialogPart;

/// 从 Git 更新插件时记录的原插件信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginGitUpdate {
    /// 已安装插件的标识。
    pub id: String,
    /// 已记录的上次克隆提交号。
    pub commit: String,
}

/// 从 Git 安装或更新插件对话框的表单状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PluginGitForm {
    /// 更新已有插件时的原插件信息，新安装时为 `None`。
    pub update: Option<PluginGitUpdate>,
}

/// 正在运行的插件 Git 克隆任务，丢弃时取消底层 `git` 进程。
#[derive(Debug)]
struct PluginGitJob {
    id: u64,
    cancel: Cancel,
}

impl Drop for PluginGitJob {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// 窗口内插件 Git 克隆的状态。
#[derive(Debug)]
pub(super) struct PluginGitState {
    started: u64,
    running: Option<PluginGitJob>,
    progress: Arc<AtomicU8>,
    #[cfg(test)]
    local: Option<Git>,
}

impl PluginGitState {
    /// 是否有正在进行的克隆。
    pub(super) fn cloning(&self) -> bool {
        self.running.is_some()
    }
}

impl Default for PluginGitState {
    fn default() -> Self {
        Self {
            started: 0,
            running: None,
            progress: Arc::new(AtomicU8::new(NO_PROGRESS)),
            #[cfg(test)]
            local: None,
        }
    }
}

/// 后台克隆并校验插件仓库的结果。
#[derive(Debug)]
pub enum PluginGitOutcome {
    /// 克隆与清单校验成功，等待安装或替换确认。
    Prepared(Box<InstallPlugin>),
    /// 远端 `HEAD` 与已记录提交一致，无需更新。
    UpToDate,
    /// 用户取消了克隆。
    Cancelled,
    /// 克隆或校验失败的原因。
    Failed(String),
}

/// 在克隆后的仓库目录中定位包含 `plugin.json` 的插件根目录。
///
/// 仓库根目录存在普通的 `plugin.json` 时直接使用根目录，否则要求第一层子目录中恰好只有一个
/// 目录包含普通的 `plugin.json`，且 `.git` 不参与匹配。
pub(crate) fn locate_cloned_plugin(repo: &Path) -> Result<PathBuf, String> {
    if fs::symlink_metadata(repo.join("plugin.json")).is_ok_and(|metadata| metadata.is_file()) {
        return Ok(repo.to_path_buf());
    }
    let mut found = None;
    for entry in fs::read_dir(repo).map_err(io_problem)? {
        let entry = entry.map_err(io_problem)?;
        if !entry.kind.is_dir() || entry.name == ".git" {
            continue;
        }
        let valid_name = entry
            .name
            .to_str()
            .is_some_and(|name| relative_path(name).is_some() && !name.contains('/'));
        if !valid_name {
            continue;
        }
        let path = entry.path();
        if fs::symlink_metadata(path.join("plugin.json")).is_ok_and(|metadata| metadata.is_file()) {
            if found.is_some() {
                return Err(invalid());
            }
            found = Some(path);
        }
    }
    found.ok_or_else(invalid)
}

/// 临时目录内克隆仓库使用的子目录名。
const CLONE_DIR: &str = "repo";

fn clone_and_prepare(
    root: PathBuf,
    url: &str,
    update: Option<PluginGitUpdate>,
    cancel: &Cancel,
    clone: impl FnOnce(&Path, &Cancel) -> Result<String, String>,
) -> PluginGitOutcome {
    let temp = match create_temp_dir(&root) {
        Ok(temp) => temp,
        Err(error) => return PluginGitOutcome::Failed(error),
    };
    let commit = match clone(temp.path(), cancel) {
        Ok(commit) => commit,
        Err(_) if cancel.is_cancelled() => return PluginGitOutcome::Cancelled,
        Err(error) => return PluginGitOutcome::Failed(error),
    };
    if cancel.is_cancelled() {
        return PluginGitOutcome::Cancelled;
    }
    if update.as_ref().is_some_and(|known| known.commit == commit) {
        return PluginGitOutcome::UpToDate;
    }
    let repo = temp.path().join(CLONE_DIR);
    let located = match locate_cloned_plugin(&repo) {
        Ok(path) => path,
        Err(error) => return PluginGitOutcome::Failed(error),
    };
    match prepare_from_git(located, root, url.to_owned(), commit, temp) {
        Ok(prepared) => PluginGitOutcome::Prepared(Box::new(prepared)),
        Err(error) => PluginGitOutcome::Failed(error),
    }
}

impl App {
    /// 返回设置页「安装插件…」按钮的菜单项。
    pub(in crate::app) fn install_plugin_menu_entries(&self) -> Vec<MenuEntry> {
        vec![
            MenuEntry::Item(MenuCommand::PickPluginFolder, true),
            MenuEntry::Item(MenuCommand::PickPluginArchive, true),
            MenuEntry::Item(MenuCommand::InstallPluginGit, true),
            MenuEntry::Item(MenuCommand::BrowseCommunityPlugins, true),
        ]
    }

    /// 打开「从 Git 地址安装插件」对话框。
    pub(in crate::app) fn open_plugin_git_dialog(&mut self) {
        if !self.plugins_enabled() || self.overlays.form_dialog.is_some() {
            return;
        }
        let kind = FormKind::PluginGit(PluginGitForm::default());
        self.show_form_dialog(kind, TextField::default(), DialogPart::Branch);
    }

    /// 预填 Git 地址并立即运行已有的 Git 安装流程。
    pub(in crate::app) fn install_plugin_from_git_url(&mut self, url: &str) {
        if !self.plugins_enabled() || self.overlays.form_dialog.is_some() {
            return;
        }
        if validate_git_url(url).is_err() {
            return;
        }
        let mut field = TextField::default();
        field.insert(url);
        let kind = FormKind::PluginGit(PluginGitForm::default());
        self.show_form_dialog(kind, field, DialogPart::Branch);
        self.submit_form_dialog();
    }

    /// 使用已记录的 Git 地址更新 `path` 处的插件。
    pub(in crate::app) fn update_plugin_from_git(&mut self, path: &Path) {
        if !self.plugins_enabled() || self.overlays.form_dialog.is_some() {
            return;
        }
        let Some((id, source)) = self.plugin_git_source_at(path) else {
            return;
        };
        let mut field = TextField::default();
        field.insert(&source.url);
        let kind = FormKind::PluginGit(PluginGitForm {
            update: Some(PluginGitUpdate {
                id,
                commit: source.commit,
            }),
        });
        self.show_form_dialog(kind, field, DialogPart::Branch);
        self.submit_form_dialog();
    }

    /// 返回 `path` 处已安装插件的标识和已记录的 Git 来源。
    pub(super) fn plugin_git_source_at(
        &self,
        path: &Path,
    ) -> Option<(String, winc_config::PluginSource)> {
        let plugin = self
            .plugins
            .as_ref()?
            .catalog
            .as_ref()?
            .plugins
            .iter()
            .find(|plugin| plugin.folder == path)?;
        if plugin.development || plugin.duplicate.is_some() {
            return None;
        }
        let manifest = plugin.manifest.as_ref().ok()?;
        let source = self.state.plugin_source(&manifest.id)?.clone();
        Some((manifest.id.clone(), source))
    }

    /// 按对话框当前输入的 Git 地址校验是否可以安装。
    pub(in crate::app) fn plugin_git_plan(&self, dialog: &FormDialog) -> FormPlan {
        let url = dialog.name.text().trim();
        let problem = if url.is_empty() || self.local_plugin_git_url(url) {
            None
        } else {
            match validate_git_url(url) {
                Ok(()) => None,
                Err(PluginGitUrlError::HttpsRequired) => Some(t!("settings-plugin-git-https-only")),
                Err(PluginGitUrlError::UserInfoForbidden) => {
                    Some(t!("settings-plugin-git-no-credentials"))
                }
            }
        };
        FormPlan {
            enabled: !url.is_empty() && problem.is_none(),
            problem: problem.map(str::to_owned),
            problem_in: None,
            confirm: t!("settings-plugin-git-install-button"),
            ..FormPlan::default()
        }
    }

    /// 提交插件 Git 安装或更新对话框，在后台克隆并校验仓库。
    pub(in crate::app) fn submit_plugin_git(&mut self) {
        if !self.plugins_enabled() {
            return;
        }
        let Some((url, update)) = self.overlays.form_dialog.as_ref().and_then(|dialog| {
            let FormKind::PluginGit(form) = &dialog.kind else {
                return None;
            };
            Some((dialog.name.text().trim().to_owned(), form.update.clone()))
        }) else {
            return;
        };
        if validate_git_url(&url).is_err() && !self.local_plugin_git_url(&url) {
            return;
        }
        let Some(root) = self.plugins_root() else {
            return;
        };
        let (id, cancel, report) = self.start_plugin_git_job();
        let (tool, shell) = (self.git.tool.clone(), self.format.formatter.shell().clone());
        let program = self.config.git_path.clone();
        #[cfg(test)]
        let local = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.git.local.clone());
        let work = move || {
            #[cfg(test)]
            if let Some(git) = local {
                return clone_and_prepare(root, &url, update, &cancel, |temp, cancel| {
                    git.clone_plugin_allowing_file(temp, &url, CLONE_DIR, cancel, report)
                });
            }
            match tool.resolve(&shell, program.as_deref()) {
                Ok(git) => clone_and_prepare(root, &url, update, &cancel, |temp, cancel| {
                    git.clone_plugin(temp, &url, CLONE_DIR, cancel, report)
                }),
                Err(error) => PluginGitOutcome::Failed(unusable(&error)),
            }
        };
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let outcome = work();
                let _ = proxy.send_event(UserEvent::PluginGitFinished(id, Box::new(outcome)));
            });
        } else {
            let outcome = work();
            self.plugin_git_finished(id, outcome);
        }
    }

    fn start_plugin_git_job(&mut self) -> (u64, Cancel, impl Fn(u8) + Send + Sync + 'static) {
        let plugins = self.plugins.get_or_insert_with(Box::default);
        plugins.git.started += 1;
        let id = plugins.git.started;
        let cancel = Cancel::default();
        plugins.git.running = Some(PluginGitJob {
            id,
            cancel: cancel.clone(),
        });
        let slot = Arc::clone(&plugins.git.progress);
        slot.store(NO_PROGRESS, Ordering::Relaxed);
        if let Some(dialog) = &mut self.overlays.form_dialog {
            dialog.running = Some(id);
            dialog.error = None;
        }
        let wake = self.link.proxy.clone();
        let report = move |percent: u8| {
            slot.store(percent, Ordering::Relaxed);
            if let Some(proxy) = &wake {
                let _ = proxy.send_event(UserEvent::GitProgress);
            }
        };
        self.request_redraw();
        (id, cancel, report)
    }

    /// 处理后台插件 Git 克隆任务的结果。
    pub(in crate::app) fn plugin_git_finished(&mut self, id: u64, outcome: PluginGitOutcome) {
        let active = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.git.running.as_ref())
            .is_some_and(|job| job.id == id);
        if active && let Some(plugins) = &mut self.plugins {
            plugins.git.running = None;
        }
        if !active || !self.plugins_enabled() {
            return;
        }
        let matching_dialog = self.overlays.form_dialog.as_ref().is_some_and(|dialog| {
            dialog.running == Some(id) && matches!(dialog.kind, FormKind::PluginGit(_))
        });
        let sequenced = self.plugin_update_all_running();
        match outcome {
            PluginGitOutcome::Cancelled => {}
            PluginGitOutcome::UpToDate => {
                if matching_dialog {
                    if let Some(dialog) = &mut self.overlays.form_dialog {
                        dialog.running = None;
                    }
                    self.close_form_dialog();
                }
                self.notify(NoticeKind::Info, t!("settings-plugin-git-up-to-date"));
            }
            PluginGitOutcome::Prepared(prepared) => {
                if matching_dialog {
                    if let Some(dialog) = &mut self.overlays.form_dialog {
                        dialog.running = None;
                    }
                    self.close_form_dialog();
                }
                self.plugin_prepared(Ok(*prepared));
            }
            PluginGitOutcome::Failed(error) => {
                if matching_dialog
                    && !sequenced
                    && let Some(dialog) = &mut self.overlays.form_dialog
                {
                    dialog.running = None;
                    dialog.error = Some(error);
                    dialog.focus = DialogPart::Branch;
                    self.request_redraw();
                } else {
                    if matching_dialog {
                        if let Some(dialog) = &mut self.overlays.form_dialog {
                            dialog.running = None;
                        }
                        self.close_form_dialog();
                    }
                    self.notify(NoticeKind::Error, error);
                }
            }
        }
        self.plugin_update_clone_ended();
    }

    /// 取消正在进行的插件 Git 克隆。
    pub(in crate::app) fn cancel_plugin_git(&mut self) {
        if let Some(plugins) = &mut self.plugins {
            plugins.git.running = None;
        }
        self.plugin_update_clone_ended();
    }

    /// 返回正在进行的插件 Git 克隆进度（0 到 100），尚未上报时返回 `None`。
    pub(crate) fn plugin_git_progress(&self) -> Option<u8> {
        let percent = self.plugins.as_ref()?.git.progress.load(Ordering::Relaxed);
        (percent != NO_PROGRESS).then_some(percent)
    }

    /// 测试中使用本机 `git` 时额外接受 `file://` 地址。
    #[cfg(test)]
    fn local_plugin_git_url(&self, url: &str) -> bool {
        url.starts_with("file://")
            && self
                .plugins
                .as_ref()
                .is_some_and(|plugins| plugins.git.local.is_some())
    }

    #[cfg(not(test))]
    fn local_plugin_git_url(&self, _url: &str) -> bool {
        false
    }

    #[cfg(test)]
    pub(crate) fn use_local_plugin_git_for_test(&mut self, git: Git) {
        self.plugins.get_or_insert_with(Box::default).git.local = Some(git);
    }

    #[cfg(test)]
    pub(crate) fn set_plugin_git_progress_for_test(&mut self, percent: u8, cancel: Cancel) {
        let plugins = self.plugins.get_or_insert_with(Box::default);
        plugins.git.started += 1;
        let id = plugins.git.started;
        plugins.git.progress.store(percent, Ordering::Relaxed);
        plugins.git.running = Some(PluginGitJob { id, cancel });
        if let Some(dialog) = &mut self.overlays.form_dialog {
            dialog.running = Some(id);
        }
    }

    #[cfg(test)]
    pub(crate) fn run_plugin_git_local_for_test(
        &mut self,
        git: &Git,
        url: &str,
        update: Option<PluginGitUpdate>,
        cancel: Cancel,
    ) {
        let root = self.plugins_root().unwrap();
        let (id, job_cancel, report) = self.start_plugin_git_job();
        if cancel.is_cancelled() {
            job_cancel.cancel();
        }
        let outcome = clone_and_prepare(root, url, update, &job_cancel, |temp, cancel| {
            git.clone_plugin_allowing_file(temp, url, CLONE_DIR, cancel, report)
        });
        self.plugin_git_finished(id, outcome);
    }
}
