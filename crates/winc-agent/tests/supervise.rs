//! 看护进程：用真的可执行文件试一遍。只有 macOS 与 Linux 上有看护进程。
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// `SIGKILL` 的编号：按进程组结束时看护进程自己也是被它结束的。
const KILLED: i32 = 9;
/// 没人管的话 agent 还要跑这么久（秒）。
const LONG: &str = "60";
/// 发现 winc-agent 没了、结束 agent、自己退出，用不了这么久。
const SOON: Duration = Duration::from_secs(20);

/// 以 `parent` 为 winc-agent 的进程号，经看护进程启动 `program`，等它结束。
fn supervise(parent: u32, program: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_winc-agent"))
        .arg("supervise")
        .arg(parent.to_string())
        .arg(program)
        .args(args)
        .output()
        .expect("启动看护进程")
}

/// winc-agent 还在（就是这个测试进程）：agent 的输入输出原样经过，结局也带回来。
#[test]
fn the_agent_runs_and_how_it_ended_comes_back() {
    let output = supervise(
        std::process::id(),
        "sh",
        &["-c", "echo out; echo err >&2; exit 7"],
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "out\n");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "err\n");
    assert_eq!(output.status.code(), Some(7));
    // 被信号结束时用 128 加信号的编号，与 shell 相同。
    let output = supervise(std::process::id(), "sh", &["-c", "kill -9 $$"]);
    assert_eq!(output.status.code(), Some(128 + KILLED));
}

/// 传进来的父进程号对不上，winc-agent 已经没了：agent 连同它派生的进程立刻结束。
#[test]
fn the_agent_ends_at_once_when_winc_agent_is_already_gone() {
    let started = Instant::now();
    let output = supervise(u32::MAX, "sh", &["-c", &format!("sleep {LONG} & wait")]);
    assert!(started.elapsed() < SOON, "agent 没有跟着结束");
    assert_eq!(output.status.code(), None);
    assert_eq!(output.status.signal(), Some(KILLED));
}

/// winc-agent 在 agent 运行途中没了：agent 和看护进程跟着结束，不会把 agent 留在后面。
#[test]
fn the_agent_ends_when_winc_agent_dies() {
    // 起一个 shell 充当 winc-agent，由它启动看护进程。
    let exe = env!("CARGO_BIN_EXE_winc-agent");
    let script = format!("'{exe}' supervise $$ sh -c 'sleep {LONG}' & echo started; wait");
    let mut winc_agent = Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("启动充当 winc-agent 的 shell");
    let mut line = String::new();
    BufReader::new(winc_agent.stdout.take().expect("标准输出"))
        .read_line(&mut line)
        .expect("读 winc-agent 的输出");
    assert_eq!(line, "started\n", "看护进程没有启动");
    let started = Instant::now();
    winc_agent.kill().expect("结束 winc-agent");
    // agent 的标准错误接着管道，管道读到结束就是它也结束了。
    let output = winc_agent.wait_with_output().expect("等 winc-agent 结束");
    assert!(started.elapsed() < SOON, "winc-agent 结束后 agent 还在跑");
    assert_eq!(output.status.signal(), Some(KILLED));
}

/// 程序启动不了：原因写在标准错误上，退出码与 shell 相同。
#[test]
fn a_program_that_cannot_start_is_reported() {
    let output = supervise(std::process::id(), "/no/such/program", &[]);
    assert_eq!(output.status.code(), Some(127));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("/no/such/program"), "{stderr}");
}

/// 命令行不全时不启动任何东西。
#[test]
fn a_broken_command_line_is_refused() {
    let output = Command::new(env!("CARGO_BIN_EXE_winc-agent"))
        .args(["supervise"])
        .output()
        .expect("启动看护进程");
    assert_eq!(output.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&output.stderr).is_empty());
}
