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
}

impl PluginWatch {
    fn start(dir: PathBuf, proxy: EventLoopProxy<Envelope>) -> Self {
        let (wake, changes) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let notify = wake.clone();
        let started = Instant::now();
        thread::spawn(move || {
            if stopping.load(Ordering::Acquire) {
                return;
            }
            let dir = watch_path(&dir);
            let event_dir = dir.clone();
            let mut watcher = RecommendedWatcher::new(
                move |event: notify::Result<notify::Event>| {
                    if event
                        .as_ref()
                        .is_ok_and(|event| !theme_watch::theme_event(&event_dir, event))
                    {
                        return;
                    }
                    let _ = notify.try_send(());
                },
                notify::Config::default().with_follow_symlinks(false),
            );
            let mut watched = Vec::new();
            loop {
                if stopping.load(Ordering::Acquire) {
                    return;
                }
                if let Ok(watcher) = &mut watcher
                    && let Err(error) = theme_watch::update_watches(
                        watcher,
                        &dir,
                        &mut watched,
                        RecursiveMode::Recursive,
                    )
                {
                    eprintln!("winc: {error}");
                }
                let catalog = Arc::new(PluginCatalog::load(dir.clone(), || {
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
        }
    }
}

impl Drop for PluginWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }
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
        if !enabled {
            self.plugin_watcher = None;
            self.plugin_catalog = None;
        }
        if self.plugin_watcher.is_none() {
            self.plugin_watcher = start_if_enabled(enabled, || {
                Some(PluginWatch::start(
                    winc_config::plugins_dir()?,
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
}
