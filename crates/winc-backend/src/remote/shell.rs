//! SSH 命令传输层（参考 Mayoi `internal/remote`）：无需在远端部署 `winc-server`，
//! 直接通过系统 `ssh` 在远端执行内置 POSIX shell / PowerShell 脚本完成文件操作与命令执行。
//!
//! - macOS / Linux 客户端：维护一条 `ssh -o ControlMaster=yes -N` 主连接与短路径控制套接字，
//!   各请求通过 `ssh -o ControlMaster=no -T` 经长度前缀启动器复用同一通道。
//! - Windows 客户端：通过常驻 `ssh` 工作池（[`pool::Pool`]）以 `C/I/E/O/R/X` 帧循环并发执行。

#[cfg(any(windows, test))]
mod frame;
mod fs;
#[cfg(any(windows, test))]
mod pool;
mod windows;

use std::collections::HashMap;
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(any(unix, test, feature = "test-support"))]
use std::process::Child;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak, mpsc};
use std::thread;
#[cfg(any(unix, test, feature = "test-support"))]
use std::time::Duration;
use std::time::Instant;

use super::{Abort, ConnectError, Exec, Host, Output, PROBE, Shell, Ssh, check};
use crate::Target;

/// SSH 命令连接在探测阶段识别到的远端主机能力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    /// 远端是否安装了 `git`。
    pub has_git: bool,
    /// 远端是否安装了 `rg`（ripgrep）。
    pub has_rg: bool,
    /// 远端是否安装了 `inotifywait`（Linux 实时目录监视）。
    pub has_inotifywait: bool,
    /// 远端用户主目录在远端主机上的路径。
    pub home: Vec<u8>,
}

/// `start_windows_pool` 的返回值：新工作池，以及稍后回填传输层弱引用的槽位。
#[cfg(windows)]
type WindowsPoolStart = (Arc<pool::Pool>, Arc<Mutex<Option<Weak<ShellTransport>>>>);

/// 探测阶段记录的远端环境详情。
#[derive(Debug, Clone)]
pub(super) struct ShellInfo {
    pub(super) host: Host,
    pub(super) gnu_stat: bool,
    pub(super) stat_nanos: bool,
    pub(super) capabilities: Capabilities,
}

/// POSIX 远端的单次命令启动器：先读脚本字节长度 `n`，再从标准输入读 `n` 字节并 `eval`，
/// 之后剩余的标准输入字节留给脚本本身使用。
const POSIX_LAUNCHER: &str = r#"sh -c 'IFS= read -r n; eval "$(dd bs=1 count=$n 2>/dev/null)"'"#;

/// 每个 POSIX 脚本前的环境变量补丁：保证非登录 shell 也能找到常见工具与稳定的 `LC_ALL=C` 输出。
const POSIX_PREAMBLE: &[u8] = b"PATH=\"$PATH:$HOME/.local/bin:$HOME/bin:/usr/local/bin:/opt/homebrew/bin\"; export PATH\nLC_ALL=C; export LC_ALL\n";

/// 探测远端系统的 POSIX 脚本。
const POSIX_PROBE_SCRIPT: &str = r#"printf '%s\n' "$HOME"
uname -s
if stat -c %s / >/dev/null 2>&1; then
  echo gnu
  stat -c %.9Y / 2>/dev/null
fi
for t in git rg inotifywait; do
  if command -v "$t" >/dev/null 2>&1; then echo "have:$t"; fi
done
"#;

/// 连接 `ControlMaster` 套接字轮询间隔（毫秒）。
#[cfg(unix)]
const SOCKET_POLL: Duration = Duration::from_millis(25);

/// 等待 `ControlMaster` 优雅退出时间（毫秒）。
#[cfg(unix)]
const MASTER_GRACE: Duration = Duration::from_millis(1500);

/// 供 `remote::shared(target)` 复用的 SSH 命令 `ControlMaster` 套接字表。
static SHELL_SOCKETS: Mutex<Option<HashMap<Target, String>>> = Mutex::new(None);

/// 查询 `target` 是否有 SSH 命令模式建立的复用套接字。
pub(super) fn shared_socket(target: &Target) -> Option<String> {
    let sockets = SHELL_SOCKETS.lock().unwrap_or_else(PoisonError::into_inner);
    sockets.as_ref()?.get(target).cloned()
}

#[cfg(unix)]
fn register_socket(target: &Target, socket: &str) {
    let mut sockets = SHELL_SOCKETS.lock().unwrap_or_else(PoisonError::into_inner);
    sockets
        .get_or_insert_with(HashMap::new)
        .insert(target.clone(), socket.to_owned());
}

#[cfg(unix)]
fn unregister_socket(target: &Target, expected: Option<&str>) {
    let mut sockets = SHELL_SOCKETS.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(map) = sockets.as_mut() else {
        return;
    };
    let should_remove = match expected {
        Some(path) => map.get(target).is_some_and(|cur| cur == path),
        None => true,
    };
    if should_remove {
        map.remove(target);
    }
}

/// 生成全局唯一的临时目录序列号，避免同一进程中多次连接的套接字目录冲突。
#[cfg(unix)]
static SOCKET_SEQ: AtomicU64 = AtomicU64::new(0);

/// 底层通道事件（POSIX 子进程读取线程和 Windows `Pool` 共用）。
pub(super) enum StreamEvent {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Exit(i32),
    Error(io::Error),
}

enum Backend {
    #[cfg(unix)]
    Master {
        socket_path: String,
        temp_dir: PathBuf,
        child: Mutex<Option<Child>>,
    },
    #[cfg(windows)]
    Pool { pool: Arc<pool::Pool> },
    #[cfg(any(test, feature = "test-support"))]
    LocalSh,
}

/// SSH 命令传输连接。
pub(super) struct ShellTransport {
    // 只在 unix 上读取（清理 ControlMaster 套接字）；Windows 端按主机参数重新拼接 ssh 命令。
    #[cfg_attr(windows, allow(dead_code))]
    target: Target,
    info: Mutex<ShellInfo>,
    backend: Backend,
    sent: AtomicU64,
    in_flight: AtomicUsize,
    heard: Mutex<Instant>,
    stalled: AtomicBool,
    closed: AtomicBool,
    shutting: AtomicBool,
    on_close: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    on_stall: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl ShellTransport {
    /// 通过系统 `ssh` 以 SSH 命令模式连接到 `target`。
    ///
    /// # Errors
    ///
    /// 登录失败、连接超时、用户中止或远端既不支持 `sh` 也不支持 PowerShell 时返回 [`ConnectError`]。
    pub(super) fn connect(
        target: &Target,
        options: Ssh,
        prepare: &dyn Fn(&mut Command),
        abort: &Abort,
    ) -> Result<Arc<Self>, ConnectError> {
        #[cfg(unix)]
        {
            Self::connect_unix(target, options, prepare, abort)
        }
        #[cfg(windows)]
        {
            Self::connect_windows(target, options, prepare, abort)
        }
    }

    #[cfg(unix)]
    fn connect_unix(
        target: &Target,
        options: Ssh,
        prepare: &dyn Fn(&mut Command),
        abort: &Abort,
    ) -> Result<Arc<Self>, ConnectError> {
        let (temp_dir, socket_path) = create_socket_dir()?;
        let mut cmd = master_ssh_command(target, &socket_path, options);
        prepare(&mut cmd);
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);

        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let stderr_pipe = child.stderr.take();
        let errors = StderrCollector::collect(stderr_pipe);

        // 等待 `ControlMaster` 完成握手并监听套接字。
        loop {
            if abort.is_aborted() {
                abandon_child(&mut child);
                let _ = std::fs::remove_dir_all(&temp_dir);
                return Err(ConnectError::Aborted);
            }
            if PathBuf::from(&socket_path).exists() {
                break;
            }
            if let Some(_status) = child.try_wait()? {
                let reason = errors.wait();
                let _ = std::fs::remove_dir_all(&temp_dir);
                return Err(ConnectError::Failed(reason));
            }
            thread::sleep(SOCKET_POLL);
        }

        let placeholder = ShellInfo {
            host: Host::Unix,
            gnu_stat: false,
            stat_nanos: false,
            capabilities: Capabilities {
                has_git: false,
                has_rg: false,
                has_inotifywait: false,
                home: Vec::new(),
            },
        };
        let transport = Arc::new(Self {
            target: target.clone(),
            info: Mutex::new(placeholder),
            backend: Backend::Master {
                socket_path: socket_path.clone(),
                temp_dir,
                child: Mutex::new(Some(child)),
            },
            sent: AtomicU64::new(0),
            in_flight: AtomicUsize::new(0),
            heard: Mutex::new(Instant::now()),
            stalled: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            shutting: AtomicBool::new(false),
            on_close: Mutex::new(None),
            on_stall: Mutex::new(None),
        });

        register_socket(target, &socket_path);

        // 在后台线程等待 master 退出，避免僵尸进程并触发意外断开回调。
        {
            let weak = Arc::downgrade(&transport);
            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_millis(100));
                    let Some(tr) = weak.upgrade() else {
                        return;
                    };
                    if tr.shutting.load(Ordering::Relaxed) || tr.closed.load(Ordering::Relaxed) {
                        return;
                    }
                    let exited = match &tr.backend {
                        Backend::Master { child, .. } => {
                            let mut guard = child.lock().unwrap_or_else(PoisonError::into_inner);
                            match guard.as_mut() {
                                Some(c) => !matches!(c.try_wait(), Ok(None)),
                                None => true,
                            }
                        }
                        #[cfg(any(test, feature = "test-support"))]
                        Backend::LocalSh => return,
                    };
                    if exited {
                        tr.mark_unexpected_close();
                        return;
                    }
                }
            });
        }

        // 启动停滞监测。
        {
            let weak = Arc::downgrade(&transport);
            thread::spawn(move || Self::watch_stall(weak));
        }

        if let Err(err) = transport.probe(abort) {
            transport.shutdown();
            return Err(err);
        }
        Ok(transport)
    }

    #[cfg(windows)]
    fn connect_windows(
        target: &Target,
        options: Ssh,
        prepare: &dyn Fn(&mut Command),
        abort: &Abort,
    ) -> Result<Arc<Self>, ConnectError> {
        let _ = (options, prepare);
        if abort.is_aborted() {
            return Err(ConnectError::Aborted);
        }
        // 先用 POSIX frameShell 启动 1 个 worker；若远端是 Windows 无 `sh`，回退至 PowerShell 帧服务端。
        let first_err = match Self::start_windows_pool(target, options, prepare, false) {
            Ok((pool, holder)) => {
                let transport = Arc::new(Self {
                    target: target.clone(),
                    info: Mutex::new(ShellInfo {
                        host: Host::Unix,
                        gnu_stat: false,
                        stat_nanos: false,
                        capabilities: Capabilities {
                            has_git: false,
                            has_rg: false,
                            has_inotifywait: false,
                            home: Vec::new(),
                        },
                    }),
                    backend: Backend::Pool { pool },
                    sent: AtomicU64::new(0),
                    in_flight: AtomicUsize::new(0),
                    heard: Mutex::new(Instant::now()),
                    stalled: AtomicBool::new(false),
                    closed: AtomicBool::new(false),
                    shutting: AtomicBool::new(false),
                    on_close: Mutex::new(None),
                    on_stall: Mutex::new(None),
                });
                *holder.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(Arc::downgrade(&transport));
                match transport.probe_posix_only(abort) {
                    Ok(info) => {
                        *transport
                            .info
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = info;
                        transport.expand_pool();
                        let weak = Arc::downgrade(&transport);
                        thread::spawn(move || Self::watch_stall(weak));
                        return Ok(transport);
                    }
                    Err(err) => {
                        transport.shutdown();
                        if abort.is_aborted() {
                            return Err(ConnectError::Aborted);
                        }
                        err
                    }
                }
            }
            Err(err) => return Err(ConnectError::Failed(err.to_string())),
        };

        // 若首个 worker 因无 `sh` 失败，尝试 Windows PowerShell 帧服务端。
        let (pool, holder) = Self::start_windows_pool(target, options, prepare, true)
            .map_err(|e| ConnectError::Failed(format!("{first_err}; {e}")))?;
        let transport = Arc::new(Self {
            target: target.clone(),
            info: Mutex::new(ShellInfo {
                host: Host::Windows(Shell::PowerShell),
                gnu_stat: false,
                stat_nanos: false,
                capabilities: Capabilities {
                    has_git: false,
                    has_rg: false,
                    has_inotifywait: false,
                    home: Vec::new(),
                },
            }),
            backend: Backend::Pool { pool },
            sent: AtomicU64::new(0),
            in_flight: AtomicUsize::new(0),
            heard: Mutex::new(Instant::now()),
            stalled: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            shutting: AtomicBool::new(false),
            on_close: Mutex::new(None),
            on_stall: Mutex::new(None),
        });
        *holder.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::downgrade(&transport));
        if let Err(err) = transport.probe_windows_only(abort) {
            transport.shutdown();
            if abort.is_aborted() {
                return Err(ConnectError::Aborted);
            }
            return Err(ConnectError::Failed(err));
        }
        transport.expand_pool();
        let weak = Arc::downgrade(&transport);
        thread::spawn(move || Self::watch_stall(weak));
        Ok(transport)
    }

    /// 让工作池补齐到并发上限（Windows 客户端的 SSH 帧池）。
    #[cfg(windows)]
    fn expand_pool(&self) {
        match &self.backend {
            Backend::Pool { pool } => pool.expand(),
            #[cfg(any(test, feature = "test-support"))]
            Backend::LocalSh => {}
        }
    }

    #[cfg(windows)]
    fn start_windows_pool(
        target: &Target,
        options: Ssh,
        prepare: &dyn Fn(&mut Command),
        windows_remote: bool,
    ) -> io::Result<WindowsPoolStart> {
        let holder: Arc<Mutex<Option<Weak<Self>>>> = Arc::new(Mutex::new(None));
        let holder_lost = Arc::clone(&holder);
        let target_owned = target.clone();
        // 仅在首个交互 worker 上捕获环境变量/程序配置（由 `prepare` 设置）。
        let mut probe_cmd = Command::new("ssh");
        prepare(&mut probe_cmd);
        let extra_envs: Vec<(std::ffi::OsString, Option<std::ffi::OsString>)> = probe_cmd
            .get_envs()
            .map(|(k, v)| (k.to_os_string(), v.map(std::ffi::OsStr::to_os_string)))
            .collect();

        let open: pool::OpenWorker = Arc::new(move |interactive: bool| {
            let mut cmd = Command::new("ssh");
            super::hide_console(&mut cmd);
            cmd.args([
                "-T",
                "-o",
                "RemoteCommand=none",
                "-o",
                "LogLevel=ERROR",
                "-o",
                "ServerAliveInterval=10",
                "-o",
                "ServerAliveCountMax=3",
            ]);
            if !interactive || options.batch {
                cmd.args(["-o", "BatchMode=yes"]);
            }
            if options.connect_timeout {
                cmd.args(["-o", "ConnectTimeout=15"]);
            }
            if let Some(key) = super::identity(&target_owned) {
                cmd.arg("-i").arg(key);
            }
            if let Some(port) = target_owned.port() {
                cmd.arg("-p").arg(port.to_string());
            }
            cmd.arg(&*target_owned.host()).arg("--");
            if windows_remote {
                cmd.arg(windows::ps_launcher());
            } else {
                cmd.arg(format!(
                    "sh -c {}",
                    super::quote(frame::FRAME_SHELL).to_string_lossy()
                ));
            }
            if interactive {
                for (k, v) in &extra_envs {
                    match v {
                        Some(v) => {
                            cmd.env(k, v);
                        }
                        None => {
                            cmd.env_remove(k);
                        }
                    }
                }
            }
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let mut writer = child
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("no stdin"))?;
            let reader = child
                .stdout
                .take()
                .ok_or_else(|| io::Error::other("no stdout"))?;
            if windows_remote {
                let server = windows::ps_frame_server_script();
                let hdr = format!("{}\n", server.len());
                writer.write_all(hdr.as_bytes())?;
                writer.write_all(server.as_bytes())?;
                writer.flush()?;
            }
            let child = Arc::new(Mutex::new(Some(child)));
            let child_kill = Arc::clone(&child);
            Ok(pool::WorkerPipe {
                reader: Box::new(reader),
                writer: Box::new(writer),
                kill: Arc::new(move || {
                    if let Some(mut c) = child_kill
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take()
                    {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                }),
            })
        });

        let pool = pool::Pool::start_one(open, move || {
            if let Some(weak) = holder_lost
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .and_then(Weak::upgrade)
            {
                weak.mark_unexpected_close();
            }
        })?;
        Ok((pool, holder))
    }

    /// 供单元测试使用的本机 `sh` 模拟 SSH 命令连接，不启动真实 `ssh`。
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn local_sh() -> Arc<Self> {
        let home = std::env::var_os("HOME")
            .map(|h| h.into_encoded_bytes())
            .unwrap_or_else(|| b"/tmp".to_vec());
        let transport = Arc::new(Self {
            target: Target::new("local-sh-test").unwrap(),
            info: Mutex::new(ShellInfo {
                host: Host::Unix,
                gnu_stat: false,
                stat_nanos: false,
                capabilities: Capabilities {
                    has_git: false,
                    has_rg: false,
                    has_inotifywait: false,
                    home,
                },
            }),
            backend: Backend::LocalSh,
            sent: AtomicU64::new(0),
            in_flight: AtomicUsize::new(0),
            heard: Mutex::new(Instant::now()),
            stalled: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            shutting: AtomicBool::new(false),
            on_close: Mutex::new(None),
            on_stall: Mutex::new(None),
        });
        let _ = transport.probe(&Abort::default());
        transport
    }

    fn watch_stall(weak: Weak<Self>) {
        let mut probed = None;
        loop {
            thread::sleep(PROBE);
            let Some(tr) = weak.upgrade() else {
                return;
            };
            if tr.closed.load(Ordering::Relaxed) {
                return;
            }
            if tr.in_flight.load(Ordering::Relaxed) == 0 {
                probed = None;
                continue;
            }
            let now = Instant::now();
            let heard = *tr.heard.lock().unwrap_or_else(PoisonError::into_inner);
            let (stalled, _probe) = check(heard, &mut probed, now);
            if stalled {
                tr.set_stalled(true);
            }
        }
    }

    fn set_stalled(&self, stalled: bool) {
        if self.stalled.swap(stalled, Ordering::Relaxed) == stalled {
            return;
        }
        let hook = self.on_stall.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(hook) = hook.as_ref() {
            hook();
        }
    }

    fn mark_heard(&self) {
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
        self.set_stalled(false);
    }

    fn mark_unexpected_close(&self) {
        if self.shutting.load(Ordering::Relaxed) {
            return;
        }
        self.closed.store(true, Ordering::Relaxed);
        self.cleanup_socket();
        let hook = self
            .on_close
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(hook) = hook {
            hook();
        }
    }

    fn cleanup_socket(&self) {
        #[cfg(unix)]
        match &self.backend {
            Backend::Master {
                socket_path,
                temp_dir,
                ..
            } => {
                unregister_socket(&self.target, Some(socket_path));
                let _ = std::fs::remove_dir_all(temp_dir);
            }
            #[cfg(any(test, feature = "test-support"))]
            Backend::LocalSh => {}
        }
    }

    /// 探测远端系统与能力（优先 POSIX `sh`，无 `sh` 时回退探测 Windows PowerShell）。
    #[cfg(any(unix, test, feature = "test-support"))]
    fn probe(&self, abort: &Abort) -> Result<(), ConnectError> {
        match self.probe_posix_only(abort) {
            Ok(info) => {
                *self.info.lock().unwrap_or_else(PoisonError::into_inner) = info;
                Ok(())
            }
            Err(posix_err) => {
                if abort.is_aborted() {
                    return Err(ConnectError::Aborted);
                }
                match self.probe_windows_only(abort) {
                    Ok(info) => {
                        *self.info.lock().unwrap_or_else(PoisonError::into_inner) = info;
                        Ok(())
                    }
                    Err(win_err) => Err(ConnectError::Failed(format!("{posix_err}; {win_err}"))),
                }
            }
        }
    }

    fn probe_posix_only(&self, abort: &Abort) -> Result<ShellInfo, String> {
        let full = build_posix_script(POSIX_PROBE_SCRIPT.as_bytes(), &[], &[])
            .map_err(|e| e.to_string())?;
        let out = self
            .run_raw(POSIX_LAUNCHER, &full, &[], &|| abort.is_aborted())
            .map_err(|e| e.to_string())?;
        if out.code != Some(0) {
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(if msg.is_empty() {
                "posix probe failed".to_owned()
            } else {
                msg
            });
        }
        parse_probe(&out.stdout, false)
    }

    fn probe_windows_only(&self, abort: &Abort) -> Result<ShellInfo, String> {
        let full = windows::ps_script(windows::PS_PROBE, &[]);
        let out = self
            .run_raw(&windows::ps_launcher(), full.as_bytes(), &[], &|| {
                abort.is_aborted()
            })
            .map_err(|e| e.to_string())?;
        if out.code != Some(0) {
            let msg = windows::strip_clixml(&String::from_utf8_lossy(&out.stderr));
            return Err(if msg.is_empty() {
                "powershell probe failed".to_owned()
            } else {
                msg
            });
        }
        parse_probe(&out.stdout, true)
    }

    pub(super) fn host(&self) -> Host {
        self.info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .host
    }

    pub(super) fn capabilities(&self) -> Capabilities {
        self.info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .capabilities
            .clone()
    }

    pub(super) fn stat_flags(&self) -> (bool, bool) {
        let info = self.info.lock().unwrap_or_else(PoisonError::into_inner);
        (info.gnu_stat, info.stat_nanos)
    }

    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    pub(super) fn is_stalled(&self) -> bool {
        !self.is_closed() && self.stalled.load(Ordering::Relaxed)
    }

    pub(super) fn sent(&self) -> u64 {
        self.sent.load(Ordering::Relaxed)
    }

    pub(super) fn on_close(&self, hook: impl FnOnce() + Send + 'static) {
        *self.on_close.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hook));
    }

    pub(super) fn on_stall(&self, hook: impl Fn() + Send + 'static) {
        *self.on_stall.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hook));
    }

    pub(super) fn shutdown(&self) {
        self.shutting.store(true, Ordering::Relaxed);
        self.closed.store(true, Ordering::Relaxed);
        self.cleanup_socket();
        match &self.backend {
            #[cfg(unix)]
            Backend::Master { child, .. } => {
                if let Some(mut c) = child.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    let _ = super::terminate(&c);
                    let deadline = Instant::now() + MASTER_GRACE;
                    while Instant::now() < deadline {
                        if !matches!(c.try_wait(), Ok(None)) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                    abandon_child(&mut c);
                }
            }
            #[cfg(windows)]
            Backend::Pool { pool } => {
                pool.stop();
            }
            #[cfg(any(test, feature = "test-support"))]
            Backend::LocalSh => {}
        }
    }

    /// 构造远端执行命令（不考虑 `Host::Windows` 的 PowerShell 还是 POSIX sh，按当前主机分发）。
    pub(super) fn run_script(
        &self,
        posix_script: &[u8],
        ps_script_body: &str,
        args: &[&[u8]],
        stdin: &[u8],
        cancel: &dyn Fn() -> bool,
    ) -> io::Result<Output> {
        let host = self.host();
        if matches!(host, Host::Windows(Shell::Cmd | Shell::PowerShell)) {
            let full = windows::ps_script(ps_script_body, args);
            let mut out = self.run_raw(&windows::ps_launcher(), full.as_bytes(), stdin, cancel)?;
            out.stderr = windows::strip_clixml(&String::from_utf8_lossy(&out.stderr)).into_bytes();
            Ok(out)
        } else {
            let full = build_posix_script(posix_script, args, &[])?;
            self.run_raw(POSIX_LAUNCHER, &full, stdin, cancel)
        }
    }

    /// 运行内部 `Exec`（用于 `remote::exec`）。
    pub(super) fn exec_command(
        &self,
        exec: &Exec,
        cancel: &dyn Fn() -> bool,
    ) -> io::Result<Output> {
        let (launcher, full, stdin) = self.prepare_exec(exec)?;
        let out = self.run_raw(&launcher, &full, &stdin, cancel)?;
        if let Some(limit) = exec.limit
            && out.stdout.len() + out.stderr.len() > limit
        {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        Ok(out)
    }

    /// 启动流式 `Exec`（用于 `remote::spawn`）。
    pub(super) fn spawn_command(self: &Arc<Self>, exec: &Exec) -> io::Result<ShellRunning> {
        let (launcher, full, initial_stdin) = self.prepare_exec(exec)?;
        self.spawn_raw(&launcher, &full, initial_stdin, exec.open, exec.limit)
    }

    fn prepare_exec(&self, exec: &Exec) -> io::Result<(String, Vec<u8>, Vec<u8>)> {
        let host = self.host();
        if matches!(host, Host::Windows(Shell::Cmd | Shell::PowerShell)) {
            let cmdline = windows::win_cmdline(&exec.args);
            let mut ps_args: Vec<Vec<u8>> =
                vec![exec.cwd.clone(), exec.program.clone(), cmdline.into_bytes()];
            for (k, v) in &exec.envs {
                let mut kv = Vec::with_capacity(k.len() + 1 + v.len());
                kv.extend_from_slice(k);
                kv.push(b'=');
                kv.extend_from_slice(v);
                ps_args.push(kv);
            }
            let refs: Vec<&[u8]> = ps_args.iter().map(Vec::as_slice).collect();
            let full = windows::ps_script(windows::PS_EXEC, &refs);
            Ok((
                windows::ps_launcher(),
                full.into_bytes(),
                exec.stdin.clone(),
            ))
        } else {
            // `$1` 为工作目录，`$2` 为程序名，其余为参数。
            let mut args: Vec<&[u8]> = Vec::with_capacity(2 + exec.args.len());
            args.push(if exec.cwd.is_empty() { b"." } else { &exec.cwd });
            args.push(&exec.program);
            for arg in &exec.args {
                args.push(arg);
            }
            let envs: Vec<(&[u8], &[u8])> = exec
                .envs
                .iter()
                .map(|(k, v)| (k.as_slice(), v.as_slice()))
                .collect();
            let script = concat!(
                "d=$1; p=$2; shift 2\n",
                "if [ -n \"$d\" ] && [ \"$d\" != \".\" ]; then cd -- \"$d\" || exit 1; fi\n",
                "exec -- \"$p\" \"$@\"\n",
            );
            let full = build_posix_script(script.as_bytes(), &args, &envs)?;
            Ok((POSIX_LAUNCHER.to_owned(), full, exec.stdin.clone()))
        }
    }

    /// 在底层通道上同步执行一条打包好的脚本。
    fn run_raw(
        &self,
        launcher: &str,
        script: &[u8],
        stdin: &[u8],
        cancel: &dyn Fn() -> bool,
    ) -> io::Result<Output> {
        if self.is_closed() {
            return Err(super::unavailable(super::Unavailable::Lost));
        }
        if self.in_flight.fetch_add(1, Ordering::Relaxed) == 0 {
            self.mark_heard();
        }
        self.sent.fetch_add(1, Ordering::Relaxed);
        let result = self.run_raw_inner(launcher, script, stdin, cancel);
        self.in_flight.fetch_sub(1, Ordering::Relaxed);
        if result.is_ok() {
            self.mark_heard();
        }
        result
    }

    fn run_raw_inner(
        &self,
        launcher: &str,
        script: &[u8],
        stdin: &[u8],
        cancel: &dyn Fn() -> bool,
    ) -> io::Result<Output> {
        let running = self.spawn_raw_inner(launcher, script, stdin.to_vec(), false, None)?;
        let mut output = Output::default();
        let stopper = running.stopper();
        let mut asked = false;
        loop {
            match running.events.recv_timeout(super::CANCEL_POLL) {
                Ok(StreamEvent::Stdout(data)) => {
                    self.mark_heard();
                    output.stdout.extend_from_slice(&data);
                }
                Ok(StreamEvent::Stderr(data)) => {
                    self.mark_heard();
                    output.stderr.extend_from_slice(&data);
                }
                Ok(StreamEvent::Exit(code)) => {
                    self.mark_heard();
                    if running.cancelled.load(Ordering::Relaxed) {
                        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                    }
                    output.code = Some(code);
                    return Ok(output);
                }
                Ok(StreamEvent::Error(err)) => {
                    if running.cancelled.load(Ordering::Relaxed) {
                        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                    }
                    return Err(err);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if !asked && cancel() {
                        asked = true;
                        stopper.stop();
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if running.cancelled.load(Ordering::Relaxed) {
                        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                    }
                    return Err(super::unavailable(super::Unavailable::Lost));
                }
            }
        }
    }

    fn spawn_raw(
        &self,
        launcher: &str,
        script: &[u8],
        initial_stdin: Vec<u8>,
        keep_stdin: bool,
        limit: Option<usize>,
    ) -> io::Result<ShellRunning> {
        if self.is_closed() {
            return Err(super::unavailable(super::Unavailable::Lost));
        }
        self.sent.fetch_add(1, Ordering::Relaxed);
        self.mark_heard();
        self.spawn_raw_inner(launcher, script, initial_stdin, keep_stdin, limit)
    }

    fn spawn_raw_inner(
        &self,
        launcher: &str,
        script: &[u8],
        initial_stdin: Vec<u8>,
        keep_stdin: bool,
        limit: Option<usize>,
    ) -> io::Result<ShellRunning> {
        match &self.backend {
            #[cfg(unix)]
            Backend::Master { socket_path, .. } => {
                let mut cmd = Command::new("ssh");
                cmd.args([
                    "-T",
                    "-o",
                    "RemoteCommand=none",
                    "-o",
                    "ControlMaster=no",
                    "-o",
                    "ClearAllForwardings=yes",
                    "-o",
                    "LogLevel=ERROR",
                    "-o",
                    "BatchMode=yes",
                ]);
                cmd.arg("-o").arg(format!("ControlPath={socket_path}"));
                if let Some(key) = super::identity(&self.target) {
                    cmd.arg("-i").arg(key);
                }
                if let Some(port) = self.target.port() {
                    cmd.arg("-p").arg(port.to_string());
                }
                cmd.arg(&*self.target.host()).arg("--").arg(launcher);
                spawn_child_process(cmd, script, initial_stdin, keep_stdin, limit)
            }
            #[cfg(windows)]
            Backend::Pool { pool } => {
                let _ = launcher;
                let (input_tx, input_rx) = if keep_stdin {
                    let (tx, rx) = mpsc::channel();
                    (Some(tx), Some(rx))
                } else {
                    (None, None)
                };
                let (events, pool_cancel) =
                    pool.submit(script.to_vec(), initial_stdin, keep_stdin, input_rx)?;
                let cancelled = Arc::new(AtomicBool::new(false));
                let cancelled_stop = Arc::clone(&cancelled);
                let stop: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                    cancelled_stop.store(true, Ordering::Relaxed);
                    pool_cancel.cancel();
                });
                Ok(ShellRunning {
                    events,
                    stdout: (Vec::new(), 0),
                    stderr: Vec::new(),
                    errors: None,
                    received: 0,
                    limit,
                    code: None,
                    deadline: None,
                    input_tx,
                    cancelled,
                    stop,
                })
            }
            #[cfg(any(test, feature = "test-support"))]
            Backend::LocalSh => {
                let mut cmd = Command::new("sh");
                cmd.args(["-c", launcher]);
                spawn_child_process(cmd, script, initial_stdin, keep_stdin, limit)
            }
        }
    }
}

#[cfg(any(unix, test, feature = "test-support"))]
fn spawn_child_process(
    mut cmd: Command,
    script: &[u8],
    initial_stdin: Vec<u8>,
    keep_stdin: bool,
    limit: Option<usize>,
) -> io::Result<ShellRunning> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut child_stdin = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("missing stdin"))?;
    let child_stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing stdout"))?;
    let child_stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("missing stderr"))?;

    let (events_tx, events_rx) = mpsc::channel();
    let (input_tx, input_rx) = if keep_stdin {
        let (tx, rx) = mpsc::channel::<Option<Vec<u8>>>();
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };

    let header = format!("{}\n", script.len()).into_bytes();
    let script_owned = script.to_vec();
    thread::spawn(move || {
        let ok = child_stdin
            .write_all(&header)
            .and_then(|()| child_stdin.write_all(&script_owned))
            .and_then(|()| child_stdin.write_all(&initial_stdin))
            .and_then(|()| child_stdin.flush())
            .is_ok();
        if !ok {
            return;
        }
        if let Some(rx) = input_rx {
            while let Ok(Some(bytes)) = rx.recv() {
                if child_stdin
                    .write_all(&bytes)
                    .and_then(|()| child_stdin.flush())
                    .is_err()
                {
                    return;
                }
            }
        }
    });

    let child = Arc::new(Mutex::new(Some(child)));
    let cancelled = Arc::new(AtomicBool::new(false));

    let out_tx = events_tx.clone();
    let out_thread = thread::spawn(move || pump_pipe(child_stdout, true, out_tx));
    let err_tx = events_tx.clone();
    let err_thread = thread::spawn(move || pump_pipe(child_stderr, false, err_tx));

    let waiter_child = Arc::clone(&child);
    let waiter_cancel = Arc::clone(&cancelled);
    thread::spawn(move || {
        let status = loop {
            let exited = {
                let mut guard = waiter_child.lock().unwrap_or_else(PoisonError::into_inner);
                let Some(c) = guard.as_mut() else {
                    break None;
                };
                match c.try_wait() {
                    Ok(Some(status)) => {
                        *guard = None;
                        Some(Ok(status))
                    }
                    Ok(None) => None,
                    Err(e) => {
                        *guard = None;
                        Some(Err(e))
                    }
                }
            };
            if let Some(res) = exited {
                break Some(res);
            }
            thread::sleep(Duration::from_millis(5));
        };
        let _ = out_thread.join();
        let _ = err_thread.join();
        match status {
            Some(Ok(st)) => {
                if waiter_cancel.load(Ordering::Relaxed) {
                    let _ = events_tx.send(StreamEvent::Exit(1));
                } else if let Some(code) = st.code() {
                    let _ = events_tx.send(StreamEvent::Exit(code));
                } else {
                    let _ = events_tx.send(StreamEvent::Exit(1));
                }
            }
            Some(Err(err)) => {
                let _ = events_tx.send(StreamEvent::Error(err));
            }
            None => {
                let _ = events_tx.send(StreamEvent::Exit(1));
            }
        }
    });

    let stop_child = Arc::clone(&child);
    let stop_cancel = Arc::clone(&cancelled);
    let stop: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        stop_cancel.store(true, Ordering::Relaxed);
        if let Some(mut c) = stop_child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            abandon_child(&mut c);
        }
    });

    Ok(ShellRunning {
        events: events_rx,
        stdout: (Vec::new(), 0),
        stderr: Vec::new(),
        errors: None,
        received: 0,
        limit,
        code: None,
        deadline: None,
        input_tx,
        cancelled,
        stop,
    })
}

#[cfg(any(unix, test, feature = "test-support"))]
fn pump_pipe(mut pipe: impl Read, is_stdout: bool, tx: mpsc::Sender<StreamEvent>) {
    let mut buf = vec![0u8; 32 << 10];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                let data = buf[..n].to_vec();
                let ev = if is_stdout {
                    StreamEvent::Stdout(data)
                } else {
                    StreamEvent::Stderr(data)
                };
                if tx.send(ev).is_err() {
                    return;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        }
    }
}

type ErrorSink = Box<dyn FnMut(&[u8]) + Send>;

/// SSH 命令模式下运行中的远端命令流（用于 [`super::Running`] 的 `Shell` 分支）。
pub(super) struct ShellRunning {
    events: mpsc::Receiver<StreamEvent>,
    stdout: (Vec<u8>, usize),
    stderr: Vec<u8>,
    errors: Option<ErrorSink>,
    received: usize,
    limit: Option<usize>,
    code: Option<Option<i32>>,
    deadline: Option<Instant>,
    input_tx: Option<mpsc::Sender<Option<Vec<u8>>>>,
    cancelled: Arc<AtomicBool>,
    stop: Arc<dyn Fn() + Send + Sync>,
}

impl ShellRunning {
    pub(super) fn read_until(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }

    pub(super) fn code(&self) -> Option<Option<i32>> {
        self.code
    }

    pub(super) fn stderr(&self) -> &[u8] {
        &self.stderr
    }

    pub(super) fn forward_stderr(&mut self, sink: impl FnMut(&[u8]) + Send + 'static) {
        self.errors = Some(Box::new(sink));
    }

    pub(super) fn input(&self) -> ShellFeed {
        ShellFeed {
            tx: self.input_tx.clone(),
            closed: false,
        }
    }

    pub(super) fn stopper(&self) -> ShellStopper {
        ShellStopper {
            stop: Arc::clone(&self.stop),
        }
    }
}

impl Read for ShellRunning {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let (data, taken) = &mut self.stdout;
            if *taken < data.len() {
                let count = buf.len().min(data.len() - *taken);
                buf[..count].copy_from_slice(&data[*taken..*taken + count]);
                *taken += count;
                if *taken == data.len() {
                    data.clear();
                    *taken = 0;
                }
                return Ok(count);
            }
            if self.code.is_some() || buf.is_empty() {
                return Ok(0);
            }
            let event = match self.deadline {
                None => self
                    .events
                    .recv()
                    .map_err(|_| super::unavailable(super::Unavailable::Lost))?,
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    match self.events.recv_timeout(left) {
                        Ok(ev) => ev,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            return Err(io::ErrorKind::TimedOut.into());
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            return Err(super::unavailable(super::Unavailable::Lost));
                        }
                    }
                }
            };
            match event {
                StreamEvent::Stdout(chunk) => {
                    self.received += chunk.len();
                    if self.limit.is_some_and(|limit| self.received > limit) {
                        (self.stop)();
                        return Err(io::ErrorKind::FileTooLarge.into());
                    }
                    self.stdout.0.extend_from_slice(&chunk);
                }
                StreamEvent::Stderr(chunk) => {
                    self.received += chunk.len();
                    if self.limit.is_some_and(|limit| self.received > limit) {
                        (self.stop)();
                        return Err(io::ErrorKind::FileTooLarge.into());
                    }
                    match &mut self.errors {
                        Some(sink) => sink(&chunk),
                        None => self.stderr.extend_from_slice(&chunk),
                    }
                }
                StreamEvent::Exit(code) => {
                    self.code = Some(if self.cancelled.load(Ordering::Relaxed) {
                        None
                    } else {
                        Some(code)
                    });
                }
                StreamEvent::Error(err) => {
                    if self.cancelled.load(Ordering::Relaxed) {
                        self.code = Some(None);
                    } else {
                        return Err(err);
                    }
                }
            }
        }
    }
}

impl Drop for ShellRunning {
    fn drop(&mut self) {
        if self.code.is_none() {
            (self.stop)();
        }
    }
}

/// SSH 命令模式下写入运行中命令的标准输入。
pub(super) struct ShellFeed {
    tx: Option<mpsc::Sender<Option<Vec<u8>>>>,
    closed: bool,
}

impl ShellFeed {
    pub(super) fn close(&mut self) {
        if !std::mem::replace(&mut self.closed, true)
            && let Some(tx) = self.tx.take()
        {
            let _ = tx.send(None);
        }
    }
}

impl Write for ShellFeed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let Some(tx) = &self.tx else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        tx.send(Some(buf.to_vec()))
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for ShellFeed {
    fn drop(&mut self) {
        self.close();
    }
}

/// SSH 命令模式下从其他线程终止正在运行的命令。
#[derive(Clone)]
pub(super) struct ShellStopper {
    stop: Arc<dyn Fn() + Send + Sync>,
}

impl ShellStopper {
    pub(super) fn stop(&self) {
        (self.stop)();
    }
}

/// 按 POSIX shell 单引号规则把原始字节流包装进命令脚本（保留非 UTF-8 文件名）。
fn push_posix_word(out: &mut Vec<u8>, bytes: &[u8]) -> io::Result<()> {
    if bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "argument contains NUL byte",
        ));
    }
    out.push(b'\'');
    for &b in bytes {
        if b == b'\'' {
            out.extend_from_slice(br"'\''");
        } else {
            out.push(b);
        }
    }
    out.push(b'\'');
    Ok(())
}

/// 组装完整的 POSIX 脚本字节：`set -- ...` + `export ...` + `POSIX_PREAMBLE` + `script`。
pub(super) fn build_posix_script(
    script: &[u8],
    args: &[&[u8]],
    envs: &[(&[u8], &[u8])],
) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(256 + script.len());
    out.extend_from_slice(b"set --");
    for arg in args {
        out.push(b' ');
        push_posix_word(&mut out, arg)?;
    }
    out.push(b'\n');
    out.extend_from_slice(POSIX_PREAMBLE);
    for (name, value) in envs {
        if name.is_empty()
            || name.contains(&b'=')
            || name.contains(&0)
            || value.contains(&0)
            || !name.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid environment variable name or value",
            ));
        }
        out.extend_from_slice(name);
        out.push(b'=');
        push_posix_word(&mut out, value)?;
        out.extend_from_slice(b"; export ");
        out.extend_from_slice(name);
        out.push(b'\n');
    }
    out.extend_from_slice(script);
    Ok(out)
}

fn parse_probe(out: &[u8], windows: bool) -> Result<ShellInfo, String> {
    let text = String::from_utf8_lossy(out);
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    if lines.len() < 2 {
        return Err("the host did not answer probe as expected".to_owned());
    }
    let home = lines[0].as_bytes().to_vec();
    let os_line = lines[1];
    let host = if windows {
        Host::Windows(Shell::PowerShell)
    } else if os_line.starts_with("MINGW")
        || os_line.starts_with("MSYS")
        || os_line.starts_with("CYGWIN")
    {
        Host::Windows(Shell::Posix)
    } else {
        Host::Unix
    };
    let mut gnu_stat = false;
    let mut stat_nanos = false;
    let mut has_git = false;
    let mut has_rg = false;
    let mut has_inotifywait = false;

    let mut i = 2;
    while i < lines.len() {
        match lines[i] {
            "gnu" => {
                gnu_stat = true;
                if i + 1 < lines.len() && !lines[i + 1].starts_with("have:") {
                    let t = lines[i + 1];
                    stat_nanos = t.contains('.') && !t.contains('Y');
                    i += 1;
                }
            }
            "have:git" => has_git = true,
            "have:rg" => has_rg = true,
            "have:inotifywait" => has_inotifywait = true,
            _ => {}
        }
        i += 1;
    }

    Ok(ShellInfo {
        host,
        gnu_stat,
        stat_nanos,
        capabilities: Capabilities {
            has_git,
            has_rg,
            has_inotifywait,
            home,
        },
    })
}

#[cfg(unix)]
fn create_socket_dir() -> io::Result<(PathBuf, String)> {
    let seq = SOCKET_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let base = {
        let sys_tmp = std::env::temp_dir();
        let candidate = sys_tmp.join(format!("winc-ssh-{pid}-{seq}"));
        // macOS 的 Unix 域套接字 `sun_path` 上限 104 字节，过长时回退到 `/tmp`。
        if candidate.join("s").as_os_str().len() < 96 {
            sys_tmp
        } else {
            PathBuf::from("/tmp")
        }
    };
    let dir = base.join(format!("winc-ssh-{pid}-{seq}"));
    let mut builder = std::fs::DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    let sock = dir.join("s");
    Ok((dir, sock.to_string_lossy().into_owned()))
}

#[cfg(unix)]
fn master_ssh_command(target: &Target, socket_path: &str, options: Ssh) -> Command {
    let mut command = Command::new("ssh");
    super::hide_console(&mut command);
    command.args([
        "-N",
        "-o",
        "RemoteCommand=none",
        "-o",
        "ControlMaster=yes",
        "-o",
        "ControlPersist=no",
        "-o",
    ]);
    command.arg(format!("ControlPath={socket_path}"));
    if options.batch {
        command.args(["-o", "BatchMode=yes"]);
    }
    if options.keep_alive {
        command.args(["-o", super::KEEP_ALIVE]);
    }
    if options.connect_timeout {
        command.args(["-o", super::CONNECT_TIMEOUT]);
    }
    if let Some(key) = super::identity(target) {
        command.arg("-i").arg(key);
    }
    if let Some(port) = target.port() {
        command.arg("-p").arg(port.to_string());
    }
    command.arg(&*target.host());
    command
}

#[cfg(any(unix, test, feature = "test-support"))]
fn abandon_child(child: &mut Child) {
    #[cfg(unix)]
    super::deploy::kill_group(child);
    let _ = child.kill();
    let _ = child.wait();
}

/// 收集子进程 stderr 的末尾字节用于登录失败报错，连接建立后持续消费避免写满阻塞。
#[cfg(unix)]
struct StderrCollector {
    text: Arc<Mutex<Vec<u8>>>,
    reader: Option<thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl StderrCollector {
    fn collect(stderr: Option<std::process::ChildStderr>) -> Self {
        let text = Arc::new(Mutex::new(Vec::new()));
        let reader = stderr.map(|mut errors| {
            let text = Arc::clone(&text);
            thread::spawn(move || {
                let mut chunk = [0u8; 1024];
                while let Ok(read @ 1..) = errors.read(&mut chunk) {
                    let mut text = text.lock().unwrap_or_else(PoisonError::into_inner);
                    text.extend_from_slice(&chunk[..read]);
                    let excess = text.len().saturating_sub(4 << 10);
                    text.drain(..excess);
                }
            })
        });
        Self { text, reader }
    }

    fn wait(self) -> String {
        if let Some(reader) = self.reader {
            let deadline = Instant::now() + Duration::from_millis(500);
            while !reader.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
        }
        let text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&text).trim().to_owned()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn shell_exec_and_spawn_support_streaming_stdin_and_stopper() {
        let target = Target::new("shell-exec-test").unwrap();
        super::super::register(target.clone(), super::super::Connection::local_shell());
        let dir = crate::virtual_path(&target, b"/tmp");

        let out = super::super::exec(
            &dir,
            &Exec::new("sh")
                .arg("-c")
                .arg("printf '%s:%s' \"$PWD\" \"$FOO\"")
                .env("FOO", "bar"),
            &|| false,
        )
        .unwrap();
        assert_eq!(out.code, Some(0));
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.ends_with(":bar"), "stdout={stdout}");

        // spawn with keep_stdin + Feed + read
        let mut running =
            super::super::spawn(&dir, &Exec::new("sh").arg("-c").arg("cat").keep_stdin()).unwrap();
        let mut feed = running.input();
        feed.write_all(b"ping\n").unwrap();
        feed.close();
        let mut got = String::new();
        running.read_to_string(&mut got).unwrap();
        assert_eq!(got, "ping\n");
        assert_eq!(running.code(), Some(Some(0)));

        // stopper cancels sleeping process
        let mut sleeper =
            super::super::spawn(&dir, &Exec::new("sh").arg("-c").arg("sleep 10")).unwrap();
        let stopper = sleeper.stopper();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            stopper.stop();
        });
        let mut buf = Vec::new();
        sleeper.read_to_end(&mut buf).unwrap();
        assert_eq!(sleeper.code(), Some(None));

        super::super::disconnect(&target);
    }
}
