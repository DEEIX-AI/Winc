//! 引擎的测试：用内存里的假 agent 走协议，守的是权限请求的应答、取消与退出时的收尾、会话文件的
//! 内容、任务的占用，以及启动失败的分类。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use winc_config::Json;

use super::{Attention, Process, Refusal, Runner, Signal, Timing};
use crate::acp::UPDATE;
use crate::acp::{Status, StopReason};
use crate::catalog;
use crate::fake::Fake;
use crate::store::Store;
use crate::task::{Fail, Group, State, Task};
use crate::timeline::{Entry, Note, Outcome};

/// 初始化成功的应答。
const HELLO: &str =
    r#"{"protocolVersion":1,"agentCapabilities":{"loadSession":true},"authMethods":[]}"#;
/// 新建会话成功的应答。
const OPENED: &str = r#"{"sessionId":"ses_1","configOptions":[{"id":"model","name":"Model","category":"model","currentValue":"a","options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]}]}"#;
/// 权限请求按取消应答的结果。
const CANCELLED: &str = r#"{"outcome":{"outcome":"cancelled"}}"#;

/// 走得很快的等待时长。
fn timing() -> Timing {
    Timing {
        startup: Duration::from_millis(120),
        cancel: Duration::from_millis(60),
        idle: Duration::from_secs(60),
        save: Duration::from_secs(60),
    }
}

/// 一个只属于本测试的任务目录。
fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("winc-agent-{}", crate::store::fresh_id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 用假 agent 建一个驱动器，任务文件放在 `dir` 里。
fn make_runner(fake: &Fake, dir: &Path) -> Runner {
    let store = Store::open(Some(dir.to_path_buf()), Path::new("/p/project")).unwrap();
    let mut runner = Runner::new(store, Box::new(fake.launcher()), timing(), ("winc", "0"));
    runner.set_starts(catalog::starts(&BTreeMap::new()));
    runner
}

/// 发出第一条消息，走到「agent 正在处理」。
fn running(runner: &mut Runner, fake: &Fake, id: &str) {
    runner.prompt(id, "帮我看看 README").unwrap();
    runner.poll();
    fake.ok("initialize", HELLO);
    runner.poll();
    fake.ok("session/new", OPENED);
    runner.poll();
    assert_eq!(runner.task(id).unwrap().state, State::Running);
}

/// 让 agent 发来一次运行中的工具调用和它的权限请求 `request`。
fn ask(fake: &Fake, request: u64) {
    fake.send(&format!(
        r#"{{"jsonrpc":"2.0","method":"{UPDATE}","params":{{"sessionId":"ses_1","update":{{"sessionUpdate":"tool_call","toolCallId":"c1","title":"运行 cargo test","kind":"execute","status":"in_progress"}}}}}}"#
    ));
    fake.send(&format!(
        r#"{{"jsonrpc":"2.0","id":{request},"method":"session/request_permission","params":{{"sessionId":"ses_1","toolCall":{{"toolCallId":"c1","title":"运行 cargo test","kind":"execute","rawInput":{{"command":"cargo test"}}}},"options":[{{"optionId":"allow","name":"Allow once","kind":"allow_once"}},{{"optionId":"reject","name":"Reject","kind":"reject_once"}}]}}}}"#
    ));
}

/// 记录里最后一张权限请求卡片的标识。
fn token(task: &Task) -> String {
    task.timeline
        .entries()
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Ask(ask) => Some(ask.token.clone()),
            _ => None,
        })
        .expect("记录里有一张卡片")
}

/// 记录里那次工具调用的状态。
fn tool(task: &Task) -> Status {
    task.timeline
        .entries()
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Tool { tool, .. } => Some(tool.status),
            _ => None,
        })
        .expect("记录里有一次工具调用")
}

/// 记录的最后一个条目所记的一轮结束的原因。
fn stopped(task: &Task) -> StopReason {
    match task.timeline.entries().last() {
        Some(Entry::End(end)) => end.stop.clone(),
        other => panic!("最后一个条目应当是一轮的结束：{other:?}"),
    }
}

/// 解析一段 JSON。
fn json(text: &str) -> Json {
    Json::parse(text).expect("测试里的文字是 JSON")
}

/// 发消息后依次建立会话、发出消息；权限请求得到的就是用户选的那一个选项；一轮结束后任务原样存进
/// 文件。
#[test]
fn a_turn_with_a_permission_round_trip() {
    let dir = scratch();
    let fake = Fake::default();
    let mut runner = make_runner(&fake, &dir);
    let task = runner.create("claude", Path::new("/p/project")).unwrap();
    let id = task.id.clone();
    assert_eq!(runner.prompt(&id, "   "), Err(Refusal::Empty));
    assert_eq!(runner.prompt("no-such-task", "你好"), Err(Refusal::Unknown));

    runner.prompt(&id, "帮我看看 README\n第二行").unwrap();
    assert_eq!(runner.poll(), [Signal::List, Signal::Task(id.clone())]);
    let task = runner.task(&id).unwrap();
    assert_eq!(task.state, State::Starting);
    assert_eq!(task.title(), Some("帮我看看 README"));
    assert_eq!(runner.prompt(&id, "再来一条"), Err(Refusal::Busy));

    runner.poll();
    assert_eq!(
        fake.launches(),
        [("claude".to_owned(), PathBuf::from("/p/project"))]
    );

    fake.ok("initialize", HELLO);
    runner.poll();
    assert_eq!(fake.requests("session/new").len(), 1);
    fake.ok("session/new", OPENED);
    runner.poll();
    let prompt = fake.requests("session/prompt");
    assert_eq!(prompt.len(), 1);
    assert_eq!(
        prompt[0]
            .1
            .get("prompt")
            .and_then(Json::as_array)
            .and_then(|blocks| blocks[0].get("text"))
            .and_then(Json::as_str),
        Some("帮我看看 README\n第二行")
    );
    assert_eq!(runner.task(&id).unwrap().state, State::Running);

    // agent 没有在等待选择时，卡片上的点击对不上任何请求。
    assert!(!runner.answer(&id, "k1", Some(0)));
    fake.send(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ses_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"好的。"}}}}"#);
    ask(&fake, 41);
    assert_eq!(
        runner.poll(),
        [
            Signal::Attention(id.clone(), Attention::Permission),
            Signal::Task(id.clone())
        ]
    );
    assert_eq!(runner.task(&id).unwrap().group(), Group::Waiting);
    assert_eq!(tool(runner.task(&id).unwrap()), Status::InProgress);

    // 越界的选项按取消应答。
    let first = token(runner.task(&id).unwrap());
    assert!(runner.answer(&id, &first, Some(9)));
    assert_eq!(
        fake.responses(),
        [(Json::Number(41.0), Ok(json(CANCELLED)))]
    );
    ask(&fake, 42);
    runner.poll();
    let second = token(runner.task(&id).unwrap());
    assert_ne!(first, second);
    assert!(runner.answer(&id, &second, Some(0)));
    assert_eq!(
        fake.responses()[1],
        (
            Json::Number(42.0),
            Ok(json(
                r#"{"outcome":{"outcome":"selected","optionId":"allow"}}"#
            ))
        )
    );

    fake.ok("session/prompt", r#"{"stopReason":"end_turn"}"#);
    runner.poll();
    assert_eq!(runner.task(&id).unwrap().state, State::Ready);
    assert_eq!(stopped(runner.task(&id).unwrap()), StopReason::EndTurn);
    let saved = Store::open(Some(dir.clone()), Path::new("/p/project"))
        .unwrap()
        .load(&id)
        .unwrap();
    assert_eq!(saved, *runner.task(&id).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 取消一轮：挂起的权限请求按取消应答，agent 收到取消，没有结束的工具调用标成取消。agent 迟迟不停时
/// 结束进程，这一轮照样按取消收尾。
#[test]
fn cancelling_answers_pending_permissions_and_ends_the_turn() {
    let dir = scratch();
    let fake = Fake::default();
    let mut runner = make_runner(&fake, &dir);
    let id = runner.create("codex", Path::new("/p/project")).unwrap().id;
    running(&mut runner, &fake, &id);
    ask(&fake, 7);
    runner.poll();

    runner.cancel(&id);
    runner.poll();
    let task = runner.task(&id).unwrap();
    assert_eq!(task.state, State::Cancelling);
    assert_eq!(tool(task), Status::Cancelled);

    assert_eq!(fake.notices("session/cancel").len(), 1);
    assert_eq!(fake.responses(), [(Json::Number(7.0), Ok(json(CANCELLED)))]);
    assert!(
        runner.task(&id).unwrap().timeline.entries().iter().any(
            |entry| matches!(entry, Entry::Ask(ask) if ask.outcome == Some(Outcome::Cancelled))
        )
    );

    std::thread::sleep(timing().cancel + Duration::from_millis(30));
    runner.poll();
    assert!(fake.terminated());
    let task = runner.task(&id).unwrap();
    assert_eq!(task.state, State::Ready);
    assert_eq!(stopped(task), StopReason::Cancelled);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 启动失败各归各类：找不到程序、要先登录、迟迟不应答、处理中途进程退出。
#[test]
fn startup_failures_are_classified() {
    let dir = scratch();

    let mut real = Runner::new(
        Store::open(Some(dir.clone()), Path::new("/p/project")).unwrap(),
        Box::new(Process),
        timing(),
        ("winc", "0"),
    );
    real.set_starts(catalog::starts(&BTreeMap::from([(
        "opencode".to_owned(),
        vec!["winc-agent-no-such-program-7f3a".to_owned()],
    )])));
    let id = real.create("opencode", Path::new("/p/project")).unwrap().id;
    real.prompt(&id, "你好").unwrap();
    let signals = real.poll();
    assert_eq!(
        real.task(&id).unwrap().state,
        State::Failed {
            fail: Fail::Program,
            detail: "winc-agent-no-such-program-7f3a".to_owned()
        }
    );
    assert!(signals.contains(&Signal::Attention(id, Attention::Failed)));
    drop(real);

    let fake = Fake::default();
    let mut runner = make_runner(&fake, &dir);

    let id = runner.create("claude", Path::new("/p/project")).unwrap().id;
    runner.prompt(&id, "你好").unwrap();
    runner.poll();
    fake.err("initialize", -32000, "Not logged in");
    runner.poll();
    assert_eq!(
        runner.task(&id).unwrap().state,
        State::Failed {
            fail: Fail::Auth,
            detail: "Not logged in".to_owned()
        }
    );

    let id = runner.create("claude", Path::new("/p/project")).unwrap().id;
    runner.prompt(&id, "你好").unwrap();
    runner.poll();
    std::thread::sleep(timing().startup + Duration::from_millis(40));
    runner.poll();
    assert_eq!(
        runner.task(&id).unwrap().state,
        State::Failed {
            fail: Fail::Timeout,
            detail: String::new()
        }
    );
    assert!(fake.terminated());

    let id = runner.create("claude", Path::new("/p/project")).unwrap().id;
    running(&mut runner, &fake, &id);
    fake.exit(1);
    runner.poll();
    let task = runner.task(&id).unwrap();
    assert_eq!(
        task.state,
        State::Failed {
            fail: Fail::Exited,
            detail: "Code(1)".to_owned()
        }
    );
    assert_eq!(stopped(task), StopReason::Interrupted);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 退出时没有做完的轮次按中断记下并保存；任务被占用时别的窗口只能查看；重新打开后接着发消息会恢复
/// agent 一侧的会话。
#[test]
fn shutdown_interrupts_and_a_reopened_task_resumes() {
    let dir = scratch();
    let fake = Fake::default();
    let mut runner = make_runner(&fake, &dir);
    let id = runner.create("claude", Path::new("/p/project")).unwrap().id;
    running(&mut runner, &fake, &id);
    ask(&fake, 5);
    runner.poll();

    // 另一个窗口：任务被占用，只能查看。
    let other_fake = Fake::default();
    let mut other = make_runner(&other_fake, &dir);
    other.load();
    assert!(other.open(&id));
    assert!(other.task(&id).unwrap().elsewhere);
    assert_eq!(other.prompt(&id, "你好"), Err(Refusal::Elsewhere));
    runner.save(&id);
    other.shutdown();
    assert_eq!(
        runner.store.load(&id).unwrap().title(),
        runner.task(&id).unwrap().title()
    );
    drop(other);

    runner.shutdown();
    assert!(fake.terminated());
    assert_eq!(fake.responses(), [(Json::Number(5.0), Ok(json(CANCELLED)))]);
    let saved = Store::open(Some(dir.clone()), Path::new("/p/project"))
        .unwrap()
        .load(&id)
        .unwrap();
    assert_eq!(saved.state, State::Ready);
    assert_eq!(stopped(&saved), StopReason::Interrupted);
    drop(runner);

    // 重新打开：接着发消息时恢复会话。
    let again_fake = Fake::default();
    let mut again = make_runner(&again_fake, &dir);
    again.load();
    assert!(again.open(&id));
    assert!(!again.task(&id).unwrap().elsewhere);
    again.prompt(&id, "继续").unwrap();
    again.poll();
    again_fake.ok("initialize", HELLO);
    again.poll();
    let load = again_fake.requests("session/load");
    assert_eq!(load.len(), 1);
    assert_eq!(
        load[0].1.get("sessionId").and_then(Json::as_str),
        Some("ses_1")
    );
    again_fake.ok("session/load", r#"{}"#);
    again.poll();
    assert_eq!(again_fake.requests("session/prompt").len(), 1);
    assert_eq!(again.task(&id).unwrap().state, State::Running);
    let _ = std::fs::remove_dir_all(&dir);
}

/// agent 留不住保存的会话时新建会话，记录里有一条说明，等着的那条消息照常发出。
#[test]
fn a_session_the_agent_cannot_resume_is_restarted() {
    let dir = scratch();
    let fake = Fake::default();
    let mut runner = make_runner(&fake, &dir);
    let id = runner.create("claude", Path::new("/p/project")).unwrap().id;
    running(&mut runner, &fake, &id);
    fake.ok("session/prompt", r#"{"stopReason":"end_turn"}"#);
    runner.poll();
    runner.shutdown();
    drop(runner);

    let again_fake = Fake::default();
    let mut again = make_runner(&again_fake, &dir);
    again.load();
    assert!(again.open(&id));
    again.prompt(&id, "继续").unwrap();
    again.poll();
    again_fake.ok("initialize", HELLO);
    again.poll();
    again_fake.err("session/load", -32603, "unknown session");
    again.poll();
    assert_eq!(again_fake.requests("session/new").len(), 1);
    let task = again.task(&id).unwrap();
    assert!(task.timeline.entries().iter().any(|entry| matches!(
        entry,
        Entry::Note { note: Note::Restarted, detail } if detail == "unknown session"
    )));
    again_fake.ok("session/new", r#"{"sessionId":"ses_2","configOptions":[]}"#);
    again.poll();
    let prompt = again_fake.requests("session/prompt");
    assert_eq!(prompt.len(), 1);
    assert_eq!(
        prompt[0].1.get("sessionId").and_then(Json::as_str),
        Some("ses_2")
    );
    assert_eq!(again.task(&id).unwrap().state, State::Running);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 使用本机已登录的 agent，会发送一条真实消息。
#[test]
#[ignore = "需显式选择本机 agent，会使用模型额度"]
fn live() {
    let agent = std::env::var("WINC_TEST_AGENT").unwrap();
    let dir = scratch();
    let store = Store::open(Some(dir.clone()), &dir).unwrap();
    let mut r = Runner::new(store, Box::new(Process), Timing::default(), ("winc", "0"));
    r.set_starts(catalog::starts(&BTreeMap::new()));
    let id = r.create(&agent, &dir).unwrap().id;
    r.prompt(&id, "Reply only with OK. Do not use tools.")
        .unwrap();
    let start = std::time::Instant::now();
    loop {
        r.poll();
        let task = r.task(&id).unwrap();
        assert!(!task.timeline.pending());
        assert!(start.elapsed() < Duration::from_secs(360));
        match &task.state {
            State::Ready => {
                assert!(
                    task.timeline
                        .entries()
                        .iter()
                        .any(|e| matches!(e,Entry::Agent{text} if !text.trim().is_empty()))
                );
                break;
            }
            State::Failed { fail, detail } => panic!("{fail:?} {detail}"),
            _ => std::thread::sleep(Duration::from_millis(25)),
        }
    }
    r.shutdown();
    drop(r);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 用实际的启动器测试 ACP，不发送提示词。
#[test]
#[ignore = "需本机安装三个适配器及其运行环境"]
fn handshake() {
    let dir = scratch();
    let mut handles = Vec::new();
    for agent in ["claude", "codex", "opencode"] {
        let cwd = dir.join(agent);
        std::fs::create_dir_all(&cwd).unwrap();
        handles.push(std::thread::spawn(move || {
            let mut r = Runner::new(
                Store::open(Some(cwd.clone()), &cwd).unwrap(),
                Box::new(Process),
                Timing::default(),
                ("winc", "0"),
            );
            r.set_starts(catalog::starts(&BTreeMap::new()));
            let id = r.create(agent, &cwd).unwrap().id;
            r.launch(&id);
            let start = std::time::Instant::now();
            loop {
                r.poll();
                let task = r.task(&id).unwrap();
                if let Some(session) = &task.session {
                    println!("{agent} ok, {} config options", session.options.len());
                    break;
                }
                if let State::Failed { fail, detail } = &task.state {
                    panic!("{agent} {fail:?} {detail}");
                }
                assert!(start.elapsed() < Duration::from_secs(90), "{agent} timeout");
                std::thread::sleep(Duration::from_millis(30));
            }
            r.shutdown();
        }));
    }
    let results: Vec<_> = handles.into_iter().map(|h| h.join()).collect();
    let _ = std::fs::remove_dir_all(dir);
    assert!(results.iter().all(Result::is_ok));
}
