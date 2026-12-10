//! 端口转发：把远端主机上本机回环地址的一个端口转发到本机，供浏览器打开远端终端里启动的开发
//! 服务器。也可以由用户指定远端的端口，或远端主机能连到的其他主机上的端口。
//!
//! 先经连接在远端查出有程序监听的回环地址。连接以可复用的方式建立时（见 `Ssh::share`），转发
//! 挂在这条连接上（`ssh -O forward`），不再登录，连接结束时随之消失，单独停止时撤下
//! （`ssh -O cancel`）。否则另起一个只转发端口的 `ssh -N`，停止转发或断开连接时结束它。本机
//! 一侧只监听回环地址，其他机器连不上。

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

/// 网址中可以写的回环地址：远端一侧是这些主机时，先查出有程序监听的地址。
const LOOPBACK: [&str; 5] = ["localhost", "127.0.0.1", "0.0.0.0", "::1", "::"];

/// `host` 是否是网址中可以写的回环地址（不带方括号）。
pub fn is_loopback(host: &str) -> bool {
    LOOPBACK.contains(&host)
}

/// 转发从哪里来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// 打开远端终端里指向回环地址的网址时建立。
    Link,
    /// 用户指定了要转发的端口。
    Manual,
}

/// 一个已建立的转发，供列出（见 [`port_forwards`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortForward {
    /// 远端一侧的主机：回环地址，或远端主机能连到的其他主机。
    pub host: String,
    /// 远端一侧的端口。
    pub port: u16,
    /// 本机的端口，只监听回环地址。
    pub local: u16,
    /// 从哪里来。
    pub origin: Origin,
}

/// 一个已建立的转发。
struct Forward {
    target: Target,
    /// 远端一侧的主机和端口，按建立时给出的写法。
    remote: (String, u16),
    /// 本机的端口。
    local: u16,
    /// 从哪里来：同一个端口先经网址、后由用户转发时改为 [`Origin::Manual`]。
    origin: Origin,
    /// `-L` 的值：挂在复用的连接上时撤下转发要用到它。
    spec: String,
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
    let request = (host, port, None, Origin::Link);
    forward(target, request, options, prepare)
}

/// 按用户的指定把 `target` 上 `host` 的端口 `port` 转发到本机，返回本机的端口。`host` 可以是
/// 回环地址，也可以是远端主机能连到的其他主机。
///
/// `local` 为 `None` 时本机的端口与远端相同，被占用时另选一个，指定了端口时只用它。回环地址
/// 上暂时没有程序监听时照样转发，服务稍后启动即可连上。同一个端口已经转发过时沿用，指定的本机
/// 端口与已有的不同时先停止已有的转发。其余同 [`forward_port`]。
///
/// # Errors
///
/// 指定的本机端口被占用时返回 [`io::ErrorKind::AddrInUse`]，其余同 [`forward_port`]，远端
/// 没有程序监听不算错误。
pub fn forward_manual(
    target: &Target,
    host: &str,
    port: u16,
    local: Option<u16>,
    options: Ssh,
    prepare: &dyn Fn(&mut Command),
) -> io::Result<u16> {
    let request = (host, port, local, Origin::Manual);
    forward(target, request, options, prepare)
}

/// 建立转发：`request` 是远端的主机、端口，指定的本机端口和来源。参数和错误见
/// [`forward_port`] 和 [`forward_manual`]。
fn forward(
    target: &Target,
    (host, port, wanted, origin): (&str, u16, Option<u16>, Origin),
    options: Ssh,
    prepare: &dyn Fn(&mut Command),
) -> io::Result<u16> {
    if !is_connected(target) {
        return Err(unavailable(Unavailable::NotConnected));
    }
    let _establishing = ESTABLISHING.lock().unwrap_or_else(PoisonError::into_inner);
    let remote = (host.to_owned(), port);
    let replaced = {
        let mut forwards = lock();
        prune(&mut forwards);
        let found = (forwards.iter_mut()).find(|f| f.target == *target && f.remote == remote);
        match found {
            Some(found) if wanted.is_none_or(|local| local == found.local) => {
                if origin == Origin::Manual {
                    found.origin = Origin::Manual;
                }
                return Ok(found.local);
            }
            Some(_) => take(&mut forwards, target, &remote),
            None => None,
        }
    };
    if let Some(replaced) = replaced {
        release(replaced);
    }
    let address = match origin {
        Origin::Link => listening(target, host, port)?,
        Origin::Manual if !is_loopback(host) => host.to_owned(),
        // 暂时没有程序监听，或查不出来：交给远端的 `sshd` 在连接时解析。
        Origin::Manual => listening(target, host, port).unwrap_or_else(|_| match host {
            "0.0.0.0" | "::" => "localhost".to_owned(),
            host => host.to_owned(),
        }),
    };
    let (local, child, spec) = establish(target, &address, port, wanted, options, prepare)?;
    lock().push(Forward {
        target: target.clone(),
        remote,
        local,
        origin,
        spec,
        #[cfg(windows)]
        _job: child.as_ref().and_then(super::server::tree::job_for),
        child,
    });
    Ok(local)
}

/// 列出到 `target` 的连接上已建立的转发，按建立的先后排列。只查看本进程中的记录，不等待网络。
pub fn port_forwards(target: &Target) -> Vec<PortForward> {
    let mut forwards = lock();
    prune(&mut forwards);
    (forwards.iter())
        .filter(|f| f.target == *target)
        .map(|f| PortForward {
            host: f.remote.0.clone(),
            port: f.remote.1,
            local: f.local,
            origin: f.origin,
        })
        .collect()
}

/// 停止 `target` 上 `host` 的端口 `port` 的转发，连接保留，返回是否有这个转发。撤下转发在后台
/// 进行，不在调用的线程上等待。
pub fn stop_port_forward(target: &Target, host: &str, port: u16) -> bool {
    let remote = (host.to_owned(), port);
    let Some(forward) = take(&mut lock(), target, &remote) else {
        return false;
    };
    thread::spawn(move || release(forward));
    true
}

/// 去掉已经结束的 `ssh` 承载的转发。
fn prune(forwards: &mut Vec<Forward>) {
    forwards.retain_mut(|f| (f.child.as_mut()).is_none_or(|c| matches!(c.try_wait(), Ok(None))));
}

/// 从 `forwards` 中取出 `target` 上远端为 `remote` 的转发。
fn take(forwards: &mut Vec<Forward>, target: &Target, remote: &(String, u16)) -> Option<Forward> {
    let index = (forwards.iter()).position(|f| f.target == *target && f.remote == *remote)?;
    Some(forwards.remove(index))
}

/// 撤下一个转发并等它结束：另起的 `ssh` 直接结束，挂在复用的连接上的经控制套接字撤下，连接
/// 已经结束时什么也不做。
fn release(mut forward: Forward) {
    if let Some(mut child) = forward.child.take() {
        end(&mut child);
        let _ = child.wait();
    } else if let Some(shared) = shared(&forward.target) {
        let _ = control(&forward.target, &shared, "cancel", &forward.spec);
    }
}

/// 把 `target` 上的 `address:port` 转发到本机的端口 `wanted`（`None` 时为空闲的端口），返回
/// 本机的端口、不复用连接时另起的 `ssh`，以及 `-L` 的值。参数见 [`forward_manual`]。
fn establish(
    target: &Target,
    address: &str,
    port: u16,
    wanted: Option<u16>,
    options: Ssh,
    prepare: &dyn Fn(&mut Command),
) -> io::Result<(u16, Option<Child>, String)> {
    // 远端的 IPv6 地址写在方括号中；本机监听 `localhost` 的 IPv4 和 IPv6 回环地址。
    let address = match address.contains(':') {
        true => format!("[{address}]"),
        false => address.to_owned(),
    };
    let mut attempts = 0;
    loop {
        let local = match wanted {
            Some(local) => bindable(local)?,
            None => free_port(port)?,
        };
        let spec = format!("localhost:{local}:{address}:{port}");
        let established = match shared(target) {
            Some(shared) => control(target, &shared, "forward", &spec).map(|()| None),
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
            Ok(child) => return Ok((local, child, spec)),
            // 选好的端口在 `ssh` 监听之前被别的程序占用了：换一个再试。指定的端口不换。
            Err(_)
                if wanted.is_none()
                    && attempts < BIND_ATTEMPTS
                    && free_port(local).ok() != Some(local) => {}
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
    let exec = candidates.iter().fold(
        Exec::this_server().arg("listening").arg(port.to_string()),
        |exec, address| exec.arg(address),
    );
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
    // 系统另选的端口在 IPv6 上可能已被占用：多试几次。
    bindable(preferred).or_else(|_| {
        (0..8)
            .find_map(|_| bindable(0).ok())
            .ok_or(io::ErrorKind::AddrInUse.into())
    })
}

/// 本机的端口 `port` 在 IPv4 和 IPv6 的回环地址上都空闲时返回它，`0` 时返回系统选的端口。
///
/// # Errors
///
/// 端口被占用时返回 [`io::ErrorKind::AddrInUse`]，其他无法监听的原因原样返回。
fn bindable(port: u16) -> io::Result<u16> {
    let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let port = v4.local_addr()?.port();
    match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => Err(error),
        _ => Ok(port),
    }
}

/// 在复用的连接上加上（`operation` 为 `forward`）或撤下（`cancel`）一个转发，`spec` 是 `-L`
/// 的值，`shared` 是复用连接的选项（见 [`shared`]）。等 `ssh -O` 结束。
///
/// # Errors
///
/// 无法运行、超过等待时间，或以失败结束时返回错误，后者带着 `ssh` 报告的原因。
fn control(target: &Target, shared: &[String], operation: &str, spec: &str) -> io::Result<()> {
    let mut command = ssh_options(target, Ssh::default());
    command.args(shared).args(["-O", operation, "-L", spec]);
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
