//! 终端会话（阶段 2）：`POST /api/terminal` 签发一次性会话，`/ws/terminal/{id}` 桥接远端 PTY 或本机 PTY。

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use axum::http::StatusCode;
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc;
use winc_backend::remote::{TerminalInput, open_terminal};

use crate::error::ApiError;
use crate::limit::{Limiter, Permit};
use crate::paths::{self, ResolveKind};
use crate::remote::ConnectionInfo;
use crate::state::AppState;
use crate::util::random_hex;

/// 一次性终端会话 id 的有效期。
const PENDING_TTL: Duration = Duration::from_secs(60);
/// 客户端单帧输入上限（字节）。
const MAX_INPUT_FRAME: usize = 1024 * 1024;
/// 每次读取 PTY 输出的分块大小。
const OUTPUT_CHUNK: usize = 8 * 1024;
/// 服务端心跳间隔。
const HEARTBEAT: Duration = Duration::from_secs(30);
/// 超过该时间没有任何消息或 Pong 视为客户端失联。
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

struct PendingTerminal {
    host: String,
    cwd: Vec<u8>,
    cols: u16,
    rows: u16,
    shell: Option<String>,
    expires: Instant,
    permit: Permit,
}

/// 终端会话登记表（一次性 id + 并发上限）。
pub struct TerminalRegistry {
    pending: Mutex<HashMap<String, PendingTerminal>>,
    limiter: Arc<Limiter>,
}

/// 已认领的终端会话参数。
pub struct ClaimedTerminal {
    /// 主机 id。
    pub host: String,
    /// 起始目录（真实路径 wire 字节）。
    pub cwd: Vec<u8>,
    /// 列数。
    pub cols: u16,
    /// 行数。
    pub rows: u16,
    /// 可选白名单 Shell。
    pub shell: Option<String>,
    permit: Permit,
}

const ALLOWED_SHELLS: &[&str] = &["bash", "zsh", "sh", "python3"];

/// 校验请求的可选 Shell（仅允许固定白名单）。
///
/// # Errors
///
/// 请求的 Shell 不在白名单时返回 400。
pub fn validate_requested_shell(shell: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = shell.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !ALLOWED_SHELLS.contains(&raw) {
        return Err(ApiError::invalid(
            "不支持的 Shell，仅允许 bash / zsh / sh / python3",
        ));
    }
    Ok(Some(raw.to_owned()))
}

impl TerminalRegistry {
    /// 创建登记表；`limiter` 用于全局并发终端限制。
    pub fn new(limiter: Arc<Limiter>) -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            limiter,
        }
    }

    /// 校验起始目录并签发一次性会话 id，返回 `(id, 有效期秒数)`。
    ///
    /// # Errors
    ///
    /// 路径非法、主机未连接、目录不存在/越界或并发终端数达到上限时返回错误。
    pub fn create(
        &self,
        state: &AppState,
        host: &str,
        path: &str,
        cols: u16,
        rows: u16,
        shell: Option<&str>,
    ) -> Result<(String, u64), ApiError> {
        paths::validate_rel(path, true)?;
        let validated_shell = validate_requested_shell(shell)?;
        let info = state.hosts.connection_info(host)?;
        let target_wire = paths::join_wire(&info.root_real, path);
        let resolved = paths::resolve_in(&info, &target_wire)?;
        let real = match resolved.kind {
            ResolveKind::Dir => resolved.path,
            ResolveKind::File => return Err(ApiError::invalid("终端起始路径不是目录")),
            ResolveKind::Missing => return Err(ApiError::not_found("终端起始目录不存在")),
        };
        if paths::rel_under(&real, &info.root_real).is_none() {
            return Err(ApiError::forbidden("路径超出根目录范围"));
        }
        let Some(permit) = self.limiter.try_acquire("global") else {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rateLimited",
                "终端数量已达上限",
                true,
                None,
            ));
        };
        let now = Instant::now();
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.retain(|_, entry| entry.expires > now);
        let id =
            random_hex(24).map_err(|error| ApiError::internal(format!("随机数不可用：{error}")))?;
        pending.insert(
            id.clone(),
            PendingTerminal {
                host: host.to_owned(),
                cwd: real,
                cols: cols.clamp(1, 1000),
                rows: rows.clamp(1, 1000),
                shell: validated_shell,
                expires: now + PENDING_TTL,
                permit,
            },
        );
        Ok((id, PENDING_TTL.as_secs()))
    }

    /// 会话 id 是否有效（未过期且未被认领）。
    pub fn peek(&self, id: &str) -> bool {
        let now = Instant::now();
        let pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.get(id).is_some_and(|entry| entry.expires > now)
    }

    /// 认领会话 id（一次性）；无效或过期时返回 `None`。
    pub fn claim(&self, id: &str) -> Option<ClaimedTerminal> {
        let now = Instant::now();
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        match pending.remove(id) {
            Some(entry) if entry.expires > now => Some(ClaimedTerminal {
                host: entry.host,
                cwd: entry.cwd,
                cols: entry.cols,
                rows: entry.rows,
                shell: entry.shell,
                permit: entry.permit,
            }),
            _ => None,
        }
    }
}

/// 对 POSIX shell 的单个词加单引号。
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn is_python_repl(shell: &str) -> bool {
    Path::new(shell)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "python3" || n == "python")
}

/// 构造远端终端启动命令：进入 `cwd` 后启动登录 shell 或 Python REPL。
pub fn build_command(shell: Option<&str>, cwd: &str) -> String {
    let start = match shell.map(str::trim).filter(|shell| !shell.is_empty()) {
        Some(shell) if is_python_repl(shell) => format!("exec {}", shell_quote(shell)),
        Some(shell) => format!("exec {} -l", shell_quote(shell)),
        None => r#"exec "${SHELL:-$(command -v bash || echo /bin/sh)}" -l"#.to_owned(),
    };
    format!("cd {} && {start}", shell_quote(cwd))
}

enum InputCommand {
    Data(Vec<u8>),
    Resize { cols: u16, rows: u16 },
}

#[allow(clippy::large_enum_variant)]
enum TerminalReader {
    Remote {
        running: winc_backend::remote::Running,
        stop: Arc<AtomicBool>,
    },
    Local {
        output: Box<dyn Read + Send>,
        wait: Box<dyn FnOnce() -> Option<i32> + Send>,
    },
}

enum TerminalWriter {
    Remote(TerminalInput),
    Local {
        writer: Box<dyn Write + Send>,
        resize: Box<dyn Fn(u16, u16) + Send + Sync>,
    },
}

struct OpenedTerminal {
    reader: TerminalReader,
    writer: TerminalWriter,
    kill: Box<dyn Fn() + Send + Sync>,
}

fn resolve_local_shell(requested: &str) -> String {
    let candidates: &[&str] = match requested {
        "bash" => &["/bin/bash", "/usr/bin/bash", "bash"],
        "zsh" => &["/bin/zsh", "/usr/bin/zsh", "zsh"],
        "sh" => &["/bin/sh", "/usr/bin/sh", "sh"],
        "python3" => &["/usr/bin/python3", "/bin/python3", "python3"],
        other => return other.to_owned(),
    };
    for c in candidates {
        if c.starts_with('/') && Path::new(c).exists() {
            return (*c).to_owned();
        }
    }
    candidates[candidates.len() - 1].to_owned()
}

fn local_shell(configured: Option<&str>) -> String {
    if let Some(shell) = configured.map(str::trim).filter(|shell| !shell.is_empty()) {
        return resolve_local_shell(shell);
    }
    if let Ok(shell) = std::env::var("SHELL")
        && !shell.trim().is_empty()
    {
        return shell;
    }
    if Path::new("/bin/bash").exists() {
        "/bin/bash".to_owned()
    } else {
        "/bin/sh".to_owned()
    }
}

fn open_process(
    info: &ConnectionInfo,
    shell: Option<&str>,
    cwd_wire: &[u8],
    cols: u16,
    rows: u16,
) -> Result<OpenedTerminal, ApiError> {
    if info.is_local() {
        let cwd = paths::wire_to_local(cwd_wire);
        let shell_path = local_shell(shell);
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| ApiError::internal(format!("无法创建伪终端：{error}")))?;
        let mut command = CommandBuilder::new(&shell_path);
        if !is_python_repl(&shell_path) {
            command.arg("-l");
        }
        command.cwd(&cwd);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| ApiError::internal(format!("无法启动终端：{error}")))?;
        drop(pair.slave);
        let master: Box<dyn MasterPty + Send> = pair.master;
        let output = master
            .try_clone_reader()
            .map_err(|error| ApiError::internal(format!("无法读取终端输出：{error}")))?;
        let writer = master
            .take_writer()
            .map_err(|error| ApiError::internal(format!("无法写入终端输入：{error}")))?;
        let master = Arc::new(Mutex::new(master));
        let child_slot = Arc::new(Mutex::new(Some(child)));
        let resize_master = Arc::clone(&master);
        let resize = move |cols: u16, rows: u16| {
            if let Ok(master) = resize_master.lock() {
                let _ = master.resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                });
            }
        };
        let kill_slot = Arc::clone(&child_slot);
        let kill = move || {
            let child = kill_slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(mut child) = child {
                let _ = child.kill();
                let _ = child.wait();
            }
        };
        let wait_slot = Arc::clone(&child_slot);
        let wait = move || {
            let child = wait_slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            child
                .and_then(|mut child| child.wait().ok())
                .map(|status| status.exit_code() as i32)
        };
        Ok(OpenedTerminal {
            reader: TerminalReader::Local {
                output,
                wait: Box::new(wait),
            },
            writer: TerminalWriter::Local {
                writer,
                resize: Box::new(resize),
            },
            kill: Box::new(kill),
        })
    } else {
        let target = info
            .target
            .clone()
            .ok_or_else(|| ApiError::not_connected("远端连接已断开"))?;
        let cwd = String::from_utf8(cwd_wire.to_vec())
            .map_err(|_| ApiError::invalid("起始目录不是有效的 UTF-8 路径"))?;
        let command = build_command(shell, &cwd);
        let size = [cols, rows, 0, 0];
        let (running, input) = open_terminal(&target, size, command.as_bytes(), |_written| {})
            .map_err(|error| ApiError::from_io(&error))?;
        let stopper = running.stopper();
        let stop = Arc::new(AtomicBool::new(false));
        let kill_stop = Arc::clone(&stop);
        let kill = move || {
            kill_stop.store(true, Ordering::SeqCst);
            stopper.stop();
        };
        Ok(OpenedTerminal {
            reader: TerminalReader::Remote { running, stop },
            writer: TerminalWriter::Remote(input),
            kill: Box::new(kill),
        })
    }
}

async fn send_control(socket: &mut WebSocket, value: serde_json::Value) {
    let _ = socket.send(Message::Text(value.to_string().into())).await;
}

async fn reject(socket: &mut WebSocket, code: &str, message: &str, retryable: bool) {
    send_control(
        socket,
        serde_json::json!({"type":"terminal.error","code":code,"message":message,"retryable":retryable}),
    )
    .await;
    let _ = socket.send(Message::Close(None)).await;
}

/// `/ws/terminal/{id}` 的会话处理。
pub async fn handle_terminal(mut socket: WebSocket, state: Arc<AppState>, id: String) {
    let Some(claimed) = state.terminals.claim(&id) else {
        reject(&mut socket, "notFound", "终端会话不存在或已过期", false).await;
        return;
    };
    let info = match state.hosts.connection_info(&claimed.host) {
        Ok(info) => info,
        Err(error) => {
            reject(&mut socket, error.code, &error.message, error.retryable).await;
            return;
        }
    };
    let shell = claimed.shell.clone().or_else(|| {
        state
            .hosts
            .host_config(&claimed.host)
            .ok()
            .and_then(|cfg| cfg.shell.clone())
    });
    let cwd = claimed.cwd.clone();
    let cols = claimed.cols;
    let rows = claimed.rows;
    let opened = tokio::task::spawn_blocking(move || {
        open_process(&info, shell.as_deref(), &cwd, cols, rows)
    })
    .await;
    let opened = match opened {
        Ok(Ok(opened)) => opened,
        Ok(Err(error)) => {
            reject(&mut socket, error.code, &error.message, error.retryable).await;
            return;
        }
        Err(error) => {
            reject(
                &mut socket,
                "internal",
                &format!("后台任务失败：{error}"),
                true,
            )
            .await;
            return;
        }
    };
    let _permit = claimed.permit;

    send_control(&mut socket, serde_json::json!({"type":"terminal.ready"})).await;

    let (out_tx, mut out_rx) = mpsc::channel::<Message>(64);
    let (input_tx, input_rx) = mpsc::channel::<InputCommand>(64);
    let stop = Arc::new(AtomicBool::new(false));
    let OpenedTerminal {
        reader,
        writer,
        kill,
    } = opened;

    // 输入线程：把键盘字节与尺寸变化写入 PTY。
    let input_stop = Arc::clone(&stop);
    std::thread::spawn(move || {
        let mut writer = writer;
        let mut rx = input_rx;
        while let Some(command) = rx.blocking_recv() {
            let result: std::io::Result<()> = match (command, &mut writer) {
                (InputCommand::Data(bytes), TerminalWriter::Remote(input)) => input.write(&bytes),
                (InputCommand::Resize { cols, rows }, TerminalWriter::Remote(input)) => {
                    input.resize([cols, rows, 0, 0])
                }
                (InputCommand::Data(bytes), TerminalWriter::Local { writer, .. }) => {
                    writer.write_all(&bytes).and_then(|_| writer.flush())
                }
                (InputCommand::Resize { cols, rows }, TerminalWriter::Local { resize, .. }) => {
                    resize(cols, rows);
                    Ok(())
                }
            };
            if result.is_err() || input_stop.load(Ordering::SeqCst) {
                break;
            }
        }
        // 丢弃 writer：关闭 PTY 输入，远端/本机 shell 随之挂断。
    });

    // 输出线程：阻塞读取 PTY 输出，写入有界 channel（背压到 WebSocket）。
    let reader_out = out_tx.clone();
    let reader_stop = Arc::clone(&stop);
    std::thread::spawn(move || {
        let mut buf = vec![0u8; OUTPUT_CHUNK];
        let mut error_message: Option<String> = None;

        let code: Option<i32> = match reader {
            TerminalReader::Remote { mut running, stop } => {
                let cancelled = || stop.load(Ordering::SeqCst);
                loop {
                    match running.read_cancellable(&mut buf, &cancelled) {
                        Ok(0) => break,
                        Ok(n) => {
                            if reader_out
                                .blocking_send(Message::Binary(buf[..n].to_vec().into()))
                                .is_err()
                            {
                                reader_stop.store(true, Ordering::SeqCst);
                                break;
                            }
                        }
                        Err(error) if error.kind() == ErrorKind::Interrupted => break,
                        Err(error) => {
                            error_message = Some(format!("读取终端输出失败：{error}"));
                            break;
                        }
                    }
                }
                running.code().flatten()
            }
            TerminalReader::Local { mut output, wait } => {
                loop {
                    match output.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if reader_out
                                .blocking_send(Message::Binary(buf[..n].to_vec().into()))
                                .is_err()
                            {
                                reader_stop.store(true, Ordering::SeqCst);
                                break;
                            }
                        }
                        Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                        Err(_) if reader_stop.load(Ordering::SeqCst) => break,
                        Err(error) => {
                            error_message = Some(format!("读取终端输出失败：{error}"));
                            break;
                        }
                    }
                }
                wait()
            }
        };
        if !reader_stop.load(Ordering::SeqCst) {
            if let Some(message) = error_message {
                let value = serde_json::json!({"type":"terminal.error","code":"internal","message":message,"retryable":true});
                let _ = reader_out.blocking_send(Message::Text(value.to_string().into()));
            } else {
                let value = serde_json::json!({"type":"terminal.exit","code":code.unwrap_or(-1)});
                let _ = reader_out.blocking_send(Message::Text(value.to_string().into()));
            }
        }
    });
    drop(out_tx);

    let mut ping = tokio::time::interval(HEARTBEAT);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping.tick().await;
    let mut last_activity = Instant::now();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        if bytes.len() > MAX_INPUT_FRAME {
                            break;
                        }
                        if input_tx.send(InputCommand::Data(bytes.to_vec())).await.is_err() {
                            break;
                        }
                        last_activity = Instant::now();
                    }
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                            match value.get("type").and_then(|v| v.as_str()) {
                                Some("resize") => {
                                    let cols = value.get("cols").and_then(|v| v.as_u64()).unwrap_or(80);
                                    let rows = value.get("rows").and_then(|v| v.as_u64()).unwrap_or(24);
                                    let command = InputCommand::Resize {
                                        cols: cols.clamp(1, 1000) as u16,
                                        rows: rows.clamp(1, 1000) as u16,
                                    };
                                    if input_tx.send(command).await.is_err() {
                                        break;
                                    }
                                }
                                Some("close") => break,
                                _ => {}
                            }
                        }
                        last_activity = Instant::now();
                    }
                    Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => {
                        last_activity = Instant::now();
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                }
            }
            out = out_rx.recv() => {
                match out {
                    Some(message) => {
                        if socket.send(message).await.is_err() {
                            break;
                        }
                        last_activity = Instant::now();
                    }
                    None => break,
                }
            }
            _ = ping.tick() => {
                if last_activity.elapsed() > IDLE_TIMEOUT {
                    break;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }
    stop.store(true, Ordering::SeqCst);
    kill();
    drop(input_tx);
    let _ = socket.send(Message::Close(None)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("/srv/app"), "'/srv/app'");
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn command_uses_configured_or_login_shell() {
        let command = build_command(Some("/bin/bash"), "/srv/app");
        assert_eq!(command, "cd '/srv/app' && exec '/bin/bash' -l");
        let default = build_command(None, "/srv/a b");
        assert!(default.starts_with("cd '/srv/a b' && exec \"${SHELL:-"));
        assert!(default.ends_with("\" -l"));
        assert_eq!(
            build_command(Some("python3"), "/srv/app"),
            "cd '/srv/app' && exec 'python3'"
        );
    }

    #[test]
    fn requested_shell_is_strictly_whitelisted() {
        assert_eq!(validate_requested_shell(None).unwrap(), None);
        assert_eq!(validate_requested_shell(Some("")).unwrap(), None);
        assert_eq!(
            validate_requested_shell(Some("bash")).unwrap(),
            Some("bash".to_owned())
        );
        assert_eq!(
            validate_requested_shell(Some("python3")).unwrap(),
            Some("python3".to_owned())
        );
        assert!(validate_requested_shell(Some("rm")).is_err());
        assert!(validate_requested_shell(Some("/bin/bash;id")).is_err());
    }
}
