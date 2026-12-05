//! 端口转发：把远端主机上本机回环地址的一个端口转发到本机，供浏览器打开远端终端里启动的开发
//! 服务器。
//!
//! 先经连接在远端查出有程序监听的回环地址。连接以可复用的方式建立时（见 `Ssh::share`），转发
//! 挂在这条连接上（`ssh -O forward`），不再登录，连接结束时随之消失；否则另起一个只转发端口的
//! `ssh -N`，断开连接时结束它。本机一侧只监听回环地址，其他机器连不上。

use std::io::{self, Read};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::{Exec, Ssh, Unavailable, is_connected, shared, ssh_options, unavailable};
use crate::Target;

/// 等待转发就绪的最长时间（30 秒）：另起 `ssh` 时含连接和登录，不复用连接时可能要等用户的
/// 密钥代理确认。
const READY: Duration = Duration::from_secs(30);

/// 检查转发是否就绪的间隔（毫秒）。
const POLL: Duration = Duration::from_millis(50);

/// 在远端查询监听的地址等待的最长时间（10 秒）：每个地址最多 3 秒，另加一次往返。
const LISTENING: Duration = Duration::from_secs(10);

/// 服务进程的 `listening` 查询在各地址上都没有程序监听时的退出码。
const NOT_LISTENING: i32 = 3;

/// 本机的端口在选好之后、`ssh` 监听之前被占用时，最多选几次端口。
const BIND_ATTEMPTS: usize = 3;

/// 留下的 `ssh` 错误输出的字节数上限：只用于说明失败的原因。
const STDERR_KEEP: usize = 4096;

/// 一个已建立的转发。
struct Forward {
    target: Target,
    /// 网址中远端的主机和端口。
    remote: (String, u16),
    /// 本机的端口。
    local: u16,
    /// 只转发端口的 `ssh`；挂在复用的连接上时为 `None`。
    child: Option<Child>,
    /// Windows 上放着 `child` 的作业对象：本程序意外结束、句柄随之关闭时系统结束 `ssh`。
    #[cfg(windows)]
    _job: Option<std::os::windows::io::OwnedHandle>,
}

/// 进程中已建立的转发。
static FORWARDS: Mutex<Vec<Forward>> = Mutex::new(Vec::new());

/// 正在建立转发时持有：同一个端口连点两次时，第二次等第一次建好后沿用，不另选端口。
static ESTABLISHING: Mutex<()> = Mutex::new(());

/// 把 `target` 上回环地址 `host`（`localhost`、`127.0.0.1`、`0.0.0.0`、`::1`、`::`）的端口
/// `port` 转发到本机，返回本机的端口：端口空闲时与远端相同，否则另选一个空闲的端口。同一个
/// 端口已经转发过时沿用。
///
/// 服务监听的是 IPv4 还是 IPv6 的回环地址，从网址上看不出（`localhost`），各主机上的 `sshd`
/// 解析 `localhost` 的结果也不同：先在远端查出有程序监听的地址（服务进程的 `listening`
/// 查询），转发到这个地址。不复用连接时按 `options` 另起 `ssh`（不让它成为被复用的一方），
/// `prepare` 为它补上环境变量（输入请求的通道）。会等待网络，不能在界面线程上调用。
///
/// # Errors
///
/// 没有到 `target` 的连接时返回连接的错误；远端没有程序在这个端口上监听时返回
/// [`io::ErrorKind::ConnectionRefused`]；`ssh` 无法转发时返回它报告的原因；超过等待时间时
/// 返回 [`io::ErrorKind::TimedOut`]。
pub fn forward_port(
    target: &Target,
    host: &str,
    port: u16,
    options: Ssh,
    prepare: &dyn Fn(&mut Command),
) -> io::Result<u16> {
    if !is_connected(target) {
        return Err(unavailable(Unavailable::NotConnected));
    }
    let _establishing = ESTABLISHING.lock().unwrap_or_else(PoisonError::into_inner);
    let remote = (host.to_owned(), port);
    {
        let mut forwards = lock();
        // 已经结束的 `ssh` 不再算数。
        forwards
            .retain_mut(|f| (f.child.as_mut()).is_none_or(|c| matches!(c.try_wait(), Ok(None))));
        if let Some(found) = (forwards.iter()).find(|f| f.target == *target && f.remote == remote) {
            return Ok(found.local);
        }
    }
    let address = listening(target, host, port)?;
    let (local, child) = establish(target, &address, port, options, prepare)?;
    lock().push(Forward {
        target: target.clone(),
        remote,
        local,
        #[cfg(windows)]
        _job: child.as_ref().and_then(super::server::tree::job_for),
        child,
    });
    Ok(local)
}

/// 把 `target` 上的 `address:port` 转发到本机空闲的端口，返回本机的端口，以及不复用连接时另起
/// 的 `ssh`；参数见 [`forward_port`]。
fn establish(
    target: &Target,
    address: &str,
    port: u16,
    options: Ssh,
    prepare: &dyn Fn(&mut Command),
) -> io::Result<(u16, Option<Child>)> {
    // 远端的 IPv6 地址写在方括号中；本机监听 `localhost` 的 IPv4 和 IPv6 回环地址。
    let address = match address.contains(':') {
        true => format!("[{address}]"),
        false => address.to_owned(),
    };
    let mut attempts = 0;
    loop {
        let local = free_port(port)?;
        let spec = format!("localhost:{local}:{address}:{port}");
        let established = match shared(target) {
            Some(shared) => control(target, &shared, &spec).map(|()| None),
            None => {
                let options = Ssh {
                    share: false,
                    ..options
                };
                let mut command = ssh_options(target, options);
                command.args(["-N", "-o", "ExitOnForwardFailure=yes", "-L", &spec]);
                command.arg(&*target.host());
                prepare(&mut command);
                start(command, local).map(Some)
            }
        };
        attempts += 1;
        match established {
            Ok(child) => return Ok((local, child)),
            // 选好的端口在 `ssh` 监听之前被别的程序占用了：换一个再试。
            Err(_) if attempts < BIND_ATTEMPTS && free_port(local).ok() != Some(local) => {}
            Err(error) => return Err(error),
        }
    }
}

/// 在 `target` 上查出有程序在端口 `port` 上监听的回环地址：网址的主机 `host` 是 `localhost`
/// 或监听所有地址（`0.0.0.0`、`::`）时，IPv4 和 IPv6 的回环地址都可能，依次查。
///
/// 远端的服务进程版本较旧、不认这条查询时，取第一个可能的地址。
///
/// # Errors
///
/// 都没有程序监听时返回 [`io::ErrorKind::ConnectionRefused`]；连接的错误原样返回。
fn listening(target: &Target, host: &str, port: u16) -> io::Result<String> {
    let candidates: &[&str] = match host {
        "localhost" | "0.0.0.0" => &["127.0.0.1", "::1"],
        "::" => &["::1", "127.0.0.1"],
        host => &[host][..],
    };
    let exec = if super::has_server(target) {
        candidates.iter().fold(
            Exec::this_server().arg("listening").arg(port.to_string()),
            |exec, address| exec.arg(address),
        )
    } else if super::host(target).is_some_and(super::Host::is_windows) {
        const PS_LISTEN: &str = concat!(
            "$p=[int]$args[0];for($i=1;$i -lt $args.Count;$i++){",
            "$a=$args[$i];try{$c=New-Object Net.Sockets.TcpClient;",
            "$ar=$c.BeginConnect($a,$p,$null,$null);if($ar.AsyncWaitHandle.WaitOne(1000)){",
            "$c.EndConnect($ar);$c.Close();Write-Output $a;exit 0};$c.Close()}catch{}};exit 3"
        );
        candidates.iter().fold(
            Exec::new("powershell")
                .arg("-NoLogo")
                .arg("-NoProfile")
                .arg("-NonInteractive")
                .arg("-Command")
                .arg(PS_LISTEN)
                .arg(port.to_string()),
            |exec, address| exec.arg(address),
        )
    } else {
        const SH_LISTEN: &str = concat!(
            "port=$1; shift\n",
            "if command -v nc >/dev/null 2>&1; then\n",
            "  for a in \"$@\"; do nc -z -w 1 \"$a\" \"$port\" 2>/dev/null && { printf '%s\\n' \"$a\"; exit 0; }; done\n",
            "  exit 3\n",
            "fi\n",
            "if command -v python3 >/dev/null 2>&1; then\n",
            "  python3 -c 'import socket,sys\np=int(sys.argv[1])\nfor a in sys.argv[2:]:\n  try:\n    with socket.create_connection((a,p),timeout=1): print(a); sys.exit(0)\n  except OSError: pass\nsys.exit(3)' \"$port\" \"$@\"\n",
            "  exit $?\n",
            "fi\n",
            "printf '%s\\n' \"$1\"\n",
        );
        candidates.iter().fold(
            Exec::new("sh")
                .arg("-c")
                .arg(SH_LISTEN)
                .arg("winc")
                .arg(port.to_string()),
            |exec, address| exec.arg(address),
        )
    };
    let deadline = Instant::now() + LISTENING;
    let home = crate::virtual_path(target, b"/");
    let output = super::exec(&home, &exec, &|| Instant::now() >= deadline)?;
    let found = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    match output.code {
        Some(NOT_LISTENING) => Err(io::ErrorKind::ConnectionRefused.into()),
        // 旧版本的服务进程把不认得的参数当作普通的启动，什么也不输出。
        Some(0) if !found.is_empty() => Ok(found),
        _ => Ok(candidates[0].to_owned()),
    }
}

/// 停止全部转发：本程序退出时调用，另起的 `ssh` 不留在后台。
pub fn stop_port_forwards() {
    stop_forwards(None);
}

/// 停止转发：`target` 为 `None` 时停止全部。挂在复用的连接上的转发随连接结束，不另行处理。
pub(super) fn stop_forwards(target: Option<&Target>) {
    let mut forwards = lock();
    let (stopped, kept) = std::mem::take(&mut *forwards)
        .into_iter()
        .partition(|f| target.is_none_or(|target| f.target == *target));
    *forwards = kept;
    drop(forwards);
    let mut children: Vec<Child> = (stopped.into_iter()).filter_map(|f| f.child).collect();
    if children.is_empty() {
        return;
    }
    // 立即结束（本程序随后可能退出），在后台回收，不在调用的线程上等待。
    children.iter_mut().for_each(end);
    thread::spawn(move || {
        for mut child in children {
            let _ = child.wait();
        }
    });
}

fn lock() -> std::sync::MutexGuard<'static, Vec<Forward>> {
    FORWARDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 返回本机空闲的端口：`preferred` 在 IPv4 和 IPv6 的回环地址上都空闲时取它，否则由系统另选。
///
/// 没有 IPv6 时只看 IPv4。端口在检查之后、`ssh` 监听之前被占用时，转发失败并报告原因。
fn free_port(preferred: u16) -> io::Result<u16> {
    let free = |port: u16| -> io::Result<u16> {
        let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let port = v4.local_addr()?.port();
        match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => Err(error),
            _ => Ok(port),
        }
    };
    // 系统另选的端口在 IPv6 上可能已被占用：多试几次。
    free(preferred).or_else(|_| {
        (0..8)
            .find_map(|_| free(0).ok())
            .ok_or(io::ErrorKind::AddrInUse.into())
    })
}

/// 在复用的连接上加一个转发，`spec` 是 `-L` 的值；`shared` 是复用连接的选项（见 [`shared`]）。
/// 等 `ssh -O forward` 结束。
///
/// # Errors
///
/// 无法运行、超过等待时间，或以失败结束时返回错误，后者带着 `ssh` 报告的原因。
fn control(target: &Target, shared: &[String], spec: &str) -> io::Result<()> {
    let mut command = ssh_options(target, Ssh::default());
    command.args(shared).args(["-O", "forward", "-L", spec]);
    command.arg(&*target.host());
    let mut child = (command.stdin(Stdio::null()).stdout(Stdio::null()))
        .stderr(Stdio::piped())
        .spawn()?;
    let stderr = collect(child.stderr.take());
    let deadline = Instant::now() + READY;
    loop {
        if let Some(status) = child.try_wait()? {
            return match status.success() {
                true => Ok(()),
                false => Err(failed(&stderr)),
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(POLL);
    }
}

/// 启动只转发端口的 `ssh`，等本机的端口可以连接时返回它。
///
/// Unix 上由 `sh` 看管：`sh` 的标准输入是本程序持有的管道，本程序退出（包括意外结束）时
/// 管道关闭，`sh` 随即结束 `ssh`，不留在后台。Windows 上由作业对象做同样的事（见
/// `Forward::_job`）。
///
/// # Errors
///
/// 无法启动、在就绪之前结束或超过等待时间时返回错误，前者带着 `ssh` 报告的原因。
fn start(command: Command, local: u16) -> io::Result<Child> {
    let mut command = guarded(command);
    let mut child = (command.stdout(Stdio::null()))
        .stderr(Stdio::piped())
        .spawn()?;
    // 一直读走错误输出：浏览器连到远端没有监听的端口时 `ssh` 每次都写一行，管道写满会使它停住。
    let stderr = collect(child.stderr.take());
    let deadline = Instant::now() + READY;
    let address = (Ipv4Addr::LOCALHOST, local).into();
    loop {
        if child.try_wait()?.is_some() {
            end(&mut child);
            // 留给读线程读完最后的输出。
            thread::sleep(POLL);
            return Err(failed(&stderr));
        }
        if TcpStream::connect_timeout(&address, POLL).is_ok() {
            return Ok(child);
        }
        if Instant::now() >= deadline {
            end(&mut child);
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(POLL);
    }
}

/// 读到本程序的管道关闭就结束 `ssh` 的脚本：`ssh` 是脚本的参数，退出码同 `ssh`。
///
/// 非交互的 `sh` 把后台命令的标准输入换成 `/dev/null`，因此先把管道留在 3 号描述符上。
#[cfg(unix)]
const GUARD: &str = concat!(
    r#"exec 3<&0; "$@" </dev/null 3<&- & s=$!; "#,
    r#"{ read -r _ <&3; kill "$s"; } 2>/dev/null & wait "$s""#,
);

/// 返回在 `sh` 的看管下运行 `command` 的命令（见 [`start`]），标准输入是管道。
#[cfg(unix)]
fn guarded(command: Command) -> Command {
    let mut guard = Command::new("sh");
    guard.args(["-c", GUARD, "sh"]).arg(command.get_program());
    guard.args(command.get_args());
    for (key, value) in command.get_envs() {
        match value {
            Some(value) => guard.env(key, value),
            None => guard.env_remove(key),
        };
    }
    guard.stdin(Stdio::piped());
    guard
}

/// Windows 上由作业对象看管，命令不变。
#[cfg(not(unix))]
fn guarded(mut command: Command) -> Command {
    command.stdin(Stdio::null());
    command
}

/// 结束 `start` 启动的 `ssh`：Unix 上关掉看管它的 `sh` 的标准输入，`sh` 随即结束 `ssh`。
fn end(child: &mut Child) {
    drop(child.stdin.take());
    let _ = child.kill();
}

/// 在后台读完 `stream`，留下最后 [`STDERR_KEEP`] 字节。
fn collect(stream: Option<impl Read + Send + 'static>) -> Arc<Mutex<Vec<u8>>> {
    let kept = Arc::new(Mutex::new(Vec::new()));
    if let Some(mut stream) = stream {
        let into = Arc::clone(&kept);
        thread::spawn(move || {
            let mut buf = [0; 1024];
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut kept = into.lock().unwrap_or_else(PoisonError::into_inner);
                kept.extend_from_slice(&buf[..n]);
                let over = kept.len().saturating_sub(STDERR_KEEP);
                kept.drain(..over);
            }
        });
    }
    kept
}

/// `ssh` 失败的错误：取它报告的最后一行。
fn failed(stderr: &Mutex<Vec<u8>>) -> io::Error {
    let stderr = stderr.lock().unwrap_or_else(PoisonError::into_inner);
    let text = String::from_utf8_lossy(&stderr);
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty());
    io::Error::other(line.unwrap_or("ssh exited").to_owned())
}

#[cfg(test)]
mod tests;
