//! 远端文件的十六进制视图按块在后台取回：界面线程不能等待远端的应答
//! （`winc_backend::remote::forbid_blocking`）。
//!
//! 绘制时缺的块排进队列，由一个后台线程逐块读取，最近要的先读；取回的块放进收件箱并唤醒界面
//! 线程重绘，下次读取时移进视图的缓存。文件变化或路径变化后代数加一，之前发出的读取取回的块
//! 作废。

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use winc_backend::fs::Handle;

use super::BLOCK;

/// 排队等待读取的块数上限。
///
/// 一屏的字节不超过两块（每块 4096 行）；排队超过两块时，较早的是滚动经过、已不在屏幕上的块，
/// 不再读取。
const WANTED: usize = 2;

/// 块取回或读取失败后唤醒界面线程的回调。
pub(super) type Wake = Box<dyn Fn() + Send>;

/// 远端文件的按块读取：排队的块、取回的块和读取它们的后台线程。
pub(super) struct Fetcher {
    shared: Arc<Shared>,
}

/// 界面线程与后台线程共用的部分。
struct Shared {
    state: Mutex<State>,
}

/// 读取的进展；文件变化后代数加一，之前发出的读取取回的块作废。
struct State {
    /// 当前使用的远端句柄。
    handle: Handle,
    /// 打开 `handle` 时用的虚拟路径。
    opened: PathBuf,
    /// 文件的虚拟路径（改名后更新，后台线程据此重新打开句柄）。
    path: PathBuf,
    /// 代数：文件变化一次加一，读取开始时的代数与此不同的结果作废。
    generation: u64,
    /// 文件的大小（字节）。
    size: u64,
    /// 排队等待读取的块，最近要的在后。
    wanted: Vec<u64>,
    /// 已经要了、尚未取回的块：排队的和正在读的。
    pending: HashSet<u64>,
    /// 已取回、尚未移进视图缓存的块：（块号，内容）。
    arrived: Vec<(u64, Vec<u8>)>,
    /// 读取失败的块：文件变化之前不再读取，避免连接断开时反复请求。
    failed: HashSet<u64>,
    /// 是否有后台线程在读取。
    running: bool,
    wake: Option<Wake>,
}

impl State {
    fn new(handle: Handle, path: PathBuf, size: u64) -> Self {
        Self {
            handle,
            opened: path.clone(),
            path,
            generation: 0,
            size,
            wanted: Vec::new(),
            pending: HashSet::new(),
            arrived: Vec::new(),
            failed: HashSet::new(),
            running: false,
            wake: None,
        }
    }

    fn invalidate(&mut self) {
        self.generation += 1;
        self.wanted.clear();
        self.pending.clear();
        self.arrived.clear();
        self.failed.clear();
    }
}

impl Fetcher {
    /// 按块读取远端文件 `handle`，文件大小为 `size`，当前虚拟路径为 `path`。
    pub(super) fn new(handle: Handle, size: u64, path: PathBuf) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State::new(handle, path, size)),
            }),
        }
    }

    /// 块取回或读取失败后调用 `wake`。
    pub(super) fn set_wake(&self, wake: Wake) {
        self.shared.lock().wake = Some(wake);
    }

    /// 文件变成了 `size` 字节：排队的、取回的和失败的块都作废，正在读的结果不再采用。
    pub(super) fn reset(&self, size: u64) {
        let mut state = self.shared.lock();
        state.size = size;
        state.invalidate();
    }

    /// 文件改名或移动到了 `path`：作废旧路径的读取，后台线程下次读取时按新路径重新打开句柄。
    pub(super) fn retarget(&self, path: PathBuf) {
        let mut state = self.shared.lock();
        state.path = path;
        state.invalidate();
    }

    /// 当前虚拟路径，供后台的整段读取按新路径打开。
    pub(super) fn path(&self) -> PathBuf {
        self.shared.lock().path.clone()
    }

    /// 取走已取回的块。
    pub(super) fn take_arrived(&self) -> Vec<(u64, Vec<u8>)> {
        std::mem::take(&mut self.shared.lock().arrived)
    }

    /// 要第 `index` 块：不在读取中、也没有失败过时排进队列，没有后台线程在读取时启动一个。
    pub(super) fn want(&self, index: u64) {
        let mut state = self.shared.lock();
        if state.pending.contains(&index) || state.failed.contains(&index) {
            return;
        }
        state.pending.insert(index);
        state.wanted.push(index);
        if state.wanted.len() > WANTED {
            let stale = state.wanted.remove(0);
            state.pending.remove(&stale);
        }
        if !state.running {
            state.running = true;
            let shared = Arc::clone(&self.shared);
            crate::background::spawn_blocking(move || shared.run());
        }
    }
}

impl Drop for Fetcher {
    /// 视图关闭后排队的块不再读取，后台线程读完手上的一块即结束。
    fn drop(&mut self) {
        self.shared.lock().wanted.clear();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 后台线程：逐块读取队列中最近要的块，队列空了即结束。
    fn run(&self) {
        loop {
            let (index, generation, size, path) = {
                let mut state = self.lock();
                let Some(index) = state.wanted.pop() else {
                    state.running = false;
                    return;
                };
                (index, state.generation, state.size, state.path.clone())
            };
            // 路径变了就在后台重新打开；打开过程不持锁，界面线程不会等远端的应答。
            let state = self.lock();
            if state.generation != generation {
                continue;
            }
            let reopen = path != state.opened;
            drop(state);
            let reopened = reopen.then(|| winc_backend::fs::open(&path, 0));
            let mut state = self.lock();
            if state.generation != generation {
                continue;
            }
            if let Some(opened) = reopened {
                match opened {
                    Ok(opened) => {
                        state.handle = opened.into_handle();
                        state.opened = path;
                    }
                    Err(_) => {
                        state.pending.remove(&index);
                        state.failed.insert(index);
                        if let Some(wake) = &state.wake {
                            wake();
                        }
                        continue;
                    }
                }
            }
            let handle = state.handle.try_clone();
            drop(state);
            let start = index * BLOCK;
            let mut data = vec![0; BLOCK.min(size.saturating_sub(start)) as usize];
            let read = handle.and_then(|handle| handle.read_full(start, &mut data));
            let mut state = self.lock();
            if state.generation != generation {
                continue;
            }
            state.pending.remove(&index);
            match read {
                Ok(n) => {
                    data.truncate(n);
                    state.arrived.push((index, data));
                }
                Err(_) => {
                    state.failed.insert(index);
                }
            }
            if let Some(wake) = &state.wake {
                wake();
            }
        }
    }
}
