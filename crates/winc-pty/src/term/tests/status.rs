//! 程序状态协议（OSC 7501）的测试：功能查询、报告的解析与丢弃、记录的层级与生命周期。

use super::*;
use crate::protocol::{ProgramStatus, StatusKind, StatusState};

/// 喂进一条报告（正文 `body`），返回发给主程序的状态；没有变化时为 `None`。
fn report(t: &mut Terminal, body: &str) -> Option<Option<ProgramStatus>> {
    feed(t, &format!("\x1b]7501;{body}\x1b\\"));
    t.take_events().into_iter().find_map(|e| match e {
        Event::Status(status) => Some(status),
        _ => None,
    })
}

/// 功能查询得到支持的全部状态；报告按最要紧的一条汇总，`msg` 解开 base64，`kind`、`progress`
/// 只在相应状态下保留；不合规的报告整条丢弃。
#[test]
fn reports_are_parsed_and_summarized() {
    let mut t = term(20, 5);
    feed(&mut t, "\x1b]7501;?\x07");
    let reply = String::from_utf8(t.take_responses()).unwrap();
    assert!(reply.starts_with("\x1b]7501;?:states=idle,working,done,blocked,error:kinds="));

    let msg = base64_encode("Apply 3?".as_bytes());
    let blocked = report(
        &mut t,
        &format!("state=blocked:id=ask:kind=permission:app=tf:msg={msg}"),
    );
    assert_eq!(
        blocked,
        Some(Some(ProgramStatus {
            state: StatusState::Blocked,
            kind: Some(StatusKind::Permission),
            progress: None,
            app: Some("tf".into()),
            title: None,
            msg: Some("Apply 3?".into()),
        }))
    );
    // 运行中的记录不比等用户处理的要紧；`kind` 只随等用户处理保留。
    assert_eq!(
        report(&mut t, "state=working:id=a:progress=0042:kind=auth"),
        None
    );
    let working = report(&mut t, "state=clear:id=ask").unwrap().unwrap();
    assert_eq!(
        (working.state, working.progress, working.kind),
        (StatusState::Working, Some(42), None)
    );
    for bad in [
        "state=done:msg=@@@@",
        "state=done:id=a//b",
        "state=done:id=a b",
        "state=nope",
        "kind=auth",
        &format!("state=done:msg={}", base64_encode(b"a\nb")),
        &format!("state=done:app={}", "x".repeat(33)),
    ] {
        assert_eq!(report(&mut t, bad), None, "{bad}");
    }
}

/// 子记录没写 `app` 时取上层的；`clear` 删掉记录和它下面的记录；新的提示符、进程退出去掉运行中
/// 和等用户处理的记录，已完成的留着；终端复位去掉全部记录。
#[test]
fn records_nest_and_end_with_the_process() {
    let mut t = term(20, 5);
    report(&mut t, "state=idle:app=agent");
    let sub = report(&mut t, "state=working:id=task/1").unwrap().unwrap();
    assert_eq!(sub.app.as_deref(), Some("agent"));
    let idle = report(&mut t, "state=clear:id=task").unwrap().unwrap();
    assert_eq!(idle.state, StatusState::Idle);

    report(&mut t, "state=done:id=build");
    report(&mut t, "state=blocked:id=ask");
    feed(&mut t, "\x1b]133;A\x07");
    let after = t.take_events().into_iter().find_map(|e| match e {
        Event::Status(status) => status,
        _ => None,
    });
    assert_eq!(after.map(|s| s.state), Some(StatusState::Done));
    report(&mut t, "state=working:id=again");
    t.process_exited();
    assert!(
        t.take_events()
            .iter()
            .any(|e| matches!(e, Event::Status(Some(s)) if s.state == StatusState::Done))
    );
    feed(&mut t, "\x1bc");
    assert!(t.take_events().contains(&Event::Status(None)));
}
