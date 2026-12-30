//! 每个打开的标签按需启动搜索线程。查询版本改变时丢弃旧结果，关闭标签即停止。
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Search {
    version: Arc<AtomicU64>,
    worker: Option<Worker>,
    pub busy: bool,
}

struct Worker {
    tx: mpsc::Sender<(u64, PathBuf, String)>,
    rx: mpsc::Receiver<(u64, Vec<String>)>,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.version.fetch_add(1, Ordering::Relaxed);
    }
}

impl Search {
    pub fn update(&mut self, root: &Path, draft: &str) {
        let n = self.version.fetch_add(1, Ordering::Relaxed) + 1;
        self.busy = false;
        let Some((_, query)) = context::query(draft) else {
            return;
        };
        if query.starts_with('/') || query.split('/').any(|p| p.starts_with('.')) {
            return;
        }
        let worker = self
            .worker
            .get_or_insert_with(|| Worker::new(self.version.clone()));
        self.busy = worker
            .tx
            .send((n, root.to_owned(), query.to_lowercase()))
            .is_ok();
    }

    pub fn poll(&mut self) -> Option<Vec<String>> {
        let version = self.version.load(Ordering::Relaxed);
        let result = self
            .worker
            .as_ref()?
            .rx
            .try_iter()
            .find(|(n, _)| *n == version)?
            .1;
        self.busy = false;
        Some(result)
    }
}

impl Worker {
    fn new(version: Arc<AtomicU64>) -> Self {
        let (tx, queries) = mpsc::channel::<(u64, PathBuf, String)>();
        let (results, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut index = Vec::new();
            let mut cache = None;
            while let Ok(request) = queries.recv() {
                let (n, root, q) = queries.try_iter().last().unwrap_or(request);
                let stale = || version.load(Ordering::Relaxed) != n;
                if !cache
                    .as_ref()
                    .is_some_and(|(path, time): &(PathBuf, Instant)| {
                        path == &root && time.elapsed() < Duration::from_secs(10)
                    })
                {
                    index.clear();
                    cache = None;
                    for entry in ignore::WalkBuilder::new(&root)
                        .require_git(false)
                        .follow_links(false)
                        .build()
                        .flatten()
                    {
                        if stale() {
                            break;
                        }
                        let Some(kind) = entry.file_type() else {
                            continue;
                        };
                        if !kind.is_dir() && !kind.is_file() {
                            continue;
                        }
                        let Some(rel) =
                            entry.path().strip_prefix(&root).ok().and_then(Path::to_str)
                        else {
                            continue;
                        };
                        if rel.is_empty() || rel.contains(char::is_control) || rel.contains('"') {
                            continue;
                        }
                        let mut path = rel.replace(std::path::MAIN_SEPARATOR, "/");
                        if kind.is_dir() {
                            path.push('/');
                        }
                        index.push((path.to_lowercase(), path));
                    }
                    if stale() {
                        continue;
                    }
                    cache = Some((root, Instant::now()));
                }
                let mut best = Vec::with_capacity(7);
                for (lower, path) in &index {
                    if stale() {
                        break;
                    }
                    if let Some(rank) = score(lower, &q) {
                        let item = (rank, path);
                        let at = best.partition_point(|v| v < &item);
                        if at < 6 {
                            best.insert(at, item);
                            best.truncate(6);
                        }
                    }
                }
                if !stale()
                    && results
                        .send((n, best.into_iter().map(|(_, p)| p.clone()).collect()))
                        .is_err()
                {
                    break;
                }
            }
        });
        Self { tx, rx }
    }
}

// 优先匹配文件名和完整前缀；非连续字符按跨度及路径长度排序。
fn score(path: &str, q: &str) -> Option<(u8, usize, usize)> {
    if q.ends_with('/') && (!path.starts_with(q) || q == path) {
        return None;
    }
    let name = path.trim_end_matches('/').rsplit('/').next()?;
    let tier = if name == q {
        0
    } else if name.starts_with(q) || path.starts_with(q) {
        1
    } else if name.contains(q) {
        2
    } else if path.contains(q) {
        3
    } else {
        4
    };
    let mut rest = path;
    let mut gaps = 0;
    if tier == 4 {
        for c in q.chars() {
            let at = rest.find(c)?;
            gaps += at;
            rest = &rest[at + c.len_utf8()..];
        }
    }
    Some((tier, gaps, path.len()))
}
