//! 定时获取（`git.autoFetch`）：每隔 [`FETCH_PERIOD`] 在后台运行一次 `git fetch --all --prune`，
//! 分支行上与上游的差异随之更新，不用等用户手动获取。打开
//! `git.autoFetchAllRepositories` 后，多仓库工作区中的其他已知仓库也一并获取；同一仓库的多个
//! 工作树按共同的 Git 目录去重，同时运行的获取数量由 `git.autoFetchConcurrency` 限制。
//!
//! 后台获取不经过输入请求（没有 askpass）：需要密码或口令的远程直接失败，不弹出询问，也不提示。
//! 已断开的远端仓库静默跳过；窗口完全看不见、有其他操作在进行时不获取，下一个周期再试。

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use winc_editor::format::Cancel;

use crate::app::{App, UserEvent};
use crate::askpass::Listener;

/// 两次获取之间的间隔，与常见编辑器的默认周期相同。
pub(in crate::app) const FETCH_PERIOD: Duration = Duration::from_secs(180);

/// 定时获取的状态。
#[derive(Default)]
pub(crate) struct AutoFetch {
    /// 下一次获取的时刻；尚未安排时为 `None`。
    next: Option<Instant>,
    /// 是否有一次获取正在后台进行。
    running: bool,
    /// 后台的获取结束时置位，界面线程据此重新读取分支（见 [`App::take_auto_fetch`]）。
    done: Arc<AtomicBool>,
}

impl App {
    /// 定时获取同时运行的仓库数量（`git.autoFetchConcurrency`），未设置时为
    /// [`winc_config::Config::AUTO_FETCH_CONCURRENCY`]。
    pub(crate) fn auto_fetch_concurrency(&self) -> usize {
        self.config
            .git_auto_fetch_concurrency
            .unwrap_or(winc_config::Config::AUTO_FETCH_CONCURRENCY)
    }

    /// 到时刻就在后台获取一次，返回下一次要醒来的时刻；没有开启定时获取时为 `None`。
    ///
    /// 开启后的第一个周期立即获取一次：打开仓库时分支行上的差异就是新的。
    pub(in crate::app) fn auto_fetch_tick(&mut self, now: Instant) -> Option<Instant> {
        let on = self.config.git_auto_fetch == Some(true) && self.git_enabled();
        let all_repositories = self.config.git_auto_fetch_all_repositories == Some(true);
        let current_has_remotes = !self.git.remotes.is_empty();
        let has_targets = on
            && has_fetch_targets(
                self.git.root.as_deref(),
                &self.git.repositories,
                all_repositories,
                current_has_remotes,
            );
        if !has_targets {
            self.git.auto_fetch.next = None;
            return None;
        }
        let next = *self.git.auto_fetch.next.get_or_insert(now);
        if now < next {
            return Some(next);
        }
        self.git.auto_fetch.next = Some(now + FETCH_PERIOD);
        let busy = self.git.auto_fetch.running || self.git.branch.running.is_some();
        if busy || self.unseen() {
            return self.git.auto_fetch.next;
        }
        let targets = fetch_targets(
            self.git.root.as_deref(),
            &self.git.repositories,
            all_repositories,
            current_has_remotes,
        );
        self.git.auto_fetch.running = true;
        let done = Arc::clone(&self.git.auto_fetch.done);
        let remember = self.config.git_remember_credentials != Some(false);
        let concurrency = self.auto_fetch_concurrency();
        self.spawn_git(UserEvent::GitStatus, move |tool| {
            if let Ok(git) = tool {
                // 已断开的远端仓库不在后台尝试访问文件系统或运行 git，本机与仍连接的远端不受影响。
                let targets = connected_repositories(targets, winc_backend::remote::is_connected);
                // 同一仓库的多个工作树共用一个 Git 目录，只从第一个位置获取一次。
                let cancel = Cancel::default();
                let targets =
                    unique_repositories(targets, |root| git.common_dir(root, &cancel).ok());
                // 端点只提供已保存的凭据，在所有获取结束时关闭。
                let remember =
                    remember && targets.iter().any(|root| winc_editor::git::runs_here(root));
                let listener = super::question::listen_unattended(remember);
                let askpass = listener.as_ref().and_then(Listener::askpass);
                run_fetches(targets, concurrency, |root| {
                    let git = git.clone().with_askpass(askpass.clone());
                    let _ = git.fetch_unattended(&root);
                });
            }
            done.store(true, Ordering::Release);
        });
        self.take_auto_fetch();
        self.git.auto_fetch.next
    }

    /// 后台的获取结束了：重新读取状态和分支，与上游的差异随之更新。
    pub(in crate::app) fn take_auto_fetch(&mut self) {
        if !self.git.auto_fetch.done.swap(false, Ordering::AcqRel) {
            return;
        }
        self.git.auto_fetch.running = false;
        self.git_refresh();
    }
}

/// 是否有要获取的仓库：不构造目标列表，避免界面线程每次检查都分配和克隆路径。
fn has_fetch_targets(
    current: Option<&Path>,
    repositories: &[PathBuf],
    all_repositories: bool,
    current_has_remotes: bool,
) -> bool {
    if all_repositories {
        current.is_some() || !repositories.is_empty()
    } else {
        current.is_some() && current_has_remotes
    }
}

/// 返回这次要获取的仓库。
///
/// 没有打开 `git.autoFetchAllRepositories` 时只获取当前仓库，且当前仓库没有远程时不获取，与
/// 单独打开 `git.autoFetch` 时相同。打开后返回当前仓库和已知仓库，去掉完全相同的路径；其他仓库
/// 是否有远程由 `git fetch` 自行判断，失败静默。
fn fetch_targets(
    current: Option<&Path>,
    repositories: &[PathBuf],
    all_repositories: bool,
    current_has_remotes: bool,
) -> Vec<PathBuf> {
    if !has_fetch_targets(current, repositories, all_repositories, current_has_remotes) {
        return Vec::new();
    }
    if !all_repositories {
        return current.into_iter().map(Path::to_path_buf).collect();
    }
    let mut targets = Vec::with_capacity(repositories.len() + 1);
    for root in current
        .into_iter()
        .chain(repositories.iter().map(PathBuf::as_path))
    {
        if !targets
            .iter()
            .any(|known: &PathBuf| known.as_path() == root)
        {
            targets.push(root.to_path_buf());
        }
    }
    targets
}

/// 去掉当前已断开的远端仓库，保留本机仓库和连接仍可用的远端仓库。
///
/// 后台任务不尝试重连已断开的远端，避免等待网络；跳过的仓库静默忽略，不弹出提示。
fn connected_repositories(
    repositories: Vec<PathBuf>,
    mut is_connected: impl FnMut(&winc_backend::Target) -> bool,
) -> Vec<PathBuf> {
    repositories
        .into_iter()
        .filter(|root| match winc_backend::locate(root) {
            Some(at) => is_connected(&at.target),
            None => true,
        })
        .collect()
}

/// 按共同的 Git 目录去重 `repositories`，保留每个仓库第一次出现的位置。
///
/// 普通仓库的 `.git` 是目录，直接以它为键，不启动 `git`；只有 `.git` 是文件（附属工作树、子模块）
/// 或路径不是有效目录时才查询共同目录。查询失败或取不到时退回仓库的根目录，仍由随后的获取静默
/// 失败。
fn unique_repositories(
    repositories: Vec<PathBuf>,
    mut query_common_dir: impl FnMut(&Path) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    if repositories.len() <= 1 {
        return repositories;
    }
    let mut seen = HashSet::with_capacity(repositories.len());
    let mut unique = Vec::with_capacity(repositories.len());
    for root in repositories {
        let dot = root.join(".git");
        let key = if winc_backend::fs::is_dir(&dot) {
            dot
        } else {
            query_common_dir(&root).unwrap_or_else(|| root.clone())
        };
        if seen.insert(key) {
            unique.push(root);
        }
    }
    unique
}

/// 在后台线程中获取 `targets`，同时运行的线程数不超过 `concurrency`。
///
/// 各线程从同一个队列领取仓库，某个仓库的获取较慢时其他线程继续处理后面的仓库。
fn run_fetches(targets: Vec<PathBuf>, concurrency: usize, fetch: impl Fn(PathBuf) + Sync) {
    if targets.is_empty() {
        return;
    }
    let workers = concurrency.clamp(1, targets.len());
    let queue = Mutex::new(VecDeque::from(targets));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let next = (queue.lock())
                        .unwrap_or_else(PoisonError::into_inner)
                        .pop_front();
                    let Some(root) = next else {
                        break;
                    };
                    fetch(root);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("winc-auto-fetch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn targets_follow_the_all_repositories_switch() {
        let current = Path::new("/work/a");
        let known = roots(&["/work/a", "/work/b", "/work/b"]);

        // 开关关闭时保持原来的行为：只获取当前仓库，没有远程时不获取。
        assert_eq!(
            fetch_targets(Some(current), &known, false, true),
            roots(&["/work/a"])
        );
        assert!(fetch_targets(Some(current), &known, false, false).is_empty());
        assert!(has_fetch_targets(Some(current), &known, false, true));
        assert!(!has_fetch_targets(Some(current), &known, false, false));

        // 打开后获取当前仓库和全部已知仓库，去掉重复的路径。
        assert_eq!(
            fetch_targets(Some(current), &known, true, false),
            roots(&["/work/a", "/work/b"])
        );
        assert!(has_fetch_targets(Some(current), &known, true, false));
        assert!(has_fetch_targets(None, &known, true, false));
        assert!(!has_fetch_targets(None, &[], true, false));
    }

    #[test]
    fn disconnected_remote_repositories_are_skipped() {
        let online = winc_backend::Target::new("online").unwrap();
        let offline = winc_backend::Target::new("offline").unwrap();
        let local = PathBuf::from("/work/local");
        let remote_online = winc_backend::virtual_path(&online, b"/srv/online");
        let remote_offline = winc_backend::virtual_path(&offline, b"/srv/offline");
        let targets = vec![local.clone(), remote_online.clone(), remote_offline.clone()];
        let targets = connected_repositories(targets, |target| target == &online);
        assert_eq!(targets, vec![local, remote_online]);
    }

    #[test]
    fn normal_repositories_use_their_git_directory_without_querying_git() {
        let base = scratch("normal");
        let (a, b) = (base.join("a"), base.join("b"));
        for repo in [&a, &b] {
            std::fs::create_dir_all(repo.join(".git")).unwrap();
        }
        let unique = unique_repositories(vec![a.clone(), b.clone()], |root| {
            panic!("unexpected git query for {}", root.display())
        });
        assert_eq!(unique, vec![a, b]);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn worktrees_sharing_a_common_git_dir_are_fetched_once() {
        let base = scratch("worktrees");
        let (main, other) = (base.join("main"), base.join("other"));
        let (main_feature, other_feature) = (base.join("main-feature"), base.join("other-feature"));
        for repo in [&main, &other] {
            std::fs::create_dir_all(repo.join(".git")).unwrap();
        }
        for worktree in [&main_feature, &other_feature] {
            std::fs::create_dir_all(worktree).unwrap();
            std::fs::write(worktree.join(".git"), "gitdir: elsewhere\n").unwrap();
        }
        let missing = base.join("missing");
        let queried = std::cell::RefCell::new(Vec::new());
        let unique = unique_repositories(
            vec![
                main.clone(),
                other.clone(),
                main_feature.clone(),
                other_feature.clone(),
                missing.clone(),
            ],
            |root| {
                queried.borrow_mut().push(root.to_path_buf());
                if root == main_feature {
                    Some(main.join(".git"))
                } else if root == other_feature {
                    Some(other.join(".git"))
                } else {
                    None
                }
            },
        );
        assert_eq!(unique, vec![main, other, missing]);
        assert_eq!(
            queried.into_inner(),
            vec![main_feature, other_feature, base.join("missing")]
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn fetch_workers_never_exceed_the_concurrency_limit() {
        let targets = (0..8)
            .map(|i| PathBuf::from(format!("/work/{i}")))
            .collect();
        let active = std::sync::atomic::AtomicUsize::new(0);
        let peak = std::sync::atomic::AtomicUsize::new(0);
        let fetched = Mutex::new(Vec::new());
        run_fetches(targets, 3, |root| {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            (fetched.lock())
                .unwrap_or_else(PoisonError::into_inner)
                .push(root);
            active.fetch_sub(1, Ordering::SeqCst);
        });
        assert_eq!(
            (fetched.lock())
                .unwrap_or_else(PoisonError::into_inner)
                .len(),
            8
        );
        assert_eq!(peak.load(Ordering::SeqCst), 3);
    }
}
