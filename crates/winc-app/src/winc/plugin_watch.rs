//! 在后台监视插件目录，将清单更新交给所有窗口。

use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

use super::*;
use crate::app::plugins::PluginCatalog;

const QUIET: Duration = Duration::from_millis(180);

pub(super) struct PluginWatch {
    stop: Arc<AtomicBool>,
    wake: SyncSender<()>,
    started: Instant,
    dev: Vec<PathBuf>,
}

impl PluginWatch {
    fn start(dir: PathBuf, dev: Vec<PathBuf>, proxy: EventLoopProxy<Envelope>) -> Self {
        let (wake, changes) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let notify = wake.clone();
        let started = Instant::now();
        let dev_dirs = dev.clone();
        thread::spawn(move || {
            if stopping.load(Ordering::Acquire) {
                return;
            }
            let dir = watch_path(&dir);
            crate::app::plugins::cleanup_stale_temps(&dir);
            let dev = dev_dirs;
            // 每个目标单独登记，避免共用上级目录时互相解除监视。
            let mut watches: Vec<_> = std::iter::once((&dir, true))
                .chain(dev.iter().map(|path| (path, false)))
                .map(|(path, root)| {
                    let path = watch_path(path);
                    let event_dir = path.clone();
                    let notify = notify.clone();
                    let watcher = RecommendedWatcher::new(
                        move |event: notify::Result<notify::Event>| {
                            if event.as_ref().is_ok_and(|event| {
                                !theme_watch::theme_event(&event_dir, event)
                                    || (root && only_temp(&event_dir, event))
                            }) {
                                return;
                            }
                            let _ = notify.try_send(());
                        },
                        notify::Config::default().with_follow_symlinks(false),
                    );
                    (path, watcher, Vec::new())
                })
                .collect();
            loop {
                if stopping.load(Ordering::Acquire) {
                    return;
                }
                for (path, watcher, watched) in &mut watches {
                    if let Ok(watcher) = watcher
                        && let Err(error) = theme_watch::update_watches(
                            watcher,
                            path,
                            watched,
                            RecursiveMode::Recursive,
                        )
                    {
                        eprintln!("winc: {error}");
                    }
                }
                let catalog = Arc::new(PluginCatalog::load(dir.clone(), &dev, || {
                    !stopping.load(Ordering::Acquire)
                }));
                if stopping.load(Ordering::Acquire)
                    || proxy
                        .send_event(Envelope {
                            to: Recipient::Active,
                            event: UserEvent::PluginsLoaded(started, catalog),
                        })
                        .is_err()
                {
                    return;
                }
                if changes.recv().is_err() {
                    return;
                }
                loop {
                    if stopping.load(Ordering::Acquire) {
                        return;
                    }
                    match changes.recv_timeout(QUIET) {
                        Ok(()) => {}
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        });
        Self {
            stop,
            wake,
            started,
            dev,
        }
    }
}

impl Drop for PluginWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }
}

/// 事件是否只涉及插件目录 `dir` 中的临时目录：克隆的仓库和安装的中间内容不改变已安装的插件，
/// 安装最后移入插件目录时另有事件。
fn only_temp(dir: &Path, event: &notify::Event) -> bool {
    !event.need_rescan()
        && !event.paths.is_empty()
        && event.paths.iter().all(|path| {
            let mut parts = path
                .strip_prefix(dir)
                .into_iter()
                .flat_map(Path::components);
            parts.next().is_some_and(|first| {
                (first.as_os_str().to_string_lossy()).starts_with(crate::app::plugins::TEMP_PREFIX)
            })
        })
}

fn watch_path(path: &Path) -> PathBuf {
    let dir = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    theme_watch::watch_root(&dir)
        .ok()
        .and_then(|root| {
            let tail = dir.strip_prefix(root).ok()?;
            Some(winc_config::files::canonicalize(root).ok()?.join(tail))
        })
        .unwrap_or(dir)
}

fn start_if_enabled<T>(enabled: bool, start: impl FnOnce() -> Option<T>) -> Option<T> {
    if enabled { start() } else { None }
}

impl Winc {
    pub(super) fn sync_plugin_watch(&mut self) {
        let app = self.windows.first().map(|slot| &slot.app);
        let enabled = app.is_some_and(|app| app.plugins_enabled());
        let dev = app.map_or(&[][..], |app| app.development_plugins());
        if !enabled
            || self
                .plugin_watcher
                .as_ref()
                .is_some_and(|watcher| watcher.dev != dev)
        {
            self.plugin_watcher = None;
            self.plugin_catalog = None;
        }
        if self.plugin_watcher.is_none() {
            self.plugin_watcher = start_if_enabled(enabled, || {
                Some(PluginWatch::start(
                    winc_config::plugins_dir()?,
                    dev.to_vec(),
                    self.proxy.clone()?,
                ))
            });
        }
    }

    pub(super) fn refresh_plugin_watch(&self) {
        if let Some(watcher) = &self.plugin_watcher {
            let _ = watcher.wake.try_send(());
        }
    }

    pub(super) fn apply_plugins(&mut self, started: Instant, catalog: Arc<PluginCatalog>) {
        if !self
            .plugin_watcher
            .as_ref()
            .is_some_and(|watcher| watcher.started == started)
        {
            return;
        }
        self.plugin_catalog = Some(Arc::clone(&catalog));
        for slot in &mut self.windows {
            slot.app.receive_plugins(Some(Arc::clone(&catalog)));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn disabled_module_never_starts_discovery() {
        let attempts = Cell::new(0);
        let read = || {
            attempts.set(attempts.get() + 1);
            Some(())
        };
        assert!(start_if_enabled(false, read).is_none());
        assert_eq!(attempts.get(), 0);
        assert!(start_if_enabled(true, read).is_some());
        assert_eq!(attempts.get(), 1);
    }

    /// 只涉及临时目录的事件不触发重新读取，从临时目录移入插件目录的事件仍然触发。
    #[test]
    fn events_inside_temp_folders_alone_are_ignored() {
        use notify::event::{CreateKind, EventKind, ModifyKind, RenameMode};

        let dir = Path::new("/plugins");
        let temp = dir.join("~winc-plugin-1-0/data/plugin.json");
        let event = |kind, paths: &[&Path]| {
            let event = notify::Event::new(kind);
            (paths.iter()).fold(event, |event, path| event.add_path(path.to_path_buf()))
        };
        let create = EventKind::Create(CreateKind::File);
        assert!(only_temp(dir, &event(create, &[&temp])));
        assert!(!only_temp(
            dir,
            &event(create, &[&dir.join("acme/plugin.json")])
        ));
        let rename = EventKind::Modify(ModifyKind::Name(RenameMode::Both));
        let moved = [dir.join("~winc-plugin-1-0/data"), dir.join("acme")];
        assert!(!only_temp(dir, &event(rename, &[&moved[0], &moved[1]])));
        assert!(!only_temp(dir, &event(create, &[])));
    }
}
