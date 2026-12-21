//! 文件树和 Git 回滚在后台进行的删除：超过一定时间还没有结束时在右上角显示进度，可以取消。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use winc_i18n::t;

use super::*;

/// 删除开始后多久还没有结束才显示进度（800 ms）：很快结束的删除不显示提示。
const PROGRESS_DELAY: Duration = Duration::from_millis(800);

/// 进度上的数字每隔多久更新一次（1 秒）：避免频繁重绘导致数字跳动。
const PROGRESS_REFRESH: Duration = Duration::from_secs(1);

/// 一次后台删除的进度和取消的入口：执行删除的线程写入，界面线程读取和取消。
#[derive(Debug)]
pub struct Deleting {
    cancelled: AtomicBool,
    /// 已处理完的顶层条目数。
    done: AtomicUsize,
    /// 计划处理的顶层条目总数。
    total: usize,
    /// 是否永久删除（不经过废纸篓）。
    permanent: bool,
    /// 正在处理的那一项的显示名。
    current: Mutex<String>,
}

impl Deleting {
    /// 创建一次共 `total` 项的删除进度，初始当前项名字为 `first`。
    pub(in crate::app) fn new(first: String, total: usize, permanent: bool) -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            done: AtomicUsize::new(0),
            total,
            permanent,
            current: Mutex::new(first),
        }
    }

    /// 取消：尚未开始删除的其余各项不再处理，已删除的各项保留。
    pub(in crate::app) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// 是否已取消。
    pub(in crate::app) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// 记下当前正在处理的项名 `name`。
    pub(in crate::app) fn begin(&self, name: String) {
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = name;
    }

    /// 记下新完成了 `count` 项。
    pub(in crate::app) fn advance(&self, count: usize) {
        self.done.fetch_add(count, Ordering::Relaxed);
    }

    /// 读取当前项名、已完成数、总数和是否永久删除。
    fn snapshot(&self) -> (String, usize, usize, bool) {
        let name = self
            .current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        (
            name,
            self.done.load(Ordering::Relaxed),
            self.total,
            self.permanent,
        )
    }
}

/// 正在后台进行的各次删除。
#[derive(Default)]
pub struct Deletions {
    /// 尚未结束的各次删除，按开始的先后。
    running: Vec<Arc<Deleting>>,
    /// 下一次显示或更新进度的时刻；没有删除在进行时为 `None`。
    due: Option<Instant>,
}

/// 生成删除 `deleting` 的进度说明文字。
fn progress_label(deleting: &Deleting) -> String {
    let (name, done, total, permanent) = deleting.snapshot();
    match (total > 1, permanent) {
        (false, true) => t!("workspace-tree-deleting-one", name = name),
        (true, true) => t!(
            "workspace-tree-deleting-many",
            name = name,
            done = done,
            total = total
        ),
        (false, false) => t!("workspace-tree-trashing-one", name = name),
        (true, false) => t!(
            "workspace-tree-trashing-many",
            name = name,
            done = done,
            total = total
        ),
    }
}

impl App {
    /// 登记一次新的后台删除并返回其进度入口；没有事件循环（测试中）时不登记定时进度。
    pub(in crate::app) fn begin_deleting(
        &mut self,
        paths: &[PathBuf],
        permanent: bool,
    ) -> Arc<Deleting> {
        let first = paths
            .first()
            .map(|path| winc_editor::display_name(path).into_owned())
            .unwrap_or_default();
        let deleting = Arc::new(Deleting::new(first, paths.len(), permanent));
        if self.link.proxy.is_some() {
            self.panels
                .tree
                .deletions
                .running
                .push(Arc::clone(&deleting));
            if self.panels.tree.deletions.due.is_none() {
                self.panels.tree.deletions.due = Some(Instant::now() + PROGRESS_DELAY);
            }
        }
        deleting
    }

    /// 一次删除结束：撤下进度提示，返回它是否是被取消的。
    pub(in crate::app) fn finish_deleting(&mut self, deleting: &Arc<Deleting>) -> bool {
        let deletions = &mut self.panels.tree.deletions;
        deletions
            .running
            .retain(|other| !Arc::ptr_eq(other, deleting));
        if deletions.running.iter().all(|other| other.is_cancelled()) {
            deletions.due = None;
            self.dismiss_notice(NoticeKey::Delete);
        }
        if deleting.is_cancelled() {
            self.flash(t!("workspace-tree-delete-canceled"));
        }
        deleting.is_cancelled()
    }

    /// 取消正在进行的各次删除：尚未开始的各项不再删除，已删除的各项保留。
    pub(in crate::app) fn cancel_deletions(&mut self) {
        for deleting in &self.panels.tree.deletions.running {
            deleting.cancel();
        }
        self.panels.tree.deletions.due = None;
        self.dismiss_notice(NoticeKey::Delete);
    }

    /// 到时刻时显示或更新删除的进度，返回下一次的时刻；没有删除在进行时返回 `None`。
    pub(in crate::app) fn delete_tick(&mut self, now: Instant) -> Option<Instant> {
        let due = self.panels.tree.deletions.due?;
        if now < due {
            return Some(due);
        }
        let running =
            (self.panels.tree.deletions.running.iter()).find(|deleting| !deleting.is_cancelled());
        if let Some(message) = running.map(|deleting| progress_label(deleting)) {
            self.pin_notice(NoticeKey::Delete, message, NoticeAction::CancelDelete);
        }
        let next = now + PROGRESS_REFRESH;
        self.panels.tree.deletions.due = Some(next);
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn delete_progress_notice_appears_after_delay_and_cancels_cleanly() {
        let mut app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );
        let deleting = Arc::new(Deleting::new("a.txt".to_owned(), 3, true));
        let start = Instant::now();
        app.panels
            .tree
            .deletions
            .running
            .push(Arc::clone(&deleting));
        app.panels.tree.deletions.due = Some(start + PROGRESS_DELAY);

        // 延迟到达之前不弹出进度提示。
        assert!(
            app.delete_tick(start + Duration::from_millis(100))
                .is_some()
        );
        assert!(!app.notices.shows(NoticeKey::Delete));

        // 延迟到达后弹出带取消按钮的进度提示，进度随 `advance` 更新。
        deleting.begin("b.txt".to_owned());
        deleting.advance(1);
        assert!(app.delete_tick(start + PROGRESS_DELAY).is_some());
        assert!(app.notices.shows(NoticeKey::Delete));

        // 点击取消后标记已取消并收起进度提示。
        app.cancel_deletions();
        assert!(deleting.is_cancelled());
        assert!(!app.notices.shows(NoticeKey::Delete));
        assert!(app.finish_deleting(&deleting));
    }

    #[test]
    fn batch_trash_stops_on_cancel_and_summarizes_multiple_failures() {
        let stop = Cell::new(false);
        let paths = vec![
            PathBuf::from("one.txt"),
            PathBuf::from("two.txt"),
            PathBuf::from("three.txt"),
        ];
        let results = crate::system::trash_many(
            paths,
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "denied",
                ))
            },
            |_| {},
            |_| stop.set(true),
            || stop.get(),
        );
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, PathBuf::from("one.txt"));

        // 多项删除失败时汇总为一条错误提示，不逐条刷屏。
        let mut app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );
        app.trash = |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "denied",
            ))
        };
        app.delete_entries(
            &[
                PathBuf::from("a.txt"),
                PathBuf::from("b.txt"),
                PathBuf::from("c.txt"),
            ],
            false,
        );
        assert_eq!(app.notices.cards().len(), 1);
    }
}
