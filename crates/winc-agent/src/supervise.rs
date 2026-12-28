//! 看护进程：agent 不是 winc-agent 的直接子进程，而是同一个程序的另一个实例的子进程。
//!
//! Winc 关闭窗口时直接按进程组结束 winc-agent，而 agent 自成一组，不受牵连。agent 只能靠标准输入
//! 断开来发觉客户端没有了，正在执行的工具在这之后还会跑一阵，有的干脆不退出。看护进程发现
//! winc-agent 不再是自己的父进程，就按进程组结束 agent 和它派生的进程。
//!
//! Windows 上 winc-agent 退出时作业对象会带走 agent，不走这一层。

/// 两次查看父进程之间的间隔。
const WATCH: std::time::Duration = std::time::Duration::from_millis(200);
/// 程序不存在或无法启动时的退出码，与 shell 的约定相同。
const CANNOT_START: i32 = 127;
/// 命令行不对时的退出码。
const USAGE: i32 = 2;

/// 把 `command` 改成经看护进程启动，`parent` 是 winc-agent 自己的进程号。看不到自己的可执行文件时
/// 照原样启动。
#[cfg(unix)]
pub fn watched(command: std::process::Command, parent: u32) -> std::process::Command {
    let Ok(exe) = std::env::current_exe() else {
        return command;
    };
    let mut watched = std::process::Command::new(exe);
    watched
        .arg("supervise")
        .arg(parent.to_string())
        .arg(command.get_program())
        .args(command.get_args());
    if let Some(cwd) = command.get_current_dir() {
        watched.current_dir(cwd);
    }
    watched
}

/// 看护进程的主体：`parent` 是 winc-agent 的进程号，`argv` 是 agent 的命令行。一直运行到 agent 退出，
/// 返回它的退出码；winc-agent 先没了就结束 agent，返回它被结束时该有的退出码。
#[cfg(unix)]
pub fn run(parent: &str, argv: &[std::ffi::OsString]) -> i32 {
    use std::os::unix::process::ExitStatusExt;

    let (Ok(parent), [program, args @ ..]) = (parent.parse::<u32>(), argv) else {
        eprintln!("用法：winc-agent supervise <winc-agent 的进程号> <程序> [参数…]");
        return USAGE;
    };
    // 不论是谁启动的，看护进程都自成一组：agent 和它派生的进程都在这一组里，结束这一组就全部结束。
    own_group();
    let mut child = match std::process::Command::new(program).args(args).spawn() {
        Ok(child) => child,
        Err(error) => {
            eprintln!(
                "winc-agent: 无法启动 {}：{error}",
                program.to_string_lossy()
            );
            return CANNOT_START;
        }
    };
    loop {
        if left_behind(parent) {
            // 等它确实结束了再退出，不留还在跑的进程。
            let _ = child.wait();
            return 128 + libc::SIGKILL;
        }
        match child.try_wait() {
            // 结局原样带回：退出码照旧，被信号结束时用 128 加信号的编号，与 shell 相同。
            Ok(Some(status)) => {
                return status
                    .code()
                    .or_else(|| status.signal().map(|signal| 128 + signal))
                    .unwrap_or(1);
            }
            Ok(None) => std::thread::sleep(WATCH),
            Err(error) => {
                eprintln!("winc-agent: 无法查看 agent 进程：{error}");
                return 1;
            }
        }
    }
}

/// 让本进程成为新进程组的组长。已经是组长时什么都不变。
#[cfg(unix)]
#[allow(unsafe_code, reason = "看护进程自成进程组，才能整组结束")]
fn own_group() {
    // SAFETY: `setpgid(0, 0)` 让本进程成为所在会话里新进程组的组长，不访问内存；本进程已经是组长
    // 或是会话的首进程时返回 -1，进程组保持不变。
    unsafe {
        libc::setpgid(0, 0);
    }
}

/// winc-agent 已不是这个进程的父进程时，结束它所在的进程组（agent、agent 派生的进程和本进程）并
/// 返回真。
#[cfg(unix)]
#[allow(
    unsafe_code,
    reason = "查看父进程，并按进程组结束 agent 及其派生的进程"
)]
fn left_behind(parent: u32) -> bool {
    // SAFETY: `getppid` 没有参数，也不访问内存。父进程退出后本进程会过继给 init 或 launchd。
    if unsafe { libc::getppid() } == parent as libc::pid_t {
        return false;
    }
    // SAFETY: 负的进程号指定本进程所在的进程组，里面只有看护进程、agent 和它派生的进程；`kill`
    // 只发送信号，不访问内存。本进程也在这一组里，信号送达后下面的事由内核收尾。
    unsafe {
        libc::kill(-(std::process::id() as libc::pid_t), libc::SIGKILL);
    }
    true
}
