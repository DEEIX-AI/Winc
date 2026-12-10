//! 消息帧与服务器进程的测试，覆盖连续读写、错误的报头、截断的正文和进程的终止。

use super::*;

/// 验证连续两帧按 UTF-8 字节数分隔，读完后报告文件结束。
#[test]
fn sequential_frames_use_utf8_byte_length() {
    let mut frames = Vec::new();
    write(&mut frames, "\"文🙂\"").unwrap();
    write(&mut frames, "{}").unwrap();
    assert!(frames.starts_with(b"Content-Length: 9\r\n\r\n"));
    let mut reader = frames.as_slice();
    let mut body = Vec::new();
    assert!(matches!(
        read(&mut reader, &mut body).unwrap(),
        Frame::Message
    ));
    assert_eq!(body, "\"文🙂\"".as_bytes());
    assert!(matches!(
        read(&mut reader, &mut body).unwrap(),
        Frame::Message
    ));
    assert_eq!(body, b"{}");
    assert!(matches!(read(&mut reader, &mut body).unwrap(), Frame::End));
}

/// 验证缺少或重复长度、超出上限和正文截断均返回错误。
#[test]
fn invalid_and_truncated_frames_are_rejected() {
    for frame in [
        "Content-Length: 2\n\n{}",
        "Content-Type: application/vscode-jsonrpc\r\n\r\n{}",
        "Content-Length: +2\r\n\r\n{}",
        "Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
        "Content-Length: 67108865\r\n\r\n",
        "Content-Length: 5\r\n\r\n{}",
    ] {
        assert!(
            read(&mut frame.as_bytes(), &mut Vec::new()).is_err(),
            "{frame:?}"
        );
    }
    let header = format!("X: {}\r\nContent-Length: 2\r\n\r\n{{}}", "x".repeat(8192));
    assert!(read(&mut header.as_bytes(), &mut Vec::new()).is_err());
}

/// 正文超过上限的帧被读完并丢弃，之后的帧仍可读取；超限的帧不完整时返回错误。
#[test]
fn oversized_frames_are_skipped_and_the_next_frame_is_read() {
    let mut frames = b"Content-Length: 5\r\n\r\nhello".to_vec();
    write(&mut frames, "{}").unwrap();
    let mut reader = frames.as_slice();
    let mut body = Vec::new();
    assert!(matches!(
        read_limited(&mut reader, &mut body, 4).unwrap(),
        Frame::Skipped(5)
    ));
    assert!(matches!(
        read_limited(&mut reader, &mut body, 4).unwrap(),
        Frame::Message
    ));
    assert_eq!(body, b"{}");
    let truncated = b"Content-Length: 5\r\n\r\nhell";
    assert!(read_limited(&mut truncated.as_slice(), &mut body, 4).is_err());
}

/// 缓冲区按实际到达的字节增长，不按声明的长度预先分配；读过大消息后，下一帧前释放多余容量。
#[test]
fn body_capacity_follows_the_bytes_that_arrived() {
    let mut body = Vec::new();
    let truncated = b"Content-Length: 50000000\r\n\r\n{}";
    assert!(read(&mut truncated.as_slice(), &mut body).is_err());
    assert!(body.capacity() < 1 << 20, "{}", body.capacity());

    let mut frames = Vec::new();
    write(
        &mut frames,
        &format!("\"{}\"", "x".repeat(4 * RETAINED_BODY)),
    )
    .unwrap();
    write(&mut frames, "{}").unwrap();
    let mut reader = frames.as_slice();
    assert!(matches!(
        read(&mut reader, &mut body).unwrap(),
        Frame::Message
    ));
    assert!(body.capacity() > RETAINED_BODY);
    assert!(matches!(
        read(&mut reader, &mut body).unwrap(),
        Frame::Message
    ));
    assert_eq!(body, b"{}");
    assert!(body.capacity() <= RETAINED_BODY, "{}", body.capacity());
}

/// 等待子进程管道关闭的测试时限（5 秒）。
///
/// 为线程调度留出时间。测试中的子进程未被终止时 30 秒后才退出，时限远小于此。
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// 断言管道的写入端在时限内全部关闭，即持有它的进程都已结束。
fn assert_closes(mut pipe: impl Read + Send + 'static) {
    let (done, closed) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = io::copy(&mut pipe, &mut io::sink());
        let _ = done.send(());
    });
    assert!(closed.recv_timeout(CLOSE_WAIT).is_ok());
}

/// 组长已回收时，只在组号没有对应进程时向进程组发信号；组号对应的进程存在时不发信号。
#[cfg(unix)]
#[test]
fn reaped_leader_group_is_signaled_only_while_its_pid_is_unused() {
    let mut process = Process::spawn(Command::new("sh").args(["-c", "sleep 30 & exit 0"])).unwrap();
    let stdout = process.0.stdout.take().unwrap();
    let group = libc::pid_t::try_from(process.0.id()).unwrap();
    assert!(process.0.wait().unwrap().success());
    assert!(may_signal_group(group, true));
    assert!(may_signal_group(group, false));
    // 测试进程自身存在，用它的进程号代表已被新进程占用的组号。
    let taken = libc::pid_t::try_from(std::process::id()).unwrap();
    assert!(!may_signal_group(taken, true));
    drop(process);
    assert_closes(stdout);
}

/// 终止经命令解释器启动的服务器时，一并结束解释器启动的进程。
#[test]
fn killing_a_server_kills_the_processes_it_started() {
    #[cfg(unix)]
    let mut command = Command::new("sh");
    // 子进程先在后台启动再输出：读到输出时子进程已经存在。先输出再启动时，终止信号可能恰好
    // 赶上创建子进程，新进程收不到发给进程组的信号。
    #[cfg(unix)]
    command.args(["-c", "sleep 30 & echo ready; wait"]);
    #[cfg(windows)]
    let mut command = Command::new("cmd");
    // 服务器启动后才放入作业对象。第一个 `ping` 间隔 1 秒发两次请求，期间完成放入，
    // 第二个 `ping` 因而在作业对象中启动；第一个的输出丢弃，读到的输出来自第二个。
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(
        command.arg("/C"),
        "ping -n 2 127.0.0.1 >nul & ping -n 30 127.0.0.1",
    );
    let mut process = Process::spawn(&mut command).unwrap();
    let mut stdout = process.0.stdout.take().unwrap();
    // 读到输出后再终止，此时解释器已经启动了子进程。
    assert!(stdout.read(&mut [0; 64]).unwrap() > 0);
    process.kill();
    assert_closes(stdout);
    let _ = process.0.wait();
}
