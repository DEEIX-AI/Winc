//! 测试用的 agent：不启动进程，消息都在内存里。
//!
//! 测试持有一个 [`Fake`]，从中取出客户端发出的请求与应答，也经它替 agent 应答、发通知、报告退出。

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use winc_config::Json;
use winc_lsp::Ended;

use super::catalog::Start;
use super::engine::{Launcher, Wake};
use super::rpc::{Arrival, Link, Message};
use super::task::Fail;

type Reply = (Json, Result<Json, (i64, String)>);

/// agent 一侧的状态，测试与连接各持一份。
#[derive(Default)]
struct Core {
    /// 客户端发来的请求：(连接号, 编号, 方法, 参数)。
    requests: Vec<(u64, u64, String, Json)>,
    /// 客户端发来的通知：(方法, 参数)。
    notices: Vec<(String, Json)>,
    /// 客户端对 agent 请求的应答：(请求编号, 结果)。
    responses: Vec<Reply>,
    /// 等待各连接取走的项。
    arrivals: HashMap<u64, VecDeque<Arrival>>,
    /// 下一个请求编号。
    next: u64,
    /// 下一个连接号。
    next_link: u64,
    /// 最近一次启动的连接号。
    last_link: Option<u64>,
    /// 启动的情况：(agent 的标识, 工作目录)。
    launches: Vec<(String, PathBuf)>,
    /// 客户端的唤醒回调。
    wake: Option<Wake>,
    /// 是否被终止过。
    terminated: bool,
    /// 是否已经退出。
    exited: bool,
}

/// 内存里的一个假 agent。
#[derive(Clone, Default)]
pub(crate) struct Fake {
    core: Arc<Mutex<Core>>,
}

impl Fake {
    /// 用这个假 agent 启动的启动器。
    pub(crate) fn launcher(&self) -> FakeLauncher {
        FakeLauncher { fake: self.clone() }
    }

    fn with<T>(&self, edit: impl FnOnce(&mut Core) -> T) -> T {
        let mut core = self.core.lock().unwrap_or_else(PoisonError::into_inner);
        edit(&mut core)
    }

    /// 启动的情况：agent 的标识与工作目录。
    pub(crate) fn launches(&self) -> Vec<(String, PathBuf)> {
        self.with(|core| core.launches.clone())
    }

    /// 进程是否被终止过。
    pub(crate) fn terminated(&self) -> bool {
        self.with(|core| core.terminated)
    }

    /// 客户端发来的 `method` 请求：(编号, 参数)，按发出的顺序。
    pub(crate) fn requests(&self, method: &str) -> Vec<(u64, Json)> {
        self.with(|core| {
            core.requests
                .iter()
                .filter(|(_, _, sent, _)| sent == method)
                .map(|(_, id, _, params)| (*id, params.clone()))
                .collect()
        })
    }

    /// 客户端发来的 `method` 通知的参数，按发出的顺序。
    pub(crate) fn notices(&self, method: &str) -> Vec<Json> {
        self.with(|core| {
            core.notices
                .iter()
                .filter(|(sent, _)| sent == method)
                .map(|(_, params)| params.clone())
                .collect()
        })
    }

    /// 客户端对 agent 请求的应答：(请求编号, 结果或错误)。
    pub(crate) fn responses(&self) -> Vec<Reply> {
        self.with(|core| core.responses.clone())
    }

    /// agent 发来一条消息，`text` 是它的原文。
    pub(crate) fn send(&self, text: &str) {
        let message = super::rpc::parse(text).expect("测试里的消息都是请求、通知或应答");
        let link = self.last_link();
        self.deliver(link, Arrival::Message(message));
    }

    /// 以成功的结果应答最近一次 `method` 请求，`result` 是结果的原文。
    pub(crate) fn ok(&self, method: &str, result: &str) {
        let (link, id) = self.last_request(method);
        let result = Json::parse(result).expect("测试里的结果是 JSON");
        self.deliver(
            link,
            Arrival::Message(Message::Response {
                id: Json::Number(id as f64),
                result,
                error: None,
            }),
        );
    }

    /// 以错误应答最近一次 `method` 请求。
    pub(crate) fn err(&self, method: &str, code: i64, message: &str) {
        let (link, id) = self.last_request(method);
        self.deliver(
            link,
            Arrival::Message(Message::Response {
                id: Json::Number(id as f64),
                result: Json::Null,
                error: Some(super::rpc::RpcError {
                    code,
                    message: message.to_owned(),
                }),
            }),
        );
    }

    /// 进程以退出码 `code` 退出。
    pub(crate) fn exit(&self, code: i32) {
        self.with(|core| core.exited = true);
        let link = self.last_link();
        self.deliver(link, Arrival::Exited(Ended::Code(code)));
    }

    /// 最近一次启动的连接。
    fn last_link(&self) -> u64 {
        self.with(|core| core.last_link.expect("客户端还没有启动连接"))
    }

    /// 最近一次 `method` 请求所在的连接和请求编号。
    fn last_request(&self, method: &str) -> (u64, u64) {
        self.with(|core| {
            core.requests
                .iter()
                .rev()
                .find(|(_, _, sent, _)| sent == method)
                .map(|(link, id, _, _)| (*link, *id))
                .unwrap_or_else(|| panic!("客户端还没有发出 {method}"))
        })
    }

    /// 向连接 `link` 交出一项并唤醒客户端。
    fn deliver(&self, link: u64, arrival: Arrival) {
        let wake = self.with(|core| {
            core.arrivals.entry(link).or_default().push_back(arrival);
            core.wake.clone()
        });
        if let Some(wake) = wake {
            wake();
        }
    }
}

/// 用假 agent 启动的启动器。
pub(crate) struct FakeLauncher {
    fake: Fake,
}

impl Launcher for FakeLauncher {
    fn launch(
        &self,
        start: &Start,
        cwd: &Path,
        wake: Wake,
    ) -> Result<Box<dyn Link>, (Fail, String)> {
        let link = self.fake.with(|core| {
            core.launches
                .push((start.agent.id.to_owned(), cwd.to_path_buf()));
            core.wake = Some(wake);
            let link = core.next_link;
            core.next_link += 1;
            core.last_link = Some(link);
            link
        });
        Ok(Box::new(FakeLink {
            fake: self.fake.clone(),
            link,
        }))
    }
}

/// 假 agent 一侧的连接。
struct FakeLink {
    fake: Fake,
    link: u64,
}

impl Link for FakeLink {
    fn request(&mut self, method: &str, params: &Json) -> Option<u64> {
        let link = self.link;
        self.fake.with(|core| {
            core.next += 1;
            let id = core.next;
            core.requests
                .push((link, id, method.to_owned(), params.clone()));
            Some(id)
        })
    }

    fn notify(&mut self, method: &str, params: &Json) -> bool {
        self.fake
            .with(|core| core.notices.push((method.to_owned(), params.clone())));
        true
    }

    fn respond(&mut self, id: &Json, result: &Json) -> bool {
        self.fake
            .with(|core| core.responses.push((id.clone(), Ok(result.clone()))));
        true
    }

    fn reject(&mut self, id: &Json, code: i64, message: &str) -> bool {
        self.fake.with(|core| {
            core.responses
                .push((id.clone(), Err((code, message.to_owned()))));
        });
        true
    }

    fn drain(&mut self, out: &mut Vec<Arrival>) {
        let link = self.link;
        self.fake.with(|core| {
            if let Some(arrivals) = core.arrivals.get_mut(&link) {
                out.extend(arrivals.drain(..));
            }
        });
    }

    fn ended(&self) -> bool {
        self.fake.with(|core| core.exited)
    }

    fn terminate(&self) {
        self.fake.with(|core| core.terminated = true);
    }

    fn stderr_tail(&self) -> String {
        String::new()
    }
}
