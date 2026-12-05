//! Windows 客户端长连接工作池的帧协议与远端工作进程脚本（参考 Mayoi `frame.go` / `shell.go`）。
//!
//! 协议格式：`"<kind> <length>\n"` 后紧跟 `length` 字节原始载荷（可包含任意字节与 NUL）。
//! - 客户端发送：`C`（脚本正文）、若干 `I`（标准输入分片）、`E`（标准输入结束）
//! - 远端返回：若干 `O`（标准输出）、`R`（标准错误）、`X`（十进制退出码）

use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;

/// 每段标准输入/输出的建议分片大小（32 KiB）。
pub(super) const FRAME_CHUNK: usize = 32 << 10;
/// 单帧允许的最大长度（8 MiB）。
const FRAME_MAX: usize = 8 << 20;

pub(super) const FRAME_CMD: u8 = b'C';
pub(super) const FRAME_IN: u8 = b'I';
pub(super) const FRAME_END: u8 = b'E';
pub(super) const FRAME_OUT: u8 = b'O';
pub(super) const FRAME_ERR: u8 = b'R';
pub(super) const FRAME_EXIT: u8 = b'X';

/// POSIX 远端长连接工作进程循环：只需要 `sh`、`dd`、`mkfifo` 和 `mktemp`，无需在远端安装任何程序。
pub(super) const FRAME_SHELL: &str = r#"
exec 7<&0 8>&1
d=$(mktemp -d "${TMPDIR:-/tmp}/winc-frame.XXXXXX") || exit 1
trap 'rm -rf "$d"' EXIT
mkfifo "$d/in" "$d/out" "$d/err" || exit 1
emit() {
  while ! mkdir "$d/lock" 2>/dev/null; do
    sleep 0.05
  done
  n=$(wc -c < "$2" | tr -cd 0-9)
  printf '%s %s\n' "$1" "$n" >&8
  dd if="$2" bs=32768 >&8 2>/dev/null
  rmdir "$d/lock"
}
pump() {
  exec 3<"$1" || exit 1
  while true; do
    dd bs=32768 count=1 <&3 >"$d/c.$2" 2>/dev/null
    n=$(wc -c < "$d/c.$2" | tr -cd 0-9)
    if [ "$n" -eq 0 ]; then
      break
    fi
    emit "$2" "$d/c.$2"
  done
}
while IFS= read -r hdr <&7; do
  kind=${hdr%% *}
  n=${hdr#* }
  if [ "$kind" != C ]; then
    exit 1
  fi
  if [ "$n" -eq 0 ]; then
    : > "$d/script"
  else
    dd bs=1 count="$n" <&7 >"$d/script" 2>/dev/null || exit 1
  fi
  pump "$d/out" O &
  opid=$!
  pump "$d/err" R &
  epid=$!
  if command -v stdbuf >/dev/null 2>&1; then
    stdbuf -o0 -e0 sh "$d/script" <"$d/in" >"$d/out" 2>"$d/err" &
  else
    sh "$d/script" <"$d/in" >"$d/out" 2>"$d/err" &
  fi
  spid=$!
  exec 9>"$d/in"
  drop=0
  while IFS= read -r ih <&7; do
    ik=${ih%% *}
    il=${ih#* }
    if [ "$ik" = E ]; then
      break
    fi
    if [ "$ik" != I ]; then
      exit 1
    fi
    if [ "$il" -eq 0 ]; then
      continue
    fi
    if [ "$drop" -eq 1 ]; then
      dd bs=1 count="$il" <&7 >/dev/null 2>/dev/null
    else
      dd bs=1 count="$il" <&7 >&9 2>/dev/null || drop=1
    fi
  done
  exec 9>&-
  wait "$spid"
  code=$?
  wait "$opid"
  wait "$epid"
  printf '%s' "$code" > "$d/code"
  emit X "$d/code"
done
"#;

/// 读出一帧：`"<kind> <length>\n"` + `length` 字节载荷；流正常结束返回 `Ok(None)`。
pub(super) fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut header = Vec::new();
    let n = reader.read_until(b'\n', &mut header)?;
    if n == 0 {
        return Ok(None);
    }
    while header.last().is_some_and(|&b| b == b'\n' || b == b'\r') {
        header.pop();
    }
    if header.len() < 3 || header[1] != b' ' {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "remote frame: bad header",
        ));
    }
    let kind = header[0];
    let len_str = std::str::from_utf8(&header[2..])
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "remote frame: bad length"))?;
    let len: usize = len_str
        .parse()
        .ok()
        .filter(|&n| n <= FRAME_MAX)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "remote frame: bad length"))?;
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    Ok(Some((kind, payload)))
}

/// 写出一帧并立即刷新。
pub(super) fn write_frame(writer: &mut impl Write, kind: u8, payload: &[u8]) -> io::Result<()> {
    let hdr = format!("{} {}\n", char::from(kind), payload.len());
    writer.write_all(hdr.as_bytes())?;
    if !payload.is_empty() {
        writer.write_all(payload)?;
    }
    writer.flush()
}

/// 封装与单个 worker 的双向帧收发。
pub(super) struct Framer {
    reader: BufReader<Box<dyn Read + Send>>,
    writer: Mutex<BufWriter<Box<dyn Write + Send>>>,
}

impl Framer {
    pub(super) fn new(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
    ) -> Self {
        Self {
            reader: BufReader::new(Box::new(reader)),
            writer: Mutex::new(BufWriter::new(Box::new(writer))),
        }
    }

    pub(super) fn write(&self, kind: u8, payload: &[u8]) -> io::Result<()> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        write_frame(&mut *writer, kind, payload)
    }

    pub(super) fn read(&mut self) -> io::Result<Option<(u8, Vec<u8>)>> {
        read_frame(&mut self.reader)
    }
}

/// 在一个独立 `Framer` 上执行一次带静态 `stdin` 的命令，通过 `event_tx` 流式输出。
pub(super) enum StreamEvent {
    Stdout(Vec<u8>),
    #[cfg_attr(not(windows), allow(dead_code))]
    Stderr(Vec<u8>),
    Exit(i32),
    Error(io::Error),
}

/// 在 `framer` 上发送命令 `script` 及初始 `stdin`（如果不保持打开则同时发 `E`）。
/// 返回读取输出直到 `X` 结束的线程和输入通道（仅 `keep_stdin` 时有值）。
pub(super) fn run_round_trip(
    framer: &mut Framer,
    script: &[u8],
    stdin: &[u8],
    on_stdout: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    on_stderr: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<i32> {
    framer.write(FRAME_CMD, script)?;
    for chunk in stdin.chunks(FRAME_CHUNK) {
        framer.write(FRAME_IN, chunk)?;
    }
    framer.write(FRAME_END, &[])?;
    loop {
        let Some((kind, payload)) = framer.read()? else {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "remote worker exited",
            ));
        };
        match kind {
            FRAME_OUT => on_stdout(&payload)?,
            FRAME_ERR => on_stderr(&payload)?,
            FRAME_EXIT => {
                let code = std::str::from_utf8(&payload)
                    .ok()
                    .and_then(|s| s.trim().parse::<i32>().ok())
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "remote frame: bad exit code")
                    })?;
                return Ok(code);
            }
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("remote frame: unexpected kind {other}"),
                ));
            }
        }
    }
}

/// 将 `framer` 上的写入端共享给 `Feed`（流式 stdin）与主读取线程，支持 `spawn` 模式。
pub(super) fn pump_streaming(
    framer: &Arc<Mutex<Option<Framer>>>,
    script: Vec<u8>,
    initial_stdin: Vec<u8>,
    keep_stdin: bool,
    input_rx: Option<mpsc::Receiver<Option<Vec<u8>>>>,
    events: &mpsc::Sender<StreamEvent>,
) -> io::Result<i32> {
    // 借出 framer 执行本条命令；因为同一时刻一个 worker 只跑一条命令，
    // 只有 writer 需要与输入线程共享。
    let mut owned = framer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "worker missing"))?;

    owned.write(FRAME_CMD, &script)?;
    for chunk in initial_stdin.chunks(FRAME_CHUNK) {
        owned.write(FRAME_IN, chunk)?;
    }
    if !keep_stdin {
        owned.write(FRAME_END, &[])?;
    }

    let writer = Arc::new(Mutex::new(owned.writer));
    let input_thread = if keep_stdin {
        let writer = Arc::clone(&writer);
        Some(thread::spawn(move || {
            let Some(rx) = input_rx else {
                return;
            };
            while let Ok(Some(bytes)) = rx.recv() {
                for chunk in bytes.chunks(FRAME_CHUNK) {
                    let guard = writer.lock().unwrap_or_else(PoisonError::into_inner);
                    let mut w = guard.lock().unwrap_or_else(PoisonError::into_inner);
                    if write_frame(&mut *w, FRAME_IN, chunk).is_err() {
                        return;
                    }
                }
            }
            let guard = writer.lock().unwrap_or_else(PoisonError::into_inner);
            let mut w = guard.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = write_frame(&mut *w, FRAME_END, &[]);
        }))
    } else {
        None
    };

    let result = loop {
        match read_frame(&mut owned.reader) {
            Ok(Some((FRAME_OUT, data))) => {
                let _ = events.send(StreamEvent::Stdout(data));
            }
            Ok(Some((FRAME_ERR, data))) => {
                let _ = events.send(StreamEvent::Stderr(data));
            }
            Ok(Some((FRAME_EXIT, data))) => {
                let code = std::str::from_utf8(&data)
                    .ok()
                    .and_then(|s| s.trim().parse::<i32>().ok())
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "remote frame: bad exit code")
                    });
                break code;
            }
            Ok(Some((other, _))) => {
                break Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("remote frame: unexpected kind {other}"),
                ));
            }
            Ok(None) => {
                break Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "remote worker exited",
                ));
            }
            Err(err) => break Err(err),
        }
    };

    if let Some(t) = input_thread {
        let _ = t.join();
    }

    if let Ok(code) = result {
        if let Ok(w) = Arc::try_unwrap(writer) {
            owned.writer = w.into_inner().unwrap_or_else(PoisonError::into_inner);
            *framer.lock().unwrap_or_else(PoisonError::into_inner) = Some(owned);
        }
        return Ok(code);
    }
    Err(result.unwrap_err())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[cfg(unix)]
    #[test]
    fn frame_shell_runs_multiple_commands_with_nul_bytes() {
        let mut child = Command::new("sh")
            .args(["-c", FRAME_SHELL])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut framer = Framer::new(child.stdout.take().unwrap(), child.stdin.take().unwrap());

        let mut out1 = Vec::new();
        let mut err1 = Vec::new();
        let code1 = run_round_trip(
            &mut framer,
            b"cat; printf 'err\\n' >&2; exit 3",
            b"a\x00b\nc",
            &mut |d| {
                out1.extend_from_slice(d);
                Ok(())
            },
            &mut |d| {
                err1.extend_from_slice(d);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(code1, 3);
        assert_eq!(out1, b"a\x00b\nc");
        assert_eq!(err1, b"err\n");

        // 同一个 worker 上运行第二条命令，验证状态复用。
        let mut out2 = Vec::new();
        let code2 = run_round_trip(
            &mut framer,
            b"printf 'second'",
            b"",
            &mut |d| {
                out2.extend_from_slice(d);
                Ok(())
            },
            &mut |_| Ok(()),
        )
        .unwrap();
        assert_eq!(code2, 0);
        assert_eq!(out2, b"second");

        drop(framer);
        let _ = child.wait();
    }
}
