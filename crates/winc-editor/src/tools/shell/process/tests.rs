//! 运行外部程序的测试：大输入输出不会死锁、超时与取消会终止整个进程组、遗留的子进程不阻塞
//! 返回、输出超过上限即停止。

use super::*;
use crate::test_util::scratch;
use crate::tools::format::tests::fake_tool;

fn sh(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]).stderr(Stdio::piped());
    command
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// 立即检查进程是否消失，被终止但尚未回收时每 20 毫秒重试一次，最多重试 50 次。
fn gone(pid: &str) -> bool {
    !alive(pid)
        || (0..50).any(|_| {
            thread::sleep(Duration::from_millis(20));
            !alive(pid)
        })
}

#[test]
fn large_input_and_output_do_not_deadlock() {
    let input = "0123456789\n".repeat(1 << 20);
    let output = run(
        &mut sh("cat"),
        input.clone().into_bytes(),
        Duration::from_secs(20),
        &Cancel::default(),
    )
    .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), input.len());

    let output = run(
        &mut sh("echo oops >&2; exit 3"),
        Vec::new(),
        Duration::from_secs(5),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stderr, b"oops\n");
}

#[test]
fn timeouts_kill_the_whole_group() {
    let dir = scratch("timeout");
    let pid = dir.join("pid");
    let script = format!("sleep 30 & echo $! > '{}'; wait", pid.display());
    let started = Instant::now();
    let result = run(
        &mut sh(&script),
        Vec::new(),
        Duration::from_millis(300),
        &Cancel::default(),
    );
    assert!(matches!(result, Err(RunError::Timeout)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(
        gone(&std::fs::read_to_string(&pid).unwrap()),
        "孙进程也要杀掉"
    );
}

#[test]
fn leftover_children_do_not_hold_the_output() {
    // 程序已退出，遗留在后台的子进程仍占用输出管道：仍应很快（3 秒内）返回结果，且该子进程
    // 被终止。
    let dir = scratch("leftover");
    let pid = dir.join("pid");
    let script = format!("cat; sleep 30 & echo $! > '{}'", pid.display());
    let started = Instant::now();
    let output = run(
        &mut sh(&script),
        b"abc".to_vec(),
        Duration::from_secs(10),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(output.stdout, b"abc");
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(gone(&std::fs::read_to_string(&pid).unwrap()));
}

#[test]
fn output_held_by_an_escaped_process_times_out_and_forgets_the_pid() {
    // 遗留的子进程不在程序的进程组中（终止进程组时影响不到它），并仍占用输出管道：到期限即
    // 放弃等待，并且清除已被回收的进程号（之后取消不会去终止可能已被复用的进程组）。
    let dir = scratch("escaped");
    let pid = dir.join("pid");
    // `set -m` 使后台任务自成进程组，`&` 返回前已设好，不必等子进程启动；`dash` 不支持，
    // 因此用 `bash`。
    let script = format!("set -m; sleep 30 & echo $! > '{}'", pid.display());
    let mut command = Command::new("/bin/bash");
    command.args(["-c", &script]).stderr(Stdio::piped());
    let cancel = Cancel::default();
    let result = run(
        &mut command,
        Vec::new(),
        Duration::from_millis(400),
        &cancel,
    );
    assert!(matches!(result, Err(RunError::Timeout)), "{result:?}");
    assert_eq!(cancel.lock().pid, None);
    let escaped = std::fs::read_to_string(&pid).unwrap();
    let _ = Command::new("kill").args(["-9", escaped.trim()]).status();
}

#[test]
fn cancel_stops_a_running_program() {
    let cancel = Cancel::default();
    let canceller = cancel.clone();
    let cancellation = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(3);
        let running = loop {
            if canceller.lock().pid.is_some() {
                break true;
            }
            if Instant::now() >= deadline {
                break false;
            }
            thread::sleep(Duration::from_millis(2));
        };
        canceller.cancel();
        running
    });
    let started = Instant::now();
    let result = run(
        &mut sh("sleep 30"),
        Vec::new(),
        Duration::from_secs(20),
        &cancel,
    );
    assert!(matches!(result, Err(RunError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(3));

    assert!(cancellation.join().unwrap(), "取消前没有等到程序启动");

    // 启动之前就已取消：程序启动后立即被终止，结果为 `Cancelled`。
    let cancel = Cancel::default();
    cancel.cancel();
    let result = run(
        &mut sh("sleep 30"),
        Vec::new(),
        Duration::from_secs(20),
        &cancel,
    );
    assert!(matches!(result, Err(RunError::Cancelled)), "{result:?}");
}

#[test]
fn runaway_output_is_cut_off() {
    let dir = scratch("runaway");
    let tool = fake_tool(&dir, "yes", "exec yes winc");
    let result = run(
        &mut Command::new(&tool),
        Vec::new(),
        Duration::from_secs(30),
        &Cancel::default(),
    );
    assert!(matches!(result, Err(RunError::TooLarge)), "{result:?}");
}

/// 后台命令只留末尾时输出多少都不终止，标准错误不计上限；要全部输出时超过上限即失败。
#[test]
fn background_output_is_bounded_only_when_all_of_it_is_kept() {
    // 两路各写 17 MiB，超过标准输出 16 MiB 的上限。
    let script = "head -c 17825792 /dev/zero | tr '\\0' a; \
                  head -c 17825792 /dev/zero | tr '\\0' b >&2; printf '中end'";
    let capture = |kept| {
        let cancel = Cancel::default();
        capture_background(
            &mut sh(script),
            Feed::Once(Vec::new()),
            &cancel,
            kept,
            |_, _| {},
        )
    };
    let tail = capture(Kept::Tail(5));
    assert_eq!(tail.exit, BackgroundExit::Code(0));
    assert_eq!((tail.stdout.as_str(), tail.cut), ("end", true));
    let whole = capture(Kept::Whole);
    assert!(
        matches!(whole.exit, BackgroundExit::Failed(_)),
        "{:?}",
        whole.exit
    );
}

/// 后台命令的程序不存在时说明找不到哪个程序，不显示系统的原始错误。
#[test]
fn a_missing_background_program_is_named() {
    let mut command = Command::new("winc-no-such-program");
    let feed = Feed::Once(Vec::new());
    let output = capture_background(
        &mut command,
        feed,
        &Cancel::default(),
        Kept::Whole,
        |_, _| {},
    );
    let expected = t!("terminal-start-not-found", program = "winc-no-such-program");
    assert_eq!(output.exit, BackgroundExit::Failed(expected));
}

#[cfg(unix)]
#[test]
fn remote_questions_are_answered_by_the_local_askpass_program() {
    let dir = std::env::temp_dir().join(format!("winc-remote-askpass-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("askpass");
    let script = "#!/bin/sh\n[ \"$1\" = refuse ] && exit 1\n\
                  printf '%s|%s|%s\\n' \"$WINC_GIT_ASKPASS\" \"$SSH_ASKPASS_PROMPT\" \"$1\"\n";
    winc_backend::testing::write_script(&program, script);

    let mut command = Command::new("git");
    command.arg("fetch").env("LC_ALL", "C");
    assert!(Askpass::of(&command).is_none());
    command
        .env("GIT_ASKPASS", &program)
        .env("SSH_ASKPASS", &program)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env(crate::git::ASKPASS_ENDPOINT, "the-endpoint");
    let askpass = Askpass::of(&command).unwrap();
    let ask = |mode: &str, prompt: &str| winc_backend::remote::Ask {
        mode: mode.into(),
        prompt: prompt.into(),
    };
    let answer = |mode, prompt| askpass.answer(&ask(mode, prompt));
    assert_eq!(
        answer("", "Password: ").as_deref(),
        Some(&b"the-endpoint||Password: "[..])
    );
    assert_eq!(
        answer("confirm", "Trust?").as_deref(),
        Some(&b"the-endpoint|confirm|Trust?"[..])
    );
    assert_eq!(answer("", "refuse"), None);
    // 本机的 askpass 程序和端点不发到远端，其余显式设置的变量仍然传递。
    let mut plain = Command::new("git");
    plain.arg("fetch").env("LC_ALL", "C");
    let sent = |command: &Command| format!("{:?}", remote_exec(command, Vec::new()));
    assert_eq!(sent(&command), sent(&plain));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 运行途中读到的输出随时交给观察者：第一行在程序结束之前就到了，不用等它全部运行完。
#[test]
fn output_reaches_the_watcher_while_the_program_is_still_running() {
    use std::sync::{Arc, Mutex};

    let seen: Arc<Mutex<Vec<(String, Instant)>>> = Arc::default();
    let watch: Watch = {
        let seen = Arc::clone(&seen);
        Arc::new(move |bytes: &[u8]| {
            let text = String::from_utf8_lossy(bytes).into_owned();
            seen.lock().unwrap().push((text, Instant::now()));
        })
    };
    let mut command = sh("echo first; sleep 1; echo second >&2");
    command.stderr(Stdio::piped());
    let timeout = Duration::from_secs(20);
    let output = run_watched(
        &mut command,
        Vec::new(),
        timeout,
        &Cancel::default(),
        Some(watch),
    );
    let finished = Instant::now();
    let output = output.unwrap();
    // 返回的结果不受影响：两路输出都完整。
    assert_eq!(output.stdout, b"first\n");
    assert_eq!(output.stderr, b"second\n");
    let seen = seen.lock().unwrap();
    let first = seen
        .iter()
        .find(|(text, _)| text.contains("first"))
        .unwrap();
    assert!(seen.iter().any(|(text, _)| text.contains("second")));
    // 第一行比程序结束至少早半秒（程序中间睡了一秒）。
    assert!(finished.duration_since(first.1) > Duration::from_millis(500));
}

#[test]
fn listing_keeps_whole_lines_within_the_limit_and_stops_on_timeout_or_cancel() {
    let mut command = sh("while :; do echo 0123456789; done");
    let output = capture_listing(
        &mut command,
        Feed::Once(Vec::new()),
        Duration::from_secs(20),
        &Cancel::default(),
    );
    assert!(output.len() <= LISTING_LIMIT && output.len() > LISTING_LIMIT - 11);
    assert!(output.chunks(11).all(|line| line == b"0123456789\n"));

    let started = Instant::now();
    let mut command = sh("echo first; sleep 30");
    let output = capture_listing(
        &mut command,
        Feed::Once(Vec::new()),
        Duration::from_millis(300),
        &Cancel::default(),
    );
    assert_eq!(output, b"first\n");
    assert!(started.elapsed() < Duration::from_secs(10));

    let cancel = Cancel::default();
    let later = cancel.clone();
    let stop = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        later.cancel();
    });
    let started = Instant::now();
    let mut command = sh("echo first; sleep 30");
    let output = capture_listing(
        &mut command,
        Feed::Once(Vec::new()),
        Duration::from_secs(60),
        &cancel,
    );
    stop.join().unwrap();
    assert!(output.is_empty());
    assert!(started.elapsed() < Duration::from_secs(10));
}
