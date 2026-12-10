//! `winc-pty` 的端到端测试：启动真正的 `winc-pty`，通过协议让它在伪终端里运行真实程序，
//! 再按帧还原屏幕。

#![cfg(unix)]

mod common;

use std::thread;
use std::time::{Duration, Instant};

use common::{Client, SIZE, WAIT};
use winc_pty::protocol::{FromHelper, Line, ToHelper};

#[test]
fn runs_a_program_and_reports_its_exit_code() {
    let mut c = Client::start();
    c.spawn(
        1,
        "/bin/sh",
        &["-c", r"printf 'hi\033[31mred\033[0m'; exit 3"],
    );
    assert_eq!(c.until_exit_showing(|t| t == "hired"), 3);
    assert_eq!(
        c.screen[0].runs[1].style.fg,
        winc_pty::protocol::Color::Indexed(1)
    );
}

/// 上次的输出写在程序输出之前；最近的输出按 `Record` 写进新建时给的文件，或者删掉。
#[test]
fn the_replay_comes_first_and_the_recent_output_is_recorded() {
    let dir = std::env::temp_dir().join(format!("winc-pty-record-{}", std::process::id()));
    let file = dir.join("1");
    let mut c = Client::start();
    c.send(ToHelper::Spawn {
        tab: 1,
        program: Some(b"/bin/sh".to_vec()),
        args: vec![b"-c".to_vec(), b"echo output".to_vec()],
        login: false,
        cwd: b"/".to_vec(),
        env: vec![(b"PATH".to_vec(), b"/usr/bin:/bin".to_vec())],
        scrollback: 100,
        size: SIZE,
        integration: None,
        banner: Vec::new(),
        replay: b"earlier\r\n".to_vec(),
        record: Some(file.as_os_str().as_encoded_bytes().to_vec()),
    });
    c.until_exit_showing(|t| t.contains("output"));
    assert!(c.text().starts_with("earlier\noutput"), "{}", c.text());
    // 消息按顺序处理：之后的历史请求有了回答，文件已经写好或删掉。
    let mut record = |save| {
        c.send(ToHelper::Record { tab: 1, save });
        c.send(ToHelper::History {
            tab: 1,
            id: 1,
            start: 0,
            end: 1,
        });
        c.until(|_, m| matches!(m, FromHelper::History { .. }));
        std::fs::read(&file).ok()
    };
    let saved = record(true);
    let removed = record(false);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(saved.as_deref(), Some(&b"earlier\r\noutput\r\n"[..]));
    assert_eq!(removed, None);
}

/// 带命令边界标记的 `banner`（运行配置的命令行）开始一个命令块；程序退出后辅助进程写入结束标记，
/// 块带上退出码结束，与 shell 集成报告的命令相同。
#[test]
fn a_marked_banner_starts_a_block_that_ends_with_the_exit_code() {
    let mut c = Client::start();
    c.send(ToHelper::Spawn {
        tab: 1,
        program: Some(b"/bin/sh".to_vec()),
        args: vec![b"-c".to_vec(), b"echo output; exit 3".to_vec()],
        login: false,
        cwd: b"/".to_vec(),
        env: vec![(b"PATH".to_vec(), b"/usr/bin:/bin".to_vec())],
        scrollback: 100,
        size: SIZE,
        integration: None,
        banner: b"\x1b]133;A\x07\x1b]133;B\x07> command\r\n\x1b]133;C\x07".to_vec(),
        replay: Vec::new(),
        record: None,
    });
    let message = c.until(|_, m| {
        matches!(m, FromHelper::Blocks { blocks, .. } if blocks.iter().any(|b| b.exit.is_some()))
    });
    let FromHelper::Blocks { blocks, .. } = message else {
        unreachable!()
    };
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    let block = &blocks[0];
    assert_eq!((block.prompt, block.command, block.output), (0, 0, Some(1)));
    assert_eq!(block.exit, Some(3));
}

#[test]
fn a_missing_program_fails_to_start() {
    let mut c = Client::start();
    c.spawn(1, "/no/such/program", &[]);
    match c.recv() {
        // 写了完整路径的程序不经查找，由系统在启动时报告不存在。
        FromHelper::Failed { tab, program, .. } => {
            assert_eq!(tab, 1);
            assert_eq!(program, "/no/such/program");
        }
        other => panic!("应该报启动失败：{other:?}"),
    }
}

#[test]
fn the_tab_learns_a_command_ended_even_without_more_output() {
    // 命令的输出在上一次查询 0.5 s 后才出现，并且很快结束：结束时那一帧离上次查询不到一个
    // 间隔。此后没有新输出，也须按时间再查一次，把前台已换回 shell 告诉主程序。
    let mut c = Client::start();
    c.spawn(1, "/bin/sh", &["-i"]);
    c.send(ToHelper::Input {
        tab: 1,
        bytes: b"perl -e 'select(undef, undef, undef, 0.5); print 1; select(undef, undef, undef, 0.1)'\r".to_vec(),
        rest: 0,
    });
    let name = |m: &FromHelper| match m {
        FromHelper::Process { name, .. } => Some(name.clone()),
        _ => None,
    };
    c.until(|_, m| name(m).as_deref() == Some("perl"));
    c.until(|_, m| name(m).is_some_and(|n| n != "perl"));
}

#[test]
fn closing_the_last_tab_ends_the_helper_and_its_processes() {
    let mut c = Client::start();
    c.spawn(1, "/bin/sh", &["-c", "echo $$; exec sleep 100"]);
    c.until(|c, _| c.text().trim().parse::<i32>().is_ok());
    let pid: i32 = c.text().trim().parse().unwrap();

    c.send(ToHelper::Close { tab: 1 });
    let deadline = Instant::now() + WAIT;
    let status = loop {
        if let Some(status) = c.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "辅助进程没有退出");
        thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success());
    assert!(!alive(pid), "sleep 还活着");
}

/// 回归：关闭标签时 SIGHUP、SIGKILL 曾只发给 shell 及其进程组，开启了作业控制的前台程序
/// 在自己的进程组里收不到；忽略 SIGHUP 的程序在 shell 退出后成为孤儿并一直运行。
#[test]
fn closing_a_tab_also_ends_a_foreground_job_that_ignores_hangup() {
    let mut c = Client::start();
    let job = r#"$SIG{HUP} = "IGNORE"; $| = 1; print "$$\n"; sleep 100"#;
    c.spawn(1, "/bin/sh", &["-c", &format!("set -m; perl -e '{job}'")]);
    // 系统没有安装环境中指定的区域设置时 perl 会先输出警告，进程号在最后一行。
    let last = |c: &Client| c.text().trim().lines().last().map(str::to_owned);
    c.until(|c, _| last(c).is_some_and(|l| l.parse::<i32>().is_ok()));
    let pid: i32 = last(&c).unwrap().parse().unwrap();

    c.send(ToHelper::Close { tab: 1 });
    // 挂断之后过一段时间才发 SIGKILL；辅助进程要等它们全部退出才结束。
    let deadline = Instant::now() + WAIT + Duration::from_secs(2);
    let status = loop {
        if let Some(status) = c.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "辅助进程没有退出");
        thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success());
    assert!(!alive(pid), "忽略 SIGHUP 的前台作业还活着");
}

#[test]
fn history_comes_back_on_request() {
    let mut c = Client::start();
    c.spawn(
        1,
        "/bin/sh",
        &["-c", "for i in 1 2 3 4 5 6 7 8 9 10; do echo line$i; done"],
    );
    c.until_exit();
    c.send(ToHelper::History {
        tab: 1,
        id: 42,
        start: 0,
        end: 100,
    });
    let message = c.until(|_, m| matches!(m, FromHelper::History { .. }));
    let FromHelper::History {
        id, start, lines, ..
    } = message
    else {
        unreachable!()
    };
    assert_eq!((id, start), (42, 0));
    let text: Vec<&str> = lines.iter().map(Line::trimmed).collect();
    assert_eq!(text, ["line1", "line2", "line3", "line4", "line5"]);
    // 取输出时连屏幕上的行一起回来。
    c.send(ToHelper::Output {
        tab: 1,
        id: 43,
        start: 0,
        end: 10,
    });
    let message = c.until(|_, m| matches!(m, FromHelper::History { id: 43, .. }));
    let FromHelper::History { lines, .. } = message else {
        unreachable!()
    };
    assert_eq!(lines.len(), 10);
    assert_eq!(lines[9].trimmed(), "line10");
}

fn alive(pid: i32) -> bool {
    // 进程退出后可能留下僵尸进程（父进程是 sh 时由它回收）；kill(pid, 0) 返回失败说明进程
    // 已不存在。检查进程是否存在只能用 libc。
    #[allow(unsafe_code)]
    // SAFETY: 信号 0 只检查进程在不在，不发信号。
    let result = unsafe { libc::kill(pid, 0) };
    result == 0
}
