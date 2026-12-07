//! 从 Git 安装的插件的更新检查与更新提示。
//!
//! 检查用 `git ls-remote` 读取远端默认分支的提交号，与记录的提交号不同即有更新。插件位于仓库
//! 子目录且记下了树对象号时，再不下载文件内容地读取远端的目录树：插件目录没有变化时不算更新，
//! 记录的提交号改为远端的提交号。检查时刻与结果保存在状态文件中，多个窗口和重新启动之间共用。

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use winc_config::{PluginSource, State};
use winc_editor::format::Cancel;
use winc_editor::git::PluginTrees;

use super::*;
use crate::app::git::unusable;
use crate::app::input::context_menu::MenuLabel;

mod all;

/// 插件模块载入后到第一次后台检查的等待时间（60 秒）。
const FIRST_DELAY: Duration = Duration::from_secs(60);

/// 两次后台检查之间至少相隔的系统时间（24 小时，秒）。
const CHECK_INTERVAL: u64 = 24 * 60 * 60;

/// 打开插件页时，距上次检查超过该时间（1 小时，秒）才再次检查。
const PAGE_INTERVAL: u64 = 60 * 60;

/// 后台检查到期后复查的间隔（1 小时）：是否到期按状态文件中的系统时间判断，计时器只决定
/// 何时再看一次。
const RECHECK: Duration = Duration::from_secs(60 * 60);

/// 读取仓库地址对应的远端提交号，可在线程之间共享。
type RemoteHead = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// 在检查线程内读取仓库地址对应的远端提交号。
type ReadHead = Box<dyn Fn(&str) -> Result<String, String>>;

/// 读取仓库地址对应的远端提交号与根目录下各子目录的树对象号，可在线程之间共享。
type RemoteTrees = Arc<dyn Fn(&str) -> Result<PluginTrees, String> + Send + Sync>;

/// 在检查线程内读取仓库地址对应的远端提交号与目录树。
type ReadTrees = Box<dyn Fn(&str) -> Result<PluginTrees, String>>;

/// 一个需要检查的插件：标识、来源与插件目录在已记录提交中的树对象号。
type Target = (String, PluginSource, Option<String>);

/// 各插件标识及其远端提交号或失败原因。
type Results = Vec<(String, Result<String, String>)>;

/// 正在后台进行的一次检查，丢弃时终止仍在运行的 `git`。
#[derive(Debug)]
struct CheckJob {
    id: u64,
    cancel: Cancel,
}

impl Drop for CheckJob {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// 「全部更新」或依次安装中当前一步所处的阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// 正在克隆仓库并校验新版本，此时记录的是仓库地址。
    Cloning,
    /// 插件已准备好，将要显示替换确认或开始替换。
    Ready,
    /// 等待用户回答替换确认。
    Confirming,
    /// 正在替换插件目录。
    Installing,
}

/// 窗口内插件更新检查与「全部更新」的状态。
#[derive(Default)]
pub(super) struct PluginUpdateState {
    due: Option<Instant>,
    started: u64,
    running: Option<CheckJob>,
    /// 「全部更新」中尚未克隆的仓库地址及其中要更新的插件。
    queue: std::collections::VecDeque<(String, Vec<git::PluginGitUpdate>)>,
    /// 已准备好、等待依次确认或安装的插件。
    pending: std::collections::VecDeque<InstallPlugin>,
    /// 当前一步：克隆时为仓库地址，其余阶段为插件标识。
    current: Option<(String, Step)>,
    #[cfg(test)]
    remote: Option<RemoteHead>,
    #[cfg(test)]
    trees: Option<RemoteTrees>,
}

impl std::fmt::Debug for PluginUpdateState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginUpdateState")
            .field("due", &self.due)
            .field("running", &self.running)
            .field("queue", &self.queue)
            .field("pending", &self.pending.len())
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}

/// 后台检查的结果。
#[derive(Debug)]
pub struct PluginUpdateReport {
    job: u64,
    /// 是否由本窗口取得这次检查，其他窗口或进程已在同一时段检查时为 `false`。
    claimed: bool,
    /// 开始检查的时刻（自 Unix 纪元起的秒数）。
    checked: u64,
    /// 各插件标识及其远端提交号或失败原因。
    results: Results,
    /// 远端提交变化而插件目录没有变化的插件标识，以及检查时记录的提交号。
    unchanged: Vec<(String, String)>,
}

fn epoch_seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn check_due(checked: Option<u64>, now: u64, interval: u64) -> bool {
    checked.is_none_or(|checked| checked > now || now - checked >= interval)
}

/// 读取各插件仓库的远端提交号，同一仓库只读取一次，结果用于从它安装的每个插件。
///
/// 提交号与记录不同、插件位于仓库子目录且记下了树对象号时，用 `trees` 读取远端的目录树，同样
/// 每个仓库只读一次。插件目录的树对象号没有变化的插件另外列出，附带检查时记录的提交号。读不到
/// 目录树时按提交号判断。
fn read_remotes(
    targets: Vec<Target>,
    cancel: &Cancel,
    read: impl Fn(&str) -> Result<String, String>,
    trees: impl Fn(&str) -> Result<PluginTrees, String>,
) -> (Results, Vec<(String, String)>) {
    let mut heads: Vec<(String, Result<String, String>)> = Vec::new();
    let mut listed: Vec<(String, Result<PluginTrees, String>)> = Vec::new();
    let mut results = Vec::with_capacity(targets.len());
    let mut unchanged = Vec::new();
    for (id, source, tree) in targets {
        if cancel.is_cancelled() {
            break;
        }
        let repository = source.repository();
        let mut result = match heads.iter().find(|(seen, _)| *seen == repository) {
            Some((_, result)) => result.clone(),
            None => {
                let result = read(&source.url);
                heads.push((repository.clone(), result.clone()));
                result
            }
        };
        if let (Ok(remote), Some(path), Some(tree)) = (&result, &source.path, &tree)
            && *remote != source.commit
            && !cancel.is_cancelled()
        {
            let found = match listed.iter().find(|(seen, _)| *seen == repository) {
                Some((_, found)) => found.clone(),
                None => {
                    let found = trees(&source.url);
                    listed.push((repository, found.clone()));
                    found
                }
            };
            if let Ok((commit, folders)) = found {
                if folders.iter().any(|(name, id)| name == path && id == tree) {
                    unchanged.push((id.clone(), source.commit.clone()));
                }
                result = Ok(commit);
            }
        }
        results.push((id, result));
    }
    (results, unchanged)
}

impl App {
    /// 插件模块开启且用户没有关闭「检查插件更新」。
    pub(in crate::app) fn plugin_updates_on(&self) -> bool {
        self.plugins_enabled() && self.config.plugins_check_updates != Some(false)
    }

    /// 后台检查的计时：插件目录载入 60 秒后第一次检查，之后每小时按状态文件中的检查时刻
    /// 判断是否已满 24 小时。返回下一次唤醒的时刻。
    pub(in crate::app) fn plugin_update_tick(&mut self, now: Instant) -> Option<Instant> {
        self.plugin_update_tick_at(now, SystemTime::now())
    }

    /// 与 [`App::plugin_update_tick`] 相同，系统时间由 `wall` 给出。
    pub(in crate::app) fn plugin_update_tick_at(
        &mut self,
        now: Instant,
        wall: SystemTime,
    ) -> Option<Instant> {
        let on = self.plugin_updates_on();
        let plugins = self.plugins.as_mut()?;
        if !on || plugins.catalog.is_none() {
            plugins.updates.due = None;
            return None;
        }
        let due = *plugins.updates.due.get_or_insert(now + FIRST_DELAY);
        if now < due {
            return Some(due);
        }
        plugins.updates.due = Some(now + RECHECK);
        self.check_plugin_updates(wall, CHECK_INTERVAL);
        Some(now + RECHECK)
    }

    /// 打开插件页时距上次检查已超过 1 小时则检查。
    pub(in crate::app) fn plugin_updates_page_opened(&mut self) {
        self.plugin_updates_page_opened_at(SystemTime::now());
    }

    /// 与 [`App::plugin_updates_page_opened`] 相同，系统时间由 `wall` 给出。
    pub(in crate::app) fn plugin_updates_page_opened_at(&mut self, wall: SystemTime) {
        self.check_plugin_updates(wall, PAGE_INTERVAL);
    }

    /// 返回有 Git 来源、需要检查的插件标识、来源与树对象号。开发插件和重复的插件不检查。
    fn plugin_update_targets(&self) -> Vec<Target> {
        let Some(catalog) = self.plugins.as_ref().and_then(|p| p.catalog.as_ref()) else {
            return Vec::new();
        };
        catalog
            .plugins
            .iter()
            .filter(|plugin| !plugin.development && plugin.owns_values())
            .filter_map(|plugin| {
                let id = &plugin.manifest.as_ref().ok()?.id;
                let source = self.state.plugin_source(id)?;
                let tree = self.state.plugin_source_tree(id).map(str::to_owned);
                Some((id.clone(), source.clone(), tree))
            })
            .collect()
    }

    /// 距上次检查已满 `interval` 秒时在后台逐个仓库检查插件。
    ///
    /// 先按内存中的状态判断，再在后台读改写状态文件时取得这次检查：其他窗口或进程已在
    /// 这段时间内检查过时放弃。
    fn check_plugin_updates(&mut self, wall: SystemTime, interval: u64) {
        if !self.plugin_updates_on()
            || self
                .plugins
                .as_ref()
                .is_none_or(|plugins| plugins.updates.running.is_some())
        {
            return;
        }
        let now = epoch_seconds(wall);
        if !check_due(self.state.plugin_updates_checked(), now, interval) {
            return;
        }
        let targets = self.plugin_update_targets();
        let Some(dir) = self.plugins_root().filter(|_| !targets.is_empty()) else {
            return;
        };
        let path = self.store.state_path.clone();
        if path.is_none() && !self.state.claim_plugin_update_check(now, interval) {
            return;
        }
        let current = self.state.clone();
        let cancel = Cancel::default();
        let Some(plugins) = &mut self.plugins else {
            return;
        };
        plugins.updates.started += 1;
        let job = plugins.updates.started;
        plugins.updates.running = Some(CheckJob {
            id: job,
            cancel: cancel.clone(),
        });
        #[cfg(test)]
        let (fake, fake_trees) = (
            plugins.updates.remote.clone(),
            plugins.updates.trees.clone(),
        );
        #[cfg(not(test))]
        let (fake, fake_trees): (Option<RemoteHead>, Option<RemoteTrees>) = (None, None);
        let (tool, shell) = (self.git.tool.clone(), self.format.formatter.shell().clone());
        let program = self.config.git_path.clone();
        let work = move || {
            let claimed = path.is_none_or(|path| {
                let mut claimed = false;
                let _ = State::update(&path, &current, |state| {
                    claimed = state.claim_plugin_update_check(now, interval);
                });
                claimed
            });
            let (results, unchanged) = if claimed {
                let (read, trees): (ReadHead, ReadTrees) = match fake {
                    Some(fake) => (
                        Box::new(move |url| fake(url)),
                        match fake_trees {
                            Some(trees) => Box::new(move |url| trees(url)),
                            None => Box::new(|_| Err(String::new())),
                        },
                    ),
                    None => match tool.resolve(&shell, program.as_deref()) {
                        Ok(git) => {
                            let (head, head_dir, head_cancel) =
                                (git.clone(), dir.clone(), cancel.clone());
                            let cancel = cancel.clone();
                            (
                                Box::new(move |url| {
                                    head.plugin_remote_head(&head_dir, url, &head_cancel)
                                }),
                                Box::new(move |url| {
                                    let temp = super::install::create_temp_dir(&dir)?;
                                    let clone = git::CLONE_DIR;
                                    git.plugin_remote_trees(temp.path(), url, clone, &cancel)
                                }),
                            )
                        }
                        Err(error) => {
                            let reason = unusable(&error);
                            (
                                Box::new(move |_| Err(reason.clone())),
                                Box::new(|_| Err(String::new())),
                            )
                        }
                    },
                };
                read_remotes(targets, &cancel, read, trees)
            } else {
                (Vec::new(), Vec::new())
            };
            PluginUpdateReport {
                job,
                claimed,
                checked: now,
                results,
                unchanged,
            }
        };
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let report = work();
                let _ = proxy.send_event(UserEvent::PluginUpdatesChecked(Box::new(report)));
            });
        } else {
            let report = work();
            self.plugin_updates_checked(report);
        }
    }

    /// 处理后台检查的结果：保存到状态文件，发现此前未提示过的远端提交时提示一次。
    pub(in crate::app) fn plugin_updates_checked(&mut self, report: PluginUpdateReport) {
        let Some(plugins) = &mut self.plugins else {
            return;
        };
        if plugins.updates.running.as_ref().map(|job| job.id) != Some(report.job) {
            return;
        }
        plugins.updates.running = None;
        if !report.claimed {
            self.reload_state();
            return;
        }
        let fresh = report.results.iter().any(|(id, result)| {
            let Ok(remote) = result else {
                return false;
            };
            let installed = self.state.plugin_source(id).map(|source| &source.commit);
            let known = self.state.plugin_update(id).and_then(|u| u.remote.as_ref());
            let same = report
                .unchanged
                .iter()
                .any(|(unchanged, _)| unchanged == id);
            installed.is_some_and(|commit| commit != remote) && known != Some(remote) && !same
        });
        let PluginUpdateReport {
            checked,
            results,
            unchanged,
            ..
        } = report;
        self.update_state(move |state| {
            if state
                .plugin_updates_checked()
                .is_none_or(|old| old < checked)
            {
                state.claim_plugin_update_check(checked, 0);
            }
            for (id, result) in &results {
                state.record_plugin_update(id, result.as_deref().map_err(String::as_str));
            }
            for (id, from) in &unchanged {
                let remote = results.iter().find(|(known, _)| known == id);
                if let Some((_, Ok(to))) = remote {
                    state.advance_plugin_source(id, from, to);
                }
            }
        });
        self.refresh_plugins();
        let count = self.settings.listed.plugin_update_count();
        if fresh && count > 0 {
            self.notify_with(
                NoticeKind::Info,
                t!("settings-plugin-updates-available", count = count),
                NoticeAction::ShowSetting(Setting::PluginUpdateAll),
            );
        }
    }

    /// 返回插件是否有可用更新，以及最近一次检查失败的原因。
    pub(super) fn plugin_update_hint(&self, plugin: &InstalledPlugin) -> (bool, Option<String>) {
        if !self.plugin_updates_on() || plugin.development || !plugin.owns_values() {
            return (false, None);
        }
        let Some(id) = plugin.manifest.as_ref().ok().map(|manifest| &manifest.id) else {
            return (false, None);
        };
        let (Some(source), Some(update)) =
            (self.state.plugin_source(id), self.state.plugin_update(id))
        else {
            return (false, None);
        };
        let available = update
            .remote
            .as_ref()
            .is_some_and(|remote| *remote != source.commit);
        (available, update.error.clone())
    }

    /// 返回插件菜单「从 Git 更新」的文字，有可用更新时在下方注明。
    pub(in crate::app) fn plugin_update_menu_label(&self, title: &str) -> MenuLabel {
        let available = match self.overlays.context_menu.as_ref().map(|menu| &menu.target) {
            Some(MenuTarget::Plugin(path)) => self
                .plugins
                .as_ref()
                .and_then(|plugins| plugins.catalog.as_ref())
                .and_then(|catalog| catalog.plugins.iter().find(|p| p.folder == *path))
                .is_some_and(|plugin| self.plugin_update_hint(plugin).0),
            _ => false,
        };
        MenuLabel {
            subtitle: available.then(|| t!("settings-plugin-update-available").to_owned()),
            ..MenuLabel::plain(title)
        }
    }

    /// 插件安装或移除后清除它的更新检查结果。
    pub(super) fn forget_plugin_update(&mut self, id: &str) {
        if self.state.plugin_update(id).is_none() {
            return;
        }
        let id = id.to_owned();
        self.update_state(move |state| state.forget_plugin_update(&id));
    }

    #[cfg(test)]
    pub(crate) fn set_plugin_remote_head_for_test(
        &mut self,
        read: impl Fn(&str) -> Result<String, String> + Send + Sync + 'static,
    ) {
        self.plugins.get_or_insert_with(Box::default).updates.remote = Some(Arc::new(read));
    }

    #[cfg(test)]
    pub(crate) fn set_plugin_remote_trees_for_test(
        &mut self,
        read: impl Fn(&str) -> Result<PluginTrees, String> + Send + Sync + 'static,
    ) {
        self.plugins.get_or_insert_with(Box::default).updates.trees = Some(Arc::new(read));
    }
}
