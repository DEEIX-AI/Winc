//! 每个打开的标签按需启动搜索线程。查询版本改变时丢弃旧结果，关闭标签即停止。
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::Instant;

// 目录可以逐页浏览。模糊搜索只保留最相关的一页，限制每次更新的节点数。
pub(super) const PAGE: usize = 64;

#[derive(Default)]
pub(super) struct Search {
    version: Arc<AtomicU64>,
    worker: Option<Worker>,
    pub busy: bool,
    /// 弹窗打开时的光标。搜索中或没有结果时停在 0。
    pub cursor: Option<usize>,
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
    pub fn close(&mut self) {
        self.version.fetch_add(1, Ordering::Relaxed);
        self.busy = false;
        self.cursor = None;
    }

    pub fn update(&mut self, root: &Path, draft: &str) {
        self.close();
        let Some((_, query)) = context::query(draft) else {
            return;
        };
        if query.starts_with('/') || query.split('/').any(|p| p.starts_with('.')) {
            return;
        }
        let n = self.version.load(Ordering::Relaxed);
        let worker = self
            .worker
            .get_or_insert_with(|| Worker::new(self.version.clone()));
        self.busy = worker
            .tx
            .send((n, root.to_owned(), query.to_owned()))
            .is_ok();
        self.cursor = self.busy.then_some(0);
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
                if q.is_empty() || q.ends_with('/') {
                    // 从工作区根沿路径逐级筛选，继承忽略规则，也不会穿过符号链接。
                    let dir = root.join(&q);
                    let target = dir.clone();
                    let mut paths = ignore::WalkBuilder::new(&root)
                        .require_git(false)
                        .follow_links(false)
                        .max_depth(Some(q.matches('/').count() + 1))
                        .filter_entry(move |e| {
                            target.starts_with(e.path()) || e.path().parent() == Some(&target)
                        })
                        .build()
                        .flatten()
                        .take_while(|_| !stale())
                        .filter(|e| e.path().parent() == Some(&dir))
                        .filter_map(|entry| relative(&root, entry))
                        .collect::<Vec<_>>();
                    paths.sort_by_cached_key(|p| (!p.ends_with('/'), p.to_lowercase()));
                    if !stale() && results.send((n, paths)).is_err() {
                        break;
                    }
                    continue;
                }
                let q = q.to_lowercase();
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
                        let Some(path) = relative(&root, entry) else {
                            continue;
                        };
                        index.push((path.to_lowercase(), path));
                    }
                    if stale() {
                        continue;
                    }
                    cache = Some((root, Instant::now()));
                }
                let mut best = Vec::with_capacity(PAGE + 1);
                for (lower, path) in &index {
                    if stale() {
                        break;
                    }
                    if let Some(rank) = score(lower, &q) {
                        let item = (rank, path);
                        let at = best.partition_point(|v| v < &item);
                        if at < PAGE {
                            best.insert(at, item);
                            best.truncate(PAGE);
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

fn relative(root: &Path, entry: ignore::DirEntry) -> Option<String> {
    let kind = entry.file_type()?;
    if !kind.is_dir() && !kind.is_file() {
        return None;
    }
    let rel = entry.path().strip_prefix(root).ok()?.to_str()?;
    if rel.is_empty() || rel.contains(char::is_control) || rel.contains('"') {
        return None;
    }
    let mut path = rel.replace(std::path::MAIN_SEPARATOR, "/");
    if kind.is_dir() {
        path.push('/');
    }
    Some(path)
}

// 优先匹配文件名和完整前缀；非连续字符按跨度及路径长度排序。
fn score(path: &str, q: &str) -> Option<(u8, usize, usize)> {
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
