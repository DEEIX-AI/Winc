//! 监视打开的目录：其他程序在目录中新建、删除、重命名或改写文件时，系统发出通知（macOS 为
//! FSEvents，Linux 为 inotify，Windows 为 ReadDirectoryChangesW，均经由 `notify` crate 接入）。
//!
//! 文件树、⌘P 的文件表和已打开的文档据此按路径各自更新，不必重新遍历整个目录。收集在 `notify`
//! 自己的线程上进行，第一条变化到达时唤醒界面线程一次，界面线程稍后用 [`Watcher::take`] 一次取走
//! 全部变化，因此密集改动只处理一次。
//!
//! Windows 上 WSL 发行版中的目录由发行版内的程序监视（`distro`）：经文件共享的通知不一定送达。

mod distro;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use notify::event::EventKind;
use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

/// 一批变化最多记录的路径数（个）。
///
/// 超过该数量时不再逐个记录，改为重新扫描整个目录（切换分支、`npm install` 等一次改动成千上万个
/// 文件的情况）。该值取自调参。
const MAX_PATHS: usize = 4096;

/// 一批累积的文件系统变化。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// 发生变化的路径（绝对路径），对应的文件可能已被删除。
    pub paths: Vec<PathBuf>,
    /// 是否需要重新扫描整个目录：系统报告通知丢失、监视出错，或变化的路径超过 `MAX_PATHS` 个。
    ///
    /// 为 `true` 时 `paths` 不完整（此后的路径不再记录），调用方应当整个重新扫描，不依赖 `paths`。
    pub rescan: bool,
    /// 某个 `.git` 本身，或其中的 `HEAD`、`index`、`packed-refs`、`refs/` 是否变了：提交、
    /// 暂存、切换分支以及新建、删除仓库等操作，Git 模块据此刷新或重新查找仓库。
    ///
    /// 这些路径不在 `paths` 里。
    pub git: bool,
    /// 某个 `.git` 本身是否变了（新建、删除仓库）；为 `true` 时 `git` 同样为 `true`。
    ///
    /// 只有这类变化和 `rescan` 会使打开的目录中的仓库增加或减少，其余的 `git` 变化只涉及已有
    /// 仓库的状态。
    pub repository: bool,
}

impl Changes {
    /// 是否没有任何变化：没有路径，`.git` 没变，也不需要重新扫描。
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && !self.rescan && !self.git
    }
}

#[derive(Default)]
struct Pending {
    paths: HashSet<PathBuf>,
    rescan: bool,
    git: bool,
    repository: bool,
    /// 是否超出了系统允许的监视数量且尚未告知用户。
    limit: bool,
    /// 在打开的目录之外另外监视的公共 Git 目录。
    git_dir: Option<PathBuf>,
    /// 收集到第一条变化后是否已唤醒过界面线程；在 [`Watcher::take`] 取走之前不再重复唤醒。
    woken: bool,
}

impl Pending {
    /// 记录发生变化的路径 `paths`（`base` 是打开的目录）。
    fn add_paths(&mut self, base: &Path, paths: impl IntoIterator<Item = PathBuf>) {
        // 已经要重新扫描时不再记录路径（反正用不上），只看 `.git` 是否变化。
        for path in paths {
            if git_state(&path) {
                self.git = true;
                self.repository |= path.file_name() == Some(std::ffi::OsStr::new(".git"));
            } else if (self.git_dir.as_ref()).is_some_and(|dir| path.starts_with(dir)) {
                // 公共 Git 目录里的其他文件不是打开的目录里的东西。
            } else if !self.rescan && !hidden(base, &path) {
                self.paths.insert(path);
            }
        }
        if self.paths.len() > MAX_PATHS {
            self.paths.clear();
            self.rescan = true;
        }
    }

    /// 是否该唤醒界面线程：有内容且这一批还没有唤醒过；返回 `true` 时记为已唤醒。
    fn wake_due(&mut self) -> bool {
        let due = !self.woken && (self.rescan || self.git || self.limit || !self.paths.is_empty());
        self.woken |= due;
        due
    }
}

/// 实际执行监视的部分，释放时停止监视。
enum Inner {
    /// 本机的系统监视器。
    System(RecommendedWatcher),
    /// WSL 发行版内的监视程序。
    Distro(distro::Helper),
    /// SSH 命令模式下远端主机无可用实时监视工具时的降级空监视器（`reliable()` 为假）。
    RemoteFallback,
}

/// 目录监视器：后台线程累积变化，界面线程一次取走。
///
/// 释放（drop）`Watcher` 即停止监视。
pub struct Watcher {
    root: PathBuf,
    pending: Arc<Mutex<Pending>>,
    inner: Inner,
}

/// 链接 `link` 指向的目录 `real` 是否大到不能整棵监视：它包含链接自己（指向上级目录），或
/// 包含主目录 `home`。这样的链接只监视它的这一层。
///
/// 整棵监视在有的系统上要给每个子目录登记一次：指向上级目录、主目录或根目录的链接会把整棵
/// 树都登记上，占满系统的监视名额。
fn is_wide(link: &Path, real: &Path, home: Option<&Path>) -> bool {
    link.starts_with(real) || home.is_some_and(|home| home.starts_with(real))
}

impl Watcher {
    /// 开始递归监视 `root` 及其所有子目录。
    ///
    /// 有变化时在后台线程上调用 `wake`，同一批变化只调用一次。`root` 位于 WSL 发行版中时优先使用
    /// 发行版内的监视程序；程序不存在或无法启动时使用系统监视器，[`Watcher::reliable`] 为假。
    ///
    /// # Errors
    ///
    /// 系统无法创建监视器或无法监视该目录时返回 `notify::Error`。
    pub fn start(root: &Path, wake: impl Fn() + Send + Sync + 'static) -> notify::Result<Watcher> {
        let wake = Arc::new(wake);
        // 远端主机上的目录由服务进程在那台主机上监视，经连接报告。须在后台线程上调用：
        // 界面线程不发出远端的请求。
        if let Some(at) = winc_backend::locate(root) {
            let pending = Arc::new(Mutex::new(Pending::default()));
            if !winc_backend::remote::has_server(&at.target) {
                let has_inotify = winc_backend::remote::capabilities(&at.target)
                    .is_some_and(|c| c.has_inotifywait);
                if !has_inotify {
                    return Ok(Watcher {
                        root: root.to_path_buf(),
                        pending,
                        inner: Inner::RemoteFallback,
                    });
                }
                const WATCH_SCRIPT: &str = concat!(
                    "printf 'S\\0'\n",
                    "inotifywait -m -r -q -e modify,create,delete,move,moved_to,moved_from ",
                    "--exclude '(^|/)\\.git/' --format '%w%f' \"$1\" | ",
                    "while IFS= read -r p; do printf 'P%s\\0' \"$p\"; done\n",
                );
                let exec = winc_backend::remote::Exec::new("sh")
                    .arg("-c")
                    .arg(WATCH_SCRIPT)
                    .arg("winc")
                    .arg(&at.path);
                let Ok(running) = winc_backend::remote::spawn(root, &exec) else {
                    return Ok(Watcher {
                        root: root.to_path_buf(),
                        pending,
                        inner: Inner::RemoteFallback,
                    });
                };
                let target = at.target;
                let to_local =
                    move |path: &str| winc_backend::virtual_path(&target, path.as_bytes());
                let (shared, base) = (Arc::clone(&pending), root.to_path_buf());
                let record = move |report| {
                    if distro::apply(&shared, &base, report) {
                        wake();
                    }
                };
                let helper = distro::Helper::remote(running, to_local, record);
                return Ok(Watcher {
                    root: root.to_path_buf(),
                    pending,
                    inner: match helper {
                        Ok(helper) => Inner::Distro(helper),
                        Err(_) => Inner::RemoteFallback,
                    },
                });
            }
            let exec = winc_backend::remote::Exec::this_server()
                .arg("watch")
                .arg(&at.path);
            let running = winc_backend::remote::spawn(root, &exec).map_err(notify::Error::io)?;
            let target = at.target;
            let to_local = move |path: &str| winc_backend::virtual_path(&target, path.as_bytes());
            let (shared, base) = (Arc::clone(&pending), root.to_path_buf());
            let record = move |report| {
                if distro::apply(&shared, &base, report) {
                    wake();
                }
            };
            let helper = distro::Helper::remote(running, to_local, record);
            return Ok(Watcher {
                root: root.to_path_buf(),
                pending,
                inner: Inner::Distro(helper.map_err(notify::Error::io)?),
            });
        }
        if let Some(place) = crate::wsl::locate_here(root)
            && let Some(helper) = crate::wsl::watch_helper()
        {
            let command = crate::wsl::watch_command(&place, &helper);
            let notify = Arc::clone(&wake);
            let to_local = move |path: &str| place.windows_path(path);
            if let Ok(watcher) = Watcher::in_distro(root, command, to_local, move || notify()) {
                return Ok(watcher);
            }
        }
        let pending = Arc::new(Mutex::new(Pending::default()));
        let shared = Arc::clone(&pending);
        let base = root.to_path_buf();
        // `root` 是符号链接时，有的系统按它指向的真实路径报告变化：换回链接下的路径，文件树
        // 中的各行都在链接下面。
        let real = winc_config::files::canonicalize(root).ok();
        let real = real.filter(|real| real != root);
        // 监视真实路径：不跟随链接时，监视链接本身收不到它指向的目录中的变化。
        let watched = real.clone().unwrap_or_else(|| root.to_path_buf());
        let home = crate::wsl::home_dir(root);
        let home = home.and_then(|home| winc_config::files::canonicalize(home).ok());
        let wide = (real.as_deref()).is_some_and(|real| is_wide(root, real, home.as_deref()));
        let mode = match wide {
            true => RecursiveMode::NonRecursive,
            false => RecursiveMode::Recursive,
        };

        // 不跟随符号链接：文件树不展开链接到的目录，监视它们只会多占监视名额；链接指向上级
        // 目录时还会把整个上级目录树都监视上。
        let config = notify::Config::default().with_follow_symlinks(false);
        let mut inner = RecommendedWatcher::new(
            move |event: notify::Result<notify::Event>| {
                let mut pending = shared.lock().unwrap_or_else(PoisonError::into_inner);
                match event {
                    Ok(event) if event.need_rescan() => pending.rescan = true,
                    // 打开、读取文件不算变化。
                    Ok(event) if matches!(event.kind, EventKind::Access(_)) => return,
                    Ok(event) => {
                        let below = |path: PathBuf| match &real {
                            Some(real) => match path.strip_prefix(real) {
                                Ok(rest) if !path.starts_with(&base) => base.join(rest),
                                _ => path,
                            },
                            None => path,
                        };
                        pending.add_paths(&base, event.paths.into_iter().map(below));
                    }
                    Err(_) => pending.rescan = true,
                }
                if pending.wake_due() {
                    drop(pending);
                    wake();
                }
            },
            config,
        )?;
        inner.watch(&watched, mode)?;
        Ok(Watcher {
            root: root.to_path_buf(),
            pending,
            inner: Inner::System(inner),
        })
    }

    /// 由 `command` 启动的监视程序监视 `root`；报告的路径经 `to_local` 转换为本机路径。
    fn in_distro(
        root: &Path,
        command: std::process::Command,
        to_local: impl Fn(&str) -> PathBuf + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> std::io::Result<Watcher> {
        let pending = Arc::new(Mutex::new(Pending::default()));
        let shared = Arc::clone(&pending);
        let base = root.to_path_buf();
        let record = move |report| {
            if distro::apply(&shared, &base, report) {
                wake();
            }
        };
        Ok(Watcher {
            root: root.to_path_buf(),
            pending,
            inner: Inner::Distro(distro::Helper::spawn(command, to_local, record)?),
        })
    }

    /// 变化通知是否可靠：为假时调用方应在窗口获得焦点时自行重新检查。
    ///
    /// 经文件共享监视 WSL 发行版中的目录时通知不一定送达；发行版内的监视程序开始监视之前和退出之后
    /// 都没有通知。
    pub fn reliable(&self) -> bool {
        match &self.inner {
            Inner::System(_) => crate::wsl::locate_here(&self.root).is_none(),
            Inner::Distro(helper) => helper.live(),
            Inner::RemoteFallback => false,
        }
    }

    /// 发行版内的监视程序是否监视过后退出了（如发行版被关闭）：发行版恢复后可以重新启动监视。
    pub fn exited(&self) -> bool {
        matches!(&self.inner, Inner::Distro(helper) if helper.exited())
    }

    /// 是否刚超出系统允许的监视数量；同一次只返回一次 `true`。
    pub fn take_limit(&self) -> bool {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut pending.limit)
    }

    /// 让监视跟上当前仓库的公共 Git 目录 `dir`：不在打开的目录里时（附属工作树、打开的是仓库的
    /// 子目录）另外监视它，提交、分支这些状态都记在那里。监视不了时打开的目录仍然监视。
    pub fn watch_git_dir(&mut self, dir: Option<&Path>) {
        let dir = dir.filter(|dir| !dir.starts_with(&self.root));
        // 系统监视器改动时要等监视线程回复，而监视线程送通知时要拿这把锁：改动之前先放开，否则两边
        // 互相等待。
        let old = {
            let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            if pending.git_dir.as_deref() == dir {
                return;
            }
            std::mem::replace(&mut pending.git_dir, dir.map(Path::to_path_buf))
        };
        match &mut self.inner {
            Inner::System(inner) => {
                if let Some(old) = old {
                    let _ = inner.unwatch(&old);
                }
                if let Some(dir) = dir
                    && inner.watch(dir, RecursiveMode::Recursive).is_err()
                {
                    let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
                    pending.git_dir = None;
                }
            }
            Inner::Distro(helper) => {
                let linux = |dir: &Path| crate::wsl::locate_here(dir).map(|place| place.path);
                if let Some(old) = old.as_deref().and_then(linux) {
                    helper.unwatch(&old);
                }
                if let Some(dir) = dir.and_then(linux) {
                    helper.watch(&dir);
                }
            }
            Inner::RemoteFallback => {}
        }
    }

    /// 返回被监视的根目录。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 取走并清空累积的变化，其中的 `paths` 已排序。
    pub fn take(&self) -> Changes {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let mut paths: Vec<PathBuf> = pending.paths.drain().collect();
        paths.sort();
        let rescan = std::mem::take(&mut pending.rescan);
        let git = std::mem::take(&mut pending.git);
        let repository = std::mem::take(&mut pending.repository);
        pending.woken = false;
        Changes {
            paths,
            rescan,
            git,
            repository,
        }
    }
}

/// `path` 是不是某个 `.git` 目录（打开的目录里可能有多个仓库）里记录仓库状态的文件：`HEAD`、
/// `index`、`packed-refs`、`refs/` 下的文件，以及 `worktrees/<名字>/` 下各工作树自己的 `HEAD`、
/// `index`；或者是 `.git` 本身。
///
/// 新建仓库时 `.git` 中的文件可能在监视建立之前就已写好，因此 `.git` 本身的出现、消失也算。
/// `index.lock` 这类临时文件不算，操作完成时正式的文件会再变一次。
fn git_state(path: &Path) -> bool {
    // `.git` 本身也是隐藏路径，在这里认出才不会被调用方的 `hidden` 丢弃。
    if path.file_name() == Some(std::ffi::OsStr::new(".git")) {
        return true;
    }
    let Some(git_dir) = path.ancestors().find(|dir| dir.ends_with(".git")) else {
        return false;
    };
    let Ok(relative) = path.strip_prefix(git_dir) else {
        return false;
    };
    let mut parts = relative.components().map(|c| c.as_os_str());
    match parts.next().and_then(|c| c.to_str()) {
        Some("HEAD" | "index" | "packed-refs") => parts.next().is_none(),
        Some("worktrees") => {
            let file = parts.nth(1).and_then(|c| c.to_str());
            matches!(file, Some("HEAD" | "index")) && parts.next().is_none()
        }
        Some("refs") => !relative.to_string_lossy().ends_with(".lock"),
        _ => false,
    }
}

/// `path` 是否位于文件树、⌘P 和全局搜索都排除的条目中（如 `.git`，见
/// [`winc_search::rules_for`]）。
///
/// 版本库操作会在这些目录中一次改动大量文件，因此在收集阶段直接丢弃。
fn hidden(root: &Path, path: &Path) -> bool {
    path.starts_with(root) && winc_search::rules_for(path).1.excludes_any(root, path)
}

#[cfg(test)]
mod tests;

#[cfg(all(test, unix))]
mod shell_tests {
    use super::*;
    use winc_backend::remote::{Connection, disconnect, register};
    use winc_backend::{Target, virtual_path};

    #[test]
    fn shell_watcher_falls_back_when_inotifywait_unavailable() {
        let target = Target::new("watch-shell-test").unwrap();
        register(target.clone(), Connection::local_shell());
        let root = virtual_path(&target, b"/tmp");

        if !winc_backend::remote::capabilities(&target).is_some_and(|c| c.has_inotifywait) {
            let watcher = Watcher::start(&root, || {}).unwrap();
            assert!(!watcher.reliable());
            assert!(!watcher.exited());
        }

        disconnect(&target);
    }
}
