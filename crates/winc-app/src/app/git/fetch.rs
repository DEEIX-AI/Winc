//! 手动刷新时获取（`git.fetchOnRefresh`）与定时获取共用后台任务。
//! 定时获取（`git.autoFetch`）：每隔 [`FETCH_PERIOD`] 在后台对工作区内已发现的仓库运行一次
//! `git fetch --all --prune`，分支行上与上游的差异随之更新，不用等用户手动获取。
//!
//! 多仓库工作区下按公共 Git 目录对同一仓库的多个 worktree 去重，并以固定上限并发执行；
//! 获取时只使用已保存的凭据，不弹出询问。定时获取失败时不提示，窗口不可见时等下一周期再试。

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use winc_editor::DocumentId;
use winc_i18n::t;

use crate::app::{App, NoticeKind, UserEvent};
use crate::askpass::Listener;

/// 两次获取之间的间隔，与常见编辑器的默认周期相同。
pub(in crate::app) const FETCH_PERIOD: Duration = Duration::from_secs(180);
/// 多仓库后台自动获取的最大并发数：兼顾同步速度与 CPU/磁盘/网络开销。
const MAX_CONCURRENCY: usize = 2;

/// 后台获取的状态。
#[derive(Default)]
pub(crate) struct AutoFetch {
    /// 下一次获取的时刻；尚未安排时为 `None`。
    next: Option<Instant>,
    running: Option<Fetch>,
    /// 同一标签的多次手动刷新只需比较一次。在另一个仓库获取期间收到的请求排到下一轮。
    refresh: HashMap<DocumentId, Refresh>,
}

struct Refresh {
    root: PathBuf,
    /// 获取期间切换了比较对象时，不让旧请求盖住新比较。
    comparison: Option<u64>,
}

struct Fetch {
    roots: Vec<PathBuf>,
    /// 获取失败的仓库。定时获取没有手动刷新请求时不提示。
    done: mpsc::Receiver<Vec<PathBuf>>,
}

/// 按公共 Git 目录对仓库列表去重（保留首次出现的顺序，避免同一仓库的多个 worktree 重复 fetch）。
pub(super) fn deduplicate_fetch_roots(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut unique = Vec::with_capacity(roots.len());
    for root in roots {
        let key = winc_editor::git::git_common_dir(&root)
            .map(|dir| winc_config::files::canonicalize(&dir).unwrap_or(dir))
            .unwrap_or_else(|| {
                winc_config::files::canonicalize(&root).unwrap_or_else(|_| root.clone())
            });
        if seen.insert(key) {
            unique.push(root);
        }
    }
    unique
}

impl App {
    /// 收集本次自动获取的目标仓库列表：当前激活仓库（若有远程）排在最前，其余工作区已发现仓库依次跟随。
    fn auto_fetch_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        let active = self.git.root.as_deref();
        if let Some(root) = active.filter(|_| !self.git.remotes.is_empty()) {
            roots.push(root.to_path_buf());
        }
        for repo in &self.git.repositories {
            if Some(repo.as_path()) != active {
                roots.push(repo.clone());
            }
        }
        roots
    }

    /// 到时刻就在后台获取一次，返回下一次要醒来的时刻；没有开启定时获取时为 `None`。
    ///
    /// 开启后的第一个周期立即获取一次：打开仓库时分支行上的差异就是新的。
    pub(in crate::app) fn auto_fetch_tick(&mut self, now: Instant) -> Option<Instant> {
        let on = self.config.git_auto_fetch == Some(true) && self.git_enabled();
        let roots = if on {
            self.auto_fetch_roots()
        } else {
            Vec::new()
        };
        if roots.is_empty() {
            self.git.auto_fetch.next = None;
            return None;
        }
        let next = *self.git.auto_fetch.next.get_or_insert(now);
        if now < next {
            return Some(next);
        }
        self.git.auto_fetch.next = Some(now + FETCH_PERIOD);
        let busy = self.git.auto_fetch.running.is_some() || self.git.branch.running.is_some();
        if busy || self.unseen() {
            return self.git.auto_fetch.next;
        }
        self.start_background_fetch(roots);
        self.git.auto_fetch.next
    }

    /// 只从日志、分支差异的手动刷新入口调用，状态刷新和文件监视不会触发获取。
    pub(super) fn fetch_on_refresh(&mut self, id: DocumentId, root: PathBuf) {
        if self.config.git_fetch_on_refresh == Some(false)
            || !self.git_enabled()
            || self.git.branch.running.is_some()
            || (self.git.root.as_ref() == Some(&root) && self.git.remotes.is_empty())
        {
            self.refresh_branch_comparison(id, &root);
            return;
        }
        let comparison = self
            .log_document(id)
            .and_then(|d| d.log.as_ref())
            .map(|v| v.compare_request);
        self.git.auto_fetch.refresh.insert(
            id,
            Refresh {
                root: root.clone(),
                comparison,
            },
        );
        if self.git.auto_fetch.running.is_none() {
            self.start_background_fetch(vec![root]);
        }
    }

    fn start_background_fetch(&mut self, roots: Vec<PathBuf>) {
        let (sender, done) = mpsc::channel();
        self.git.auto_fetch.running = Some(Fetch {
            roots: roots.clone(),
            done,
        });
        let remember = self.config.git_remember_credentials != Some(false);
        self.spawn_git(UserEvent::GitStatus, move |tool| {
            if let Ok(git) = tool {
                let failed = Mutex::new(Vec::new());
                let unique = deduplicate_fetch_roots(roots);
                let fetch_one = |root: &Path| {
                    // 端点只提供已保存的凭据，在获取结束时关闭。
                    let listener = super::question::listen_unattended(
                        remember && winc_editor::git::runs_here(root),
                    );
                    let askpass = listener.as_ref().and_then(Listener::askpass);
                    if git
                        .clone()
                        .with_askpass(askpass)
                        .fetch_unattended(root)
                        .is_err()
                    {
                        failed.lock().unwrap().push(root.to_owned());
                    }
                };
                if unique.len() <= 1 {
                    if let Some(root) = unique.first() {
                        fetch_one(root);
                    }
                } else {
                    let workers = MAX_CONCURRENCY.min(unique.len());
                    let queue = Mutex::new(VecDeque::from(unique));
                    let fetch_ref = &fetch_one;
                    std::thread::scope(|scope| {
                        for _ in 0..workers {
                            scope.spawn(|| {
                                while let Some(root) =
                                    queue.lock().ok().and_then(|mut q| q.pop_front())
                                {
                                    fetch_ref(&root);
                                }
                            });
                        }
                    });
                }
                let _ = sender.send(failed.into_inner().unwrap());
            } else {
                let _ = sender.send(roots);
            }
        });
        self.take_auto_fetch();
    }

    /// 获取结束后刷新引用。日志沿用状态更新时的重读逻辑，分支比较要重新解析提交号。
    pub(in crate::app) fn take_auto_fetch(&mut self) {
        let Some(job) = &self.git.auto_fetch.running else {
            return;
        };
        let failed = match job.done.try_recv() {
            Ok(failed) => failed,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => job.roots.clone(),
        };
        let job = self.git.auto_fetch.running.take().unwrap();
        if self
            .git
            .root
            .as_ref()
            .is_some_and(|root| job.roots.contains(root))
        {
            self.git_refresh();
        }
        let mut warn = false;
        for (id, Refresh { root, comparison }) in std::mem::take(&mut self.git.auto_fetch.refresh) {
            let view = self.log_document(id).and_then(|d| d.log.as_deref());
            let current = match view {
                Some(v) => {
                    v.selected_root() == Some(&root) && Some(v.compare_request) == comparison
                }
                None => self.remote_file_source(id).is_some_and(|s| s.root == root),
            };
            if !current {
                continue;
            }
            if !job.roots.contains(&root) {
                // 排队时可能关掉标签或关闭了获取，再走一次手动刷新的检查。
                self.fetch_on_refresh(id, root);
                continue;
            }
            warn |= failed.contains(&root);
            if view.is_some() && self.git.root.as_ref() != Some(&root) {
                self.reload_log(id);
            }
            self.refresh_branch_comparison(id, &root);
        }
        if warn {
            self.notify(NoticeKind::Warning, t!("git-refresh-fetch-failed"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicate_fetch_roots_collapses_worktrees_sharing_common_dir() {
        let base = std::env::temp_dir().join(format!("winc-autofetch-{}", std::process::id()));
        let main = base.join("repo");
        let wt = base.join("repo-wt");
        let other = base.join("other");
        let wt_git = main.join(".git/worktrees/repo-wt");
        std::fs::create_dir_all(&wt_git).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::create_dir_all(other.join(".git")).unwrap();
        std::fs::write(wt_git.join("commondir"), "../..\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();

        let unique = deduplicate_fetch_roots(vec![main.clone(), wt, other.clone()]);
        assert_eq!(unique, vec![main, other]);

        let _ = std::fs::remove_dir_all(&base);
    }
}
