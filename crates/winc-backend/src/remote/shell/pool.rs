//! Windows 客户端的长连接 SSH 工作池（参考 Mayoi `pool.go`）。
//!
//! Windows 上的 OpenSSH 不支持 `ControlMaster` 复用，因此维护一组运行帧循环
//! （[`super::frame::FRAME_SHELL`] 或 Windows PowerShell 帧服务端）的常驻 `ssh` worker。
//! 同时支持的并发命令数最多为 [`POOL_SIZE`]（4）；取消某条命令时直接结束对应 worker 并重建。

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
use std::thread;

use super::StreamEvent;
use super::frame::{self, Framer};

/// 单个连接维护的常驻 worker 数量上限。
pub(super) const POOL_SIZE: usize = 4;

/// 单个 worker 的输入输出流及结束句柄。
pub(super) struct WorkerPipe {
    pub(super) reader: Box<dyn Read + Send>,
    pub(super) writer: Box<dyn Write + Send>,
    pub(super) kill: Arc<dyn Fn() + Send + Sync>,
}

/// 停止单个 worker 的回调。
type KillFn = Arc<dyn Fn() + Send + Sync>;

/// 并发控制：正在执行任务时的取消句柄。
type ActiveKill = Arc<Mutex<Option<KillFn>>>;

/// 打开新 worker 的工厂函数：第一个 worker 可带交互登录，后续扩容/补充用批处理模式。
pub(super) type OpenWorker = Arc<dyn Fn(bool) -> io::Result<WorkerPipe> + Send + Sync>;

struct Worker {
    framer: Arc<Mutex<Option<Framer>>>,
    kill: KillFn,
    dead: Arc<AtomicBool>,
}

struct Job {
    script: Vec<u8>,
    stdin: Vec<u8>,
    keep_stdin: bool,
    input_rx: Option<mpsc::Receiver<Option<Vec<u8>>>>,
    events: mpsc::Sender<StreamEvent>,
    cancel_flag: Arc<AtomicBool>,
    active_kill: ActiveKill,
}

struct PoolInner {
    live: usize,
    closed: bool,
    lost: bool,
    workers: Vec<Arc<Worker>>,
    queue: VecDeque<Job>,
}

/// 并发命令执行池。
pub(super) struct Pool {
    open: OpenWorker,
    on_lost: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    inner: Mutex<PoolInner>,
    cond: Condvar,
}

impl Pool {
    /// 创建并启动只有 1 个初始 worker 的工作池（用于先完成登录和主机探测，避免密码弹窗多次弹出）。
    pub(super) fn start_one(
        open: OpenWorker,
        on_lost: impl FnOnce() + Send + 'static,
    ) -> io::Result<Arc<Self>> {
        let pool = Arc::new(Self {
            open,
            on_lost: Mutex::new(Some(Box::new(on_lost))),
            inner: Mutex::new(PoolInner {
                live: 0,
                closed: false,
                lost: false,
                workers: Vec::new(),
                queue: VecDeque::new(),
            }),
            cond: Condvar::new(),
        });
        pool.add(true)?;
        Ok(pool)
    }

    /// 按需扩容到最多 [`POOL_SIZE`] 个 worker；即使补充 worker 因需要交互密码失败也不报错。
    pub(super) fn expand(self: &Arc<Self>) {
        let current = self
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .live;
        for _ in current..POOL_SIZE {
            if self.add(false).is_err() {
                break;
            }
        }
    }

    fn add(self: &Arc<Self>, interactive: bool) -> io::Result<()> {
        let pipe = (self.open)(interactive)?;
        let framer = Framer::new(pipe.reader, pipe.writer);
        let worker = Arc::new(Worker {
            framer: Arc::new(Mutex::new(Some(framer))),
            kill: pipe.kill,
            dead: Arc::new(AtomicBool::new(false)),
        });
        {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if inner.closed {
                (worker.kill)();
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "pool closed"));
            }
            inner.workers.push(Arc::clone(&worker));
            inner.live += 1;
            self.cond.notify_all();
        }
        let pool = Arc::clone(self);
        thread::spawn(move || pool.worker_loop(worker));
        Ok(())
    }

    fn worker_loop(self: Arc<Self>, worker: Arc<Worker>) {
        loop {
            let job = {
                let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
                while inner.queue.is_empty()
                    && !inner.closed
                    && !worker.dead.load(Ordering::Relaxed)
                {
                    inner = self
                        .cond
                        .wait(inner)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                if inner.closed || worker.dead.load(Ordering::Relaxed) {
                    break;
                }
                inner.queue.pop_front()
            };
            let Some(job) = job else {
                continue;
            };
            if job.cancel_flag.load(Ordering::Relaxed) {
                let _ = job.events.send(StreamEvent::Error(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "cancelled",
                )));
                continue;
            }
            *job.active_kill
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&worker.kill));
            let res = frame::pump_streaming(
                &worker.framer,
                job.script,
                job.stdin,
                job.keep_stdin,
                job.input_rx,
                &job.events,
            );
            *job.active_kill
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
            match res {
                Ok(code) => {
                    let _ = job.events.send(StreamEvent::Exit(code));
                }
                Err(err) => {
                    let final_err = if job.cancel_flag.load(Ordering::Relaxed) {
                        io::Error::new(io::ErrorKind::Interrupted, "cancelled")
                    } else {
                        self.closed_error(err)
                    };
                    let _ = job.events.send(StreamEvent::Error(final_err));
                    worker.dead.store(true, Ordering::Relaxed);
                    (worker.kill)();
                    break;
                }
            }
        }
        self.worker_gone(&worker);
    }

    fn worker_gone(self: &Arc<Self>, worker: &Arc<Worker>) {
        let closed = {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            inner.live = inner.live.saturating_sub(1);
            inner.workers.retain(|w| !Arc::ptr_eq(w, worker));
            inner.closed
        };
        (worker.kill)();
        if closed {
            return;
        }
        if self.add(false).is_err() {
            self.fail_if_empty();
        }
    }

    fn fail_if_empty(&self) {
        let (jobs, should_notify) = {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if inner.closed || inner.live > 0 {
                return;
            }
            inner.closed = true;
            inner.lost = true;
            let jobs: Vec<_> = inner.queue.drain(..).collect();
            self.cond.notify_all();
            (jobs, true)
        };
        for job in jobs {
            let _ = job.events.send(StreamEvent::Error(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the connection was lost",
            )));
        }
        if should_notify
            && let Some(hook) = self
                .on_lost
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
        {
            hook();
        }
    }

    fn closed_error(&self, fallback: io::Error) -> io::Error {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.lost || inner.closed {
            io::Error::new(io::ErrorKind::BrokenPipe, "the connection was lost")
        } else {
            fallback
        }
    }

    /// 把一条脚本命令提交到池中，返回事件接收端和取消句柄。
    pub(super) fn submit(
        &self,
        script: Vec<u8>,
        stdin: Vec<u8>,
        keep_stdin: bool,
        input_rx: Option<mpsc::Receiver<Option<Vec<u8>>>>,
    ) -> io::Result<(mpsc::Receiver<StreamEvent>, PoolCancel)> {
        let (tx, rx) = mpsc::channel();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let active_kill: ActiveKill = Arc::new(Mutex::new(None));
        let job = Job {
            script,
            stdin,
            keep_stdin,
            input_rx,
            events: tx,
            cancel_flag: Arc::clone(&cancel_flag),
            active_kill: Arc::clone(&active_kill),
        };
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.closed {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the connection was lost",
            ));
        }
        inner.queue.push_back(job);
        self.cond.notify_one();
        Ok((
            rx,
            PoolCancel {
                cancel_flag,
                active_kill,
            },
        ))
    }

    /// 停止所有排队任务与 worker。
    pub(super) fn stop(&self) {
        let (jobs, workers) = {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if inner.closed {
                return;
            }
            inner.closed = true;
            let jobs: Vec<_> = inner.queue.drain(..).collect();
            let workers = std::mem::take(&mut inner.workers);
            self.cond.notify_all();
            (jobs, workers)
        };
        for job in jobs {
            let _ = job.events.send(StreamEvent::Error(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "connection closed",
            )));
        }
        for w in workers {
            w.dead.store(true, Ordering::Relaxed);
            (w.kill)();
        }
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(super) fn is_closed(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed
    }
}

/// 取消提交到 [`Pool`] 的单条命令。
#[derive(Clone)]
pub(super) struct PoolCancel {
    cancel_flag: Arc<AtomicBool>,
    active_kill: ActiveKill,
}

impl PoolCancel {
    pub(super) fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        if let Some(kill) = self
            .active_kill
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            kill();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn pool_runs_concurrent_jobs_and_cancels_cleanly() {
        let spawned = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&spawned);
        let open: OpenWorker = Arc::new(move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
            let mut child = Command::new("sh")
                .args(["-c", super::super::frame::FRAME_SHELL])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let reader = child.stdout.take().unwrap();
            let writer = child.stdin.take().unwrap();
            let child = Arc::new(Mutex::new(Some(child)));
            let child_kill = Arc::clone(&child);
            Ok(WorkerPipe {
                reader: Box::new(reader),
                writer: Box::new(writer),
                kill: Arc::new(move || {
                    if let Some(mut c) = child_kill.lock().unwrap().take() {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                }),
            })
        });

        let pool = Pool::start_one(open, || {}).unwrap();
        pool.expand();
        assert_eq!(spawned.load(Ordering::Relaxed), POOL_SIZE);

        let (rx1, _) = pool
            .submit(b"printf 'hello'".to_vec(), Vec::new(), false, None)
            .unwrap();
        let mut out = Vec::new();
        let mut code = None;
        while let Ok(ev) = rx1.recv() {
            match ev {
                StreamEvent::Stdout(b) => out.extend_from_slice(&b),
                StreamEvent::Exit(c) => {
                    code = Some(c);
                    break;
                }
                StreamEvent::Error(e) => panic!("unexpected error: {e}"),
                StreamEvent::Stderr(_) => {}
            }
        }
        assert_eq!(out, b"hello");
        assert_eq!(code, Some(0));

        // 取消一条长时间运行的命令会杀掉该 worker 并自动补回。
        let (rx2, cancel2) = pool
            .submit(b"sleep 10".to_vec(), Vec::new(), false, None)
            .unwrap();
        thread::sleep(std::time::Duration::from_millis(50));
        cancel2.cancel();
        let mut got_err = None;
        while let Ok(ev) = rx2.recv() {
            if let StreamEvent::Error(e) = ev {
                got_err = Some(e.kind());
                break;
            }
        }
        assert_eq!(got_err, Some(io::ErrorKind::Interrupted));

        pool.stop();
        assert!(pool.is_closed());
    }
}
