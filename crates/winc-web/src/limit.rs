//! 按 key 限制并发数的许可计数器（搜索、终端、LSP 共用）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// 并发限制器：每个 key 最多 `max` 个许可，`Permit` 丢弃时自动归还。
pub struct Limiter {
    inner: Mutex<HashMap<String, usize>>,
    max: usize,
}

impl Limiter {
    /// 创建限制器；`max` 为每个 key 的最大并发数。
    pub fn new(max: usize) -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            max: max.max(1),
        }
    }

    /// 尝试取得 `key` 的一个许可；达到上限时返回 `None`。
    pub fn try_acquire(self: &Arc<Self>, key: &str) -> Option<Permit> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let count = inner.entry(key.to_owned()).or_insert(0);
        if *count >= self.max {
            return None;
        }
        *count += 1;
        Some(Permit {
            limiter: Arc::clone(self),
            key: key.to_owned(),
        })
    }

    /// 当前 `key` 占用的许可数（测试用）。
    #[cfg(test)]
    pub fn in_use(&self, key: &str) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .copied()
            .unwrap_or(0)
    }

    fn release(&self, key: &str) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = inner.get_mut(key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                inner.remove(key);
            }
        }
    }
}

/// 一个并发许可，丢弃时归还给 [`Limiter`]。
pub struct Permit {
    limiter: Arc<Limiter>,
    key: String,
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.limiter.release(&self.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permits_are_bounded_and_released_on_drop() {
        let limiter = Arc::new(Limiter::new(2));
        let first = limiter.try_acquire("h").unwrap();
        let second = limiter.try_acquire("h").unwrap();
        assert!(limiter.try_acquire("h").is_none());
        assert!(limiter.try_acquire("other").is_some());
        assert_eq!(limiter.in_use("h"), 2);
        drop(first);
        assert_eq!(limiter.in_use("h"), 1);
        assert!(limiter.try_acquire("h").is_some());
        drop(second);
    }
}
