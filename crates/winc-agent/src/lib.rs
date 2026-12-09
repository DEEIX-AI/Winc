//! 外部 coding agent 与编辑器的连接。
//!
//! 目前实现 Claude Code 的 IDE 协议：CLI 启动时扫描 `~/.claude/ide/*.lock`，按工作目录
//! 找到本程序写的 lock 文件，再连上其中记录的本地 WebSocket 端口。连接建立后，本模块把
//! `selection_changed` 通知推给 CLI；CLI 在下一条消息里带上文件路径和行号，需要时自己读文件。
//!
//! 只实现 CLI 用到的最小 MCP：`initialize`、`tools/list`（空）、`ping` 和这条通知。以后接
//! ACP（pi、dsh、Codex）等其他连接方式时，也放在这个 crate 里。

mod lock;
mod ws;

use std::collections::BTreeMap;
use std::io;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winc_config::Json;

/// 握手后等这么久再推第一次选区：给 CLI 注册通知处理的时间。
const FIRST_SELECTION_DELAY: Duration = Duration::from_millis(300);
/// 检查新选区的间隔。
const WRITE_POLL: Duration = Duration::from_millis(50);
/// 接受连接的空转间隔。
const ACCEPT_POLL: Duration = Duration::from_millis(50);

/// 当前编辑区的文件与位置。
#[derive(Clone, Debug)]
pub struct Selection {
    /// 选中的文本；没有选中或超过复制上限时为空。
    pub text: String,
    /// 文件的绝对路径。
    pub file_path: String,
    /// 同一个文件的 `file://` URI。
    pub file_url: String,
    /// 选区起点：0-based 行号和字符列。
    pub start: (usize, usize),
    /// 选区终点：0-based 行号和字符列。
    pub end: (usize, usize),
    /// 是否只是光标、没有选中文本。
    pub is_empty: bool,
}

/// 一个窗口的 agent 连接服务。退出作用域时停止线程并删除 lock 文件。
pub struct Server {
    port: u16,
    token: String,
    dir: PathBuf,
    lock: PathBuf,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    connections: Arc<Mutex<Vec<(u64, TcpStream)>>>,
}

/// 各连接共用的最新选区。
#[derive(Default)]
struct Shared {
    /// 每次 [`Server::set_selection`] 递增，连接据此判断有没有新内容。
    generation: u64,
    /// 最新的选区。
    selection: Option<Selection>,
}

impl Server {
    /// 在 Claude Code 的默认配置目录下启动。
    ///
    /// # Errors
    ///
    /// 找不到用户目录、无法监听本地端口或写 lock 文件时返回错误。
    pub fn start(folders: Vec<PathBuf>) -> io::Result<Server> {
        let dir = lock::config_dir()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
        Self::start_in(&dir, folders)
    }

    /// 在指定目录下写 lock 文件；主要供测试使用。
    ///
    /// # Errors
    ///
    /// 无法监听本地端口或写 lock 文件时返回错误。
    pub fn start_in(dir: &Path, folders: Vec<PathBuf>) -> io::Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = token();
        let lock = lock::write(dir, port, &token, &folders)?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(Mutex::new(Vec::new()));
        let accept = thread::Builder::new().name("winc-agent".into()).spawn({
            let shared = Arc::clone(&shared);
            let stop = Arc::clone(&stop);
            let connections = Arc::clone(&connections);
            let token = token.clone();
            move || serve(listener, token, shared, stop, connections)
        });
        let accept = match accept {
            Ok(accept) => accept,
            Err(error) => {
                let _ = std::fs::remove_file(&lock);
                return Err(error);
            }
        };
        Ok(Server {
            port,
            token,
            dir: dir.to_path_buf(),
            lock,
            shared,
            stop,
            accept: Some(accept),
            connections,
        })
    }

    /// 返回 CLI 需要连接的本地端口。
    pub fn port(&self) -> u16 {
        self.port
    }

    /// 更新发给 CLI 的选区；下次连接或下一次检查时发出。
    pub fn set_selection(&self, selection: Selection) {
        let mut shared = lock_shared(&self.shared);
        shared.generation = shared.generation.wrapping_add(1);
        shared.selection = Some(selection);
    }

    /// 工作区目录变化时重写 lock 文件。
    pub fn set_folders(&self, folders: Vec<PathBuf>) {
        let _ = lock::write(&self.dir, self.port, &self.token, &folders);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for (_, stream) in lock_shared(&self.connections).iter() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        let _ = std::fs::remove_file(&self.lock);
    }
}

/// 接受连接；每个连接一个读线程和一个写线程。
fn serve(
    listener: TcpListener,
    token: String,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    connections: Arc<Mutex<Vec<(u64, TcpStream)>>>,
) {
    let mut next = 0u64;
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let id = next;
                next = next.wrapping_add(1);
                if let Ok(clone) = stream.try_clone() {
                    lock_shared(&connections).push((id, clone));
                }
                let spawned = thread::Builder::new()
                    .name("winc-agent-conn".into())
                    .spawn({
                        let token = token.clone();
                        let shared = Arc::clone(&shared);
                        let stop = Arc::clone(&stop);
                        let connections = Arc::clone(&connections);
                        move || {
                            let _ = connection(stream, &token, shared, stop);
                            lock_shared(&connections).retain(|(other, _)| *other != id);
                        }
                    });
                if spawned.is_err() {
                    lock_shared(&connections).retain(|(other, _)| *other != id);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL);
            }
            Err(_) => break,
        }
    }
}

/// 处理一个 CLI 连接：同步响应 MCP 请求，另一个线程推送选区。
fn connection(
    mut stream: TcpStream,
    token: &str,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
) -> io::Result<()> {
    // 监听套接字是空转的；接受下来的连接要恢复阻塞读。
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    ws::handshake(&mut stream, token)?;
    stream.set_read_timeout(None)?;
    // 读和写各用一个句柄；写由两个线程共用，避免帧交错。
    let write = Arc::new(Mutex::new(stream.try_clone()?));
    let ready = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let writer = thread::Builder::new()
        .name("winc-agent-writer".into())
        .spawn({
            let write = Arc::clone(&write);
            let shared = Arc::clone(&shared);
            let ready = Arc::clone(&ready);
            let done = Arc::clone(&done);
            let stop = Arc::clone(&stop);
            move || write_loop(write, shared, ready, done, stop)
        })?;
    loop {
        if stop.load(Ordering::Relaxed) || done.load(Ordering::Relaxed) {
            break;
        }
        match ws::read_text(&mut stream) {
            Ok(Some(text)) => {
                if let Some(response) = handle(&text, &ready) {
                    let mut stream = lock_shared(&write);
                    if ws::write_text(&mut stream, &response).is_err() {
                        break;
                    }
                }
            }
            Ok(None) | Err(_) => break,
        }
    }
    done.store(true, Ordering::Relaxed);
    let _ = stream.shutdown(Shutdown::Both);
    let _ = writer.join();
    Ok(())
}

/// 选区变化时把 `selection_changed` 写给 CLI。
fn write_loop(
    stream: Arc<Mutex<TcpStream>>,
    shared: Arc<Mutex<Shared>>,
    ready: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let mut send_at = None;
    let mut sent = 0;
    while !stop.load(Ordering::Relaxed) && !done.load(Ordering::Relaxed) {
        if ready.load(Ordering::Relaxed) && send_at.is_none() {
            send_at = Some(Instant::now() + FIRST_SELECTION_DELAY);
        }
        if send_at.is_some_and(|at| Instant::now() >= at) {
            let (generation, selection) = {
                let shared = lock_shared(&shared);
                (shared.generation, shared.selection.clone())
            };
            if generation != sent
                && let Some(selection) = selection
            {
                let mut stream = lock_shared(&stream);
                if ws::write_text(&mut stream, &notification(&selection)).is_err() {
                    let _ = stream.shutdown(Shutdown::Both);
                    done.store(true, Ordering::Relaxed);
                    break;
                }
                sent = generation;
            }
        }
        thread::sleep(WRITE_POLL);
    }
}

/// 处理一条 MCP 消息；需要响应时返回 JSON。
fn handle(text: &str, ready: &AtomicBool) -> Option<String> {
    let Some(message) = Json::parse(text) else {
        return Some(error(Json::Null, -32700, "Parse error"));
    };
    let id = message.get("id").cloned();
    let Some(method) = message.get("method").and_then(Json::as_str) else {
        return id.map(|id| error(id, -32600, "Invalid Request"));
    };
    match (method, id) {
        ("initialize", Some(id)) => {
            // 回客户端请求的版本：这里用到的几项在各个 MCP 版本中相同。
            let version = message
                .get("params")
                .and_then(|params| params.get("protocolVersion"))
                .and_then(Json::as_str)
                .unwrap_or("2025-06-18");
            ready.store(true, Ordering::Relaxed);
            Some(result(
                id,
                Json::object([
                    ("protocolVersion", Json::String(version.into())),
                    ("capabilities", Json::object([("tools", empty_object())])),
                    (
                        "serverInfo",
                        Json::object([
                            ("name", Json::String("Winc IDE MCP".into())),
                            ("version", Json::String(winc_version::VERSION.into())),
                        ]),
                    ),
                ]),
            ))
        }
        ("notifications/initialized", None) => {
            ready.store(true, Ordering::Relaxed);
            None
        }
        ("tools/list", Some(id)) => Some(result(
            id,
            Json::object([("tools", Json::Array(Vec::new()))]),
        )),
        ("ping", Some(id)) => Some(result(id, empty_object())),
        (_, Some(id)) => Some(error(id, -32601, "Method not found")),
        (_, None) => None,
    }
}

/// 一条 `selection_changed` 通知。
fn notification(selection: &Selection) -> String {
    let point = |(line, character): (usize, usize)| {
        Json::object([
            ("line", Json::Number(line as f64)),
            ("character", Json::Number(character as f64)),
        ])
    };
    Json::object([
        ("jsonrpc", Json::String("2.0".into())),
        ("method", Json::String("selection_changed".into())),
        (
            "params",
            Json::object([
                ("text", Json::String(selection.text.clone())),
                ("filePath", Json::String(selection.file_path.clone())),
                ("fileUrl", Json::String(selection.file_url.clone())),
                (
                    "selection",
                    Json::object([
                        ("start", point(selection.start)),
                        ("end", point(selection.end)),
                        ("isEmpty", Json::Bool(selection.is_empty)),
                    ]),
                ),
            ]),
        ),
    ])
    .compact()
}

/// 一个 JSON-RPC 成功响应。
fn result(id: Json, result: Json) -> String {
    Json::object([
        ("jsonrpc", Json::String("2.0".into())),
        ("id", id),
        ("result", result),
    ])
    .compact()
}

/// 一个 JSON-RPC 错误响应。
fn error(id: Json, code: i64, message: &str) -> String {
    Json::object([
        ("jsonrpc", Json::String("2.0".into())),
        ("id", id),
        (
            "error",
            Json::object([
                ("code", Json::Number(code as f64)),
                ("message", Json::String(message.into())),
            ]),
        ),
    ])
    .compact()
}

/// 空 JSON 对象。
fn empty_object() -> Json {
    Json::Object(BTreeMap::new())
}

/// 生成 lock 文件中的鉴权值。只需要在本机不可预测，不需要密码学强度。
fn token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher as _, Hasher as _};

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let pid = std::process::id();
    let mut first = RandomState::new().build_hasher();
    first.write_u128(now);
    first.write_u32(pid);
    let mut second = RandomState::new().build_hasher();
    second.write_u128(!now);
    second.write_u32(pid);
    format!("{:016x}{:016x}", first.finish(), second.finish())
}

/// 锁一个互斥量；某个线程 panic 后仍取用其中的值。
fn lock_shared<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
