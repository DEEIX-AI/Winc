//! 目录监视（阶段 2）：启动远端 `winc-server watch` 或本机子进程 `winc-web __watch`，解析 NUL 消息、
//! 去抖合并并按根共享。

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{broadcast, mpsc};
use winc_backend::remote::{Exec, Stopper};

use crate::error::ApiError;
use crate::paths;

/// 共享 watcher 广播的事件。
#[derive(Debug, Clone)]
pub enum WatchEvent {
    /// 一批变化路径；`arrived` 是其中新建/改名到达的路径。
    Change {
        /// 发生变化（含新建）的路径。
        paths: Vec<String>,
        /// 新建/改名到达的路径。
        arrived: Vec<String>,
    },
    /// 通知丢失或出错，需要重新扫描。
    Rescan,
    /// 警告（如监视数量不足）。
    Warning {
        /// 警告码。
        code: &'static str,
        /// 说明。
        message: String,
    },
    /// 错误（如连接断开）。
    Error {
        /// 错误码。
        code: &'static str,
        /// 说明。
        message: String,
        /// 是否可重试。
        retryable: bool,
    },
}

/// 共享 watcher 的键：主机 + 真实根路径 + 是否递归。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WatchKey {
    /// 主机 id。
    pub host: String,
    /// 根目录真实路径（wire 字节）。
    pub root_real: Vec<u8>,
    /// 是否递归。
    pub recursive: bool,
}

enum WatchStop {
    Remote(Stopper),
    Local(Arc<Mutex<Option<Child>>>),
}

/// 一个共享的 watcher（远端进程或本机子进程）。
pub struct Watcher {
    key: WatchKey,
    stop: Arc<AtomicBool>,
    stopper: Mutex<Option<WatchStop>>,
    events: broadcast::Sender<WatchEvent>,
    subscribers: AtomicUsize,
}

impl Watcher {
    /// 订阅该 watcher 的事件。
    pub fn subscribe(&self) -> broadcast::Receiver<WatchEvent> {
        self.events.subscribe()
    }

    fn stop_process(&self) {
        if let Some(handle) = self
            .stopper
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            match handle {
                WatchStop::Remote(stopper) => stopper.stop(),
                WatchStop::Local(slot) => {
                    let child = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                    if let Some(mut child) = child {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
            }
        }
    }
}

/// 按 `(host, 真实根, recursive)` 共享 watcher 的管理器。
pub struct WatchManager {
    inner: Mutex<HashMap<WatchKey, Arc<Watcher>>>,
    debounce: Duration,
}

impl WatchManager {
    /// 创建管理器；`debounce` 为变化合并的去抖窗口。
    pub fn new(debounce: Duration) -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            debounce,
        }
    }

    /// 订阅一个 watcher（不存在则启动远端或本机 watcher 进程）。
    ///
    /// # Errors
    ///
    /// 主机不存在或未连接时返回错误。
    pub fn subscribe(
        self: &Arc<Self>,
        host: &str,
        root_real: &[u8],
        root_real_virtual: &Path,
        recursive: bool,
        local: bool,
    ) -> Result<(Arc<Watcher>, broadcast::Receiver<WatchEvent>), ApiError> {
        let key = WatchKey {
            host: host.to_owned(),
            root_real: root_real.to_vec(),
            recursive,
        };
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = inner.get(&key) {
            existing.subscribers.fetch_add(1, Ordering::SeqCst);
            return Ok((Arc::clone(existing), existing.subscribe()));
        }
        let (events, _) = broadcast::channel(256);
        let watcher = Arc::new(Watcher {
            key: key.clone(),
            stop: Arc::new(AtomicBool::new(false)),
            stopper: Mutex::new(None),
            events,
            subscribers: AtomicUsize::new(1),
        });
        inner.insert(key, Arc::clone(&watcher));
        drop(inner);
        spawn_watcher(
            Arc::clone(self),
            Arc::clone(&watcher),
            root_real_virtual.to_path_buf(),
            recursive,
            local,
        );
        Ok((Arc::clone(&watcher), watcher.subscribe()))
    }

    /// 取消一个订阅；最后一个订阅取消时停止并回收远端/本机 watcher。
    pub fn unsubscribe(&self, watcher: &Arc<Watcher>) {
        let remove = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let count = watcher.subscribers.fetch_sub(1, Ordering::SeqCst);
            if count <= 1 {
                inner.remove(&watcher.key);
                true
            } else {
                false
            }
        };
        if remove {
            watcher.stop.store(true, Ordering::SeqCst);
            watcher.stop_process();
        }
    }

    fn remove_if_same(&self, key: &WatchKey, watcher: &Arc<Watcher>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner
            .get(key)
            .is_some_and(|current| Arc::ptr_eq(current, watcher))
        {
            inner.remove(key);
        }
    }
}

enum RawEvent {
    Change { path: String, arrived: bool },
    Rescan,
    Warning { message: String },
    Failed(String),
    Closed,
}

/// 启动远端或本机的 watcher 进程，并把 NUL 消息转换为去抖后的事件。
fn spawn_watcher(
    manager: Arc<WatchManager>,
    watcher: Arc<Watcher>,
    root_virtual: std::path::PathBuf,
    recursive: bool,
    local: bool,
) {
    let root_bytes = watcher.key.root_real.clone();
    let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<RawEvent>();
    let host_for_log = watcher.key.host.clone();

    // 读取线程：阻塞读取 watcher 的 NUL 消息。
    let stop = Arc::clone(&watcher.stop);
    let reader_watcher = Arc::clone(&watcher);
    std::thread::spawn(move || {
        let (output, handle): (Box<dyn Read + Send>, WatchStop) = if local {
            let root_path = paths::wire_to_local(&root_bytes);
            let Ok(exe) = std::env::current_exe() else {
                let _ = raw_tx.send(RawEvent::Failed("无法确定本机可执行文件路径".to_owned()));
                return;
            };
            let mut command = Command::new(exe);
            command.arg("__watch");
            if !recursive {
                command.arg("--shallow");
            }
            command
                .arg(&root_path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            let mut child = match command.spawn() {
                Ok(child) => child,
                Err(error) => {
                    let _ = raw_tx.send(RawEvent::Failed(format!("无法启动本机监视：{error}")));
                    return;
                }
            };
            let Some(stdout) = child.stdout.take() else {
                let _ = raw_tx.send(RawEvent::Failed("本机监视没有输出".to_owned()));
                return;
            };
            let slot = Arc::new(Mutex::new(Some(child)));
            (Box::new(stdout), WatchStop::Local(slot))
        } else {
            let mut exec = Exec::this_server().arg("watch");
            if !recursive {
                exec = exec.arg("--shallow");
            }
            let exec = exec.arg(&root_bytes).keep_stdin();
            let running = match winc_backend::remote::spawn(&root_virtual, &exec) {
                Ok(running) => running,
                Err(error) => {
                    let _ = raw_tx.send(RawEvent::Failed(format!("无法启动远端监视：{error}")));
                    return;
                }
            };
            let stopper = running.stopper();
            (Box::new(running), WatchStop::Remote(stopper))
        };
        *reader_watcher
            .stopper
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(handle);
        if stop.load(Ordering::SeqCst) {
            reader_watcher.stop_process();
            return;
        }
        let mut reader = BufReader::new(output);
        loop {
            let mut buf = Vec::new();
            match reader.read_until(0, &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    if buf.last() == Some(&0) {
                        buf.pop();
                    }
                    let Some((&kind, path)) = buf.split_first() else {
                        continue;
                    };
                    match kind {
                        b'S' => {}
                        b'P' | b'C' => {
                            let relative = paths::rel_under(path, &root_bytes)
                                .and_then(|rel| std::str::from_utf8(rel).ok())
                                .filter(|rel| !rel.is_empty())
                                .map(str::to_owned);
                            if let Some(path) = relative {
                                let _ = raw_tx.send(RawEvent::Change {
                                    path,
                                    arrived: kind == b'C',
                                });
                            }
                        }
                        b'R' => {
                            let _ = raw_tx.send(RawEvent::Rescan);
                        }
                        b'E' => {
                            let _ = raw_tx.send(RawEvent::Warning {
                                message: "监视数量不足，部分目录无法监视".to_owned(),
                            });
                        }
                        b'I' => {
                            let _ = raw_tx.send(RawEvent::Warning {
                                message: "监视数量不足，部分被忽略目录未监视".to_owned(),
                            });
                        }
                        _ => {}
                    }
                }
                Err(error) => {
                    if !stop.load(Ordering::SeqCst) {
                        let _ = raw_tx.send(RawEvent::Failed(format!("监视读取失败：{error}")));
                    }
                    break;
                }
            }
        }
        if !stop.load(Ordering::SeqCst) {
            let _ = raw_tx.send(RawEvent::Closed);
        }
        tracing::info!(host = %host_for_log, "watcher ended");
    });

    // 去抖合并任务：把一批变化合并为 watch.change 广播。
    let debounce = manager.debounce;
    tokio::spawn(async move {
        let mut pending: BTreeMap<String, bool> = BTreeMap::new();
        let mut deadline: Option<tokio::time::Instant> = None;
        let mut rescan_after = false;
        loop {
            let timer = async {
                match deadline {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                raw = raw_rx.recv() => {
                    let Some(raw) = raw else { break; };
                    match raw {
                        RawEvent::Change { path, arrived } => {
                            let entry = pending.entry(path).or_insert(false);
                            *entry = *entry || arrived;
                            deadline = Some(tokio::time::Instant::now() + debounce);
                        }
                        RawEvent::Rescan => {
                            rescan_after = true;
                            deadline = Some(tokio::time::Instant::now());
                        }
                        RawEvent::Warning { message } => {
                            let _ = watcher.events.send(WatchEvent::Warning { code: "limit", message });
                        }
                        RawEvent::Failed(message) => {
                            let _ = watcher.events.send(WatchEvent::Error {
                                code: "watchFailed",
                                message,
                                retryable: true,
                            });
                            break;
                        }
                        RawEvent::Closed => {
                            let _ = watcher.events.send(WatchEvent::Error {
                                code: "notConnected",
                                message: "主机连接已断开".to_owned(),
                                retryable: true,
                            });
                            break;
                        }
                    }
                }
                _ = timer => {
                    deadline = None;
                    if !pending.is_empty() {
                        let mut paths = Vec::new();
                        let mut arrived = Vec::new();
                        for (path, is_new) in std::mem::take(&mut pending) {
                            if is_new {
                                arrived.push(path.clone());
                            }
                            paths.push(path);
                        }
                        let _ = watcher.events.send(WatchEvent::Change { paths, arrived });
                    }
                    if rescan_after {
                        rescan_after = false;
                        let _ = watcher.events.send(WatchEvent::Rescan);
                    }
                }
            }
            if watcher.stop.load(Ordering::SeqCst) {
                break;
            }
        }
        watcher.stop.store(true, Ordering::SeqCst);
        watcher.stop_process();
        manager.remove_if_same(&watcher.key, &watcher);
    });
}
