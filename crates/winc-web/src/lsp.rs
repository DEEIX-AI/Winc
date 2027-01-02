//! LSP 原始代理（阶段 3）：浏览器侧纯 JSON 文本帧 ⇄ 远端或本机语言服务器的 `Content-Length` 帧。

use std::io::{self, BufReader, Read, Write};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use tokio::sync::mpsc;
use winc_backend::remote::{Exec, Feed, Running};

use crate::limit::Permit;
use crate::paths;
use crate::state::AppState;

/// 单条 LSP 消息（或单帧 WebSocket 消息）的大小上限。
pub const MAX_LSP_MESSAGE: usize = 16 * 1024 * 1024;
/// 服务端心跳间隔。
const HEARTBEAT: Duration = Duration::from_secs(30);
/// 超过该时间没有任何消息或 Pong 视为客户端失联。
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
/// LSP 头部最大字节数。
const MAX_HEADER: usize = 8 * 1024;

/// 把一条纯 JSON 消息编码为 LSP `Content-Length` 帧。
pub fn encode_lsp_message(body: &[u8]) -> Vec<u8> {
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut frame = Vec::with_capacity(header.len() + body.len());
    frame.extend_from_slice(header.as_bytes());
    frame.extend_from_slice(body);
    frame
}

/// 从流中读取一条 LSP 消息的正文；在两条消息之间遇到 EOF 时返回 `Ok(None)`。
///
/// # Errors
///
/// 头部不完整、缺少 `Content-Length`、长度非法或正文提前结束时返回错误。
pub fn read_lsp_frame(reader: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = reader.read(&mut byte)?;
        if n == 0 {
            if header.is_empty() {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "LSP 头部不完整",
            ));
        }
        header.push(byte[0]);
        if header.len() > MAX_HEADER {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "LSP 头部过长"));
        }
        if header.ends_with(b"\r\n\r\n") {
            header.truncate(header.len() - 4);
            break;
        }
        if header.ends_with(b"\n\n") {
            header.truncate(header.len() - 2);
            break;
        }
    }
    let text = std::str::from_utf8(&header)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "LSP 头部不是 UTF-8"))?;
    let mut length: Option<usize> = None;
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            let parsed = value.trim().parse::<usize>().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "LSP Content-Length 无效")
            })?;
            length = Some(parsed);
        }
    }
    let Some(length) = length else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "LSP 消息缺少 Content-Length",
        ));
    };
    if length > MAX_LSP_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "LSP 消息超过大小上限",
        ));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

/// 包装 `Running` 的可取消缓冲读取器。
struct CancelableRunning {
    running: Running,
    stop: Arc<AtomicBool>,
    buf: Vec<u8>,
    pos: usize,
}

impl Read for CancelableRunning {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.buf.len() {
            if out.is_empty() {
                return Ok(0);
            }
            self.buf.resize(16 * 1024, 0);
            let cancelled = || self.stop.load(Ordering::SeqCst);
            let n = self.running.read_cancellable(&mut self.buf, &cancelled)?;
            self.buf.truncate(n);
            self.pos = 0;
            if n == 0 {
                return Ok(0);
            }
        }
        let n = (self.buf.len() - self.pos).min(out.len());
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// 语言服务器进程：远端（经 SSH 连接运行）或本机（直接子进程）。
#[allow(clippy::large_enum_variant)]
enum LspProcess {
    Remote {
        reader: CancelableRunning,
    },
    Local {
        child: Arc<std::sync::Mutex<Option<Child>>>,
        stdout: BufReader<ChildStdout>,
    },
}

impl Read for LspProcess {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Remote { reader } => reader.read(out),
            Self::Local { stdout, .. } => stdout.read(out),
        }
    }
}

impl LspProcess {
    fn exit_code(self) -> i32 {
        match self {
            Self::Remote { reader } => reader.running.code().flatten().unwrap_or(-1),
            Self::Local { child, .. } => {
                let child = child.lock().unwrap_or_else(|e| e.into_inner()).take();
                child
                    .and_then(|mut child| child.wait().ok())
                    .and_then(|status| status.code())
                    .unwrap_or(-1)
            }
        }
    }
}

async fn send_exit(socket: &mut WebSocket, code: i32, message: Option<String>) {
    let value = match message {
        Some(message) => {
            serde_json::json!({"jsonrpc":"2.0","method":"winc/exit","params":{"code":code,"message":message}})
        }
        None => serde_json::json!({"jsonrpc":"2.0","method":"winc/exit","params":{"code":code}}),
    };
    let _ = socket.send(Message::Text(value.to_string().into())).await;
    let _ = socket.send(Message::Close(None)).await;
}

type KillFn = Box<dyn Fn() + Send + Sync>;

/// 启动语言服务器进程（远端或本机）。
async fn spawn_process(
    state: &Arc<AppState>,
    host: &str,
    language: &str,
) -> Result<(LspProcess, Box<dyn Write + Send>, KillFn), String> {
    let config = state
        .hosts
        .host_config(host)
        .map_err(|error| error.message)?;
    let Some(lsp_command) = config.lsp.get(language).cloned() else {
        return Err("该语言未配置语言服务器白名单".to_owned());
    };
    let host_env = config.env.clone();
    let info = state
        .hosts
        .connection_info(host)
        .map_err(|error| error.message)?;
    if info.is_local() {
        let root_path = paths::wire_to_local(&info.root_real);
        let mut command = Command::new(&lsp_command.program);
        command.args(&lsp_command.args);
        for (name, value) in host_env.iter().chain(lsp_command.env.iter()) {
            command.env(name, value);
        }
        command
            .current_dir(&root_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                "找不到语言服务器程序".to_owned()
            } else {
                format!("无法启动语言服务器：{error}")
            }
        })?;
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            return Err("语言服务器没有标准输入".to_owned());
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            return Err("语言服务器没有标准输出".to_owned());
        };
        let child = Arc::new(std::sync::Mutex::new(Some(child)));
        let kill_child = Arc::clone(&child);
        let kill: KillFn = Box::new(move || {
            let child = kill_child.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(mut child) = child {
                let _ = child.kill();
                let _ = child.wait();
            }
        });
        Ok((
            LspProcess::Local {
                child,
                stdout: BufReader::new(stdout),
            },
            Box::new(stdin),
            kill,
        ))
    } else {
        let running = tokio::task::spawn_blocking(move || -> io::Result<Running> {
            let mut exec = Exec::new(lsp_command.program.as_bytes());
            for arg in &lsp_command.args {
                exec = exec.arg(arg);
            }
            for (name, value) in &host_env {
                exec = exec.env(name, value);
            }
            for (name, value) in &lsp_command.env {
                exec = exec.env(name, value);
            }
            let exec = exec.keep_stdin();
            winc_backend::remote::spawn(&info.root_real_virtual, &exec)
        })
        .await
        .map_err(|error| format!("后台任务失败：{error}"))?
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                "远端找不到语言服务器程序".to_owned()
            } else {
                format!("无法启动语言服务器：{error}")
            }
        })?;
        let input: Feed = running.input();
        let stop = Arc::new(AtomicBool::new(false));
        let kill_stop = Arc::clone(&stop);
        let kill: KillFn = Box::new(move || {
            kill_stop.store(true, Ordering::SeqCst);
        });
        Ok((
            LspProcess::Remote {
                reader: CancelableRunning {
                    running,
                    stop,
                    buf: Vec::new(),
                    pos: 0,
                },
            },
            Box::new(input),
            kill,
        ))
    }
}

/// `/ws/lsp/{host}/{language}` 的会话处理（调用前已校验认证、Origin 与白名单并取得 `permit`）。
pub async fn handle_lsp(
    mut socket: WebSocket,
    state: Arc<AppState>,
    host: String,
    language: String,
    permit: Permit,
) {
    let (process, input, kill) = match spawn_process(&state, &host, &language).await {
        Ok(value) => value,
        Err(message) => {
            send_exit(&mut socket, 1, Some(message)).await;
            drop(permit);
            return;
        }
    };

    let stop = Arc::new(AtomicBool::new(false));
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(64);
    let (in_tx, mut in_rx) = mpsc::channel::<Vec<u8>>(64);

    // 写入线程：浏览器文本帧 → 语言服务器 stdin 的 Content-Length 帧。
    let writer_stop = Arc::clone(&stop);
    std::thread::spawn(move || {
        let mut input = input;
        while let Some(body) = in_rx.blocking_recv() {
            let frame = encode_lsp_message(&body);
            if input.write_all(&frame).is_err() || input.flush().is_err() {
                writer_stop.store(true, Ordering::SeqCst);
                break;
            }
        }
        // 丢弃输入：关闭语言服务器标准输入。
    });

    // 读取线程：语言服务器 stdout 的 Content-Length 帧 → 浏览器纯 JSON 文本帧。
    let reader_out = out_tx.clone();
    let reader_stop = Arc::clone(&stop);
    std::thread::spawn(move || {
        let mut process = process;
        let mut error_message: Option<String> = None;
        loop {
            match read_lsp_frame(&mut process) {
                Ok(Some(body)) => {
                    let text = match String::from_utf8(body) {
                        Ok(text) => text,
                        Err(_) => {
                            error_message = Some("语言服务器输出了非 UTF-8 消息".to_owned());
                            break;
                        }
                    };
                    if reader_out
                        .blocking_send(Message::Text(text.into()))
                        .is_err()
                    {
                        reader_stop.store(true, Ordering::SeqCst);
                        break;
                    }
                }
                Ok(None) => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => break,
                Err(error) => {
                    error_message = Some(format!("读取语言服务器输出失败：{error}"));
                    break;
                }
            }
        }
        if !reader_stop.load(Ordering::SeqCst) {
            let code = process.exit_code();
            let value = match error_message {
                Some(message) => {
                    serde_json::json!({"jsonrpc":"2.0","method":"winc/exit","params":{"code":code,"message":message}})
                }
                None => {
                    serde_json::json!({"jsonrpc":"2.0","method":"winc/exit","params":{"code":code}})
                }
            };
            let _ = reader_out.blocking_send(Message::Text(value.to_string().into()));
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
                    Some(Ok(Message::Text(text))) => {
                        if text.len() > MAX_LSP_MESSAGE {
                            break;
                        }
                        if in_tx.send(text.as_bytes().to_vec()).await.is_err() {
                            break;
                        }
                        last_activity = Instant::now();
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        if bytes.len() > MAX_LSP_MESSAGE {
                            break;
                        }
                        if in_tx.send(bytes.to_vec()).await.is_err() {
                            break;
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
    drop(in_tx);
    let _ = socket.send(Message::Close(None)).await;
    drop(permit);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_roundtrip_and_parse_multiple() {
        let first = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let second = br#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#;
        let mut stream = encode_lsp_message(first);
        stream.extend_from_slice(&encode_lsp_message(second));
        stream.extend_from_slice(&encode_lsp_message("héllo".as_bytes()));
        let mut cursor = io::Cursor::new(stream);
        assert_eq!(read_lsp_frame(&mut cursor).unwrap().unwrap(), first);
        assert_eq!(read_lsp_frame(&mut cursor).unwrap().unwrap(), second);
        assert_eq!(
            read_lsp_frame(&mut cursor).unwrap().unwrap(),
            "héllo".as_bytes()
        );
        assert!(read_lsp_frame(&mut cursor).unwrap().is_none());
    }

    #[test]
    fn frames_accept_lf_headers_and_mixed_case() {
        let raw = b"content-length: 2\nContent-Type: application/vscode-jsonrpc\n\n{}";
        let mut cursor = io::Cursor::new(raw.to_vec());
        assert_eq!(read_lsp_frame(&mut cursor).unwrap().unwrap(), b"{}");
    }

    #[test]
    fn frames_reject_bad_headers() {
        let mut cursor = io::Cursor::new(b"X: y\r\n\r\n{}".to_vec());
        assert!(read_lsp_frame(&mut cursor).is_err());
        let mut cursor = io::Cursor::new(b"Content-Length: 5\r\n\r\n{}".to_vec());
        assert!(read_lsp_frame(&mut cursor).is_err());
        let mut cursor = io::Cursor::new(b"Content-Length: 2\r\n".to_vec());
        assert!(read_lsp_frame(&mut cursor).is_err());
        let too_big = format!("Content-Length: {}\r\n\r\n", MAX_LSP_MESSAGE + 1);
        let mut cursor = io::Cursor::new(too_big.into_bytes());
        assert!(read_lsp_frame(&mut cursor).is_err());
        let mut cursor = io::Cursor::new(Vec::new());
        assert!(read_lsp_frame(&mut cursor).unwrap().is_none());
    }
}
