//! 协议的推进：发消息、启动 agent、建立会话、处理 agent 发来的消息、收尾一轮。
//!
//! 任务只经这里改变与 agent 有关的状态。凡是让一轮提前结束的地方（取消、进程退出、启动失败、
//! 退出），挂起的权限请求一律按取消应答，没有结束的工具调用标成已取消。

use std::time::Instant;

use winc_config::Json;
use winc_lsp::Ended;

use super::{Attention, Fail, Live, Runner, Signal, State, Waiting, now_ms, title};
use crate::acp::{
    self, ConfigOption, Negotiated, PermissionOption, StopReason, ToolKind, ToolUpdate, Update,
};
use crate::rpc::{Arrival, Message, RpcError};
use crate::task::{Session, Turn};
use crate::timeline::{Ask, Entry, Note, Outcome, TurnEnd};

/// 客户端不支持 agent 发来的请求时应答的错误码（JSON-RPC 的 method not found）。
const METHOD_NOT_FOUND: i64 = -32601;
/// 失败原因里保留的细节最多这么多个字符。
const MAX_DETAIL: usize = 2000;

/// ACP 没有通用的按轮回退接口，只把保留的近期问答文字作为上下文。
fn with_history(entries: &[Entry], prompt: &str) -> String {
    let mut recent = Vec::new();
    let mut room = 64 * 1024;
    for entry in entries.iter().rev() {
        let (role, text) = match entry {
            Entry::User { text, .. } => ("user", text),
            Entry::Agent { text } => ("assistant", text),
            _ => continue,
        };
        if room == 0 {
            break;
        }
        let text = &text[text.ceil_char_boundary(text.len().saturating_sub(room))..];
        room = room.saturating_sub(text.len() + 16);
        recent.push(format!("{role}: {text}"));
    }
    if recent.is_empty() {
        return prompt.to_owned();
    }
    recent.reverse();
    format!(
        "Previous conversation (context only):\n{}\n\nCurrent user message:\n{prompt}",
        recent.join("\n")
    )
}

impl Runner {
    /// 用户发了一条消息：先记进记录，再交给已经建立的会话，或者为此启动 agent。
    pub(super) fn begin(&mut self, id: &str, text: &str) {
        let now = now_ms();
        let Some(task) = self.tasks.get_mut(id) else {
            return;
        };
        task.timeline.user(text.to_owned(), now);
        task.title.get_or_insert_with(|| title(text));
        task.turn = Some(Turn {
            started: now,
            edited: false,
        });
        task.updated = now;
        self.touch(id);
        self.save(id);
        let running = self.links.contains_key(id);
        if running {
            self.send_prompt(id, text);
        } else {
            if let Some(task) = self.tasks.get_mut(id) {
                task.state = State::Starting;
            }
            self.launch(id);
        }
        self.list_dirty = true;
    }

    /// 用户要求停止：取消当前的一轮，或者中止还在进行的启动。
    pub(super) fn stop(&mut self, id: &str) {
        let Some(task) = self.tasks.get_mut(id) else {
            return;
        };
        match task.state {
            State::Running => {
                task.state = State::Cancelling;
                task.timeline.cancel_open_tools();
                let unanswered = task.timeline.unanswered().collect::<Vec<_>>();
                for at in unanswered {
                    task.timeline.resolve(at, Outcome::Cancelled);
                }
                let session = task.session.as_ref().map(|session| session.id.clone());
                self.touch(id);
                if let Some(live) = self.links.get_mut(id) {
                    for (_, request) in live.asks.drain(..) {
                        live.link.respond(&request, &acp::permission(None));
                    }
                    if let Some(session) = &session {
                        live.link.notify(acp::CANCEL, &acp::cancel(session));
                    }
                    live.cancel_at = Some(Instant::now());
                }
            }
            State::Starting => {
                self.images.remove(id);
                self.list_dirty = true;
                if self.pending_forks.remove(id).is_some() {
                    let now = now_ms();
                    if let Some(task) = self.tasks.get_mut(id) {
                        task.state = State::Ready;
                        task.updated = now;
                    }
                    self.touch(id);
                    self.save(id);
                    self.drop_link(id);
                    return;
                }
                let now = now_ms();
                if let Some(task) = self.tasks.get_mut(id) {
                    let started = task.turn.take().map_or(now, |turn| turn.started);
                    task.timeline.end(TurnEnd {
                        started,
                        ended: now,
                        stop: StopReason::Cancelled,
                    });
                    task.state = State::Ready;
                    task.updated = now;
                }
                self.touch(id);
                self.save(id);
                self.drop_link(id);
            }
            State::Ready | State::Cancelling | State::Failed { .. } => {}
        }
    }

    /// 用户在权限请求 `token` 的卡片上选了第 `option` 个选项；`None` 表示按取消应答。请求已经不在
    /// 等待时什么都不做，返回假。
    pub fn answer(&mut self, id: &str, token: &str, option: Option<usize>) -> bool {
        let pending = self
            .links
            .get(id)
            .and_then(|live| live.asks.iter().position(|(own, _)| own == token));
        let card = self.task(id).and_then(|task| {
            task.timeline
                .entries()
                .iter()
                .position(|entry| matches!(entry, Entry::Ask(ask) if ask.token == token && ask.outcome.is_none()))
        });
        let (Some(pending), Some(card)) = (pending, card) else {
            return false;
        };
        let chosen = option.and_then(|option| {
            match self
                .task(id)
                .and_then(|task| task.timeline.entries().get(card))
            {
                Some(Entry::Ask(ask)) => ask.options.get(option).cloned(),
                _ => None,
            }
        });
        let Some(live) = self.links.get_mut(id) else {
            return false;
        };
        let (_, request) = live.asks.remove(pending);
        let outcome = acp::permission(chosen.as_ref().map(|option| option.id.as_str()));
        let sent = live.link.respond(&request, &outcome);
        if let Some(task) = self.tasks.get_mut(id) {
            let outcome = chosen.map_or(Outcome::Cancelled, Outcome::Chosen);
            task.timeline.resolve(card, outcome);
            self.list_dirty = true;
        }
        self.touch(id);
        sent
    }

    /// 设置会话的一个配置选项，例如模型、推理档位、权限模式。
    ///
    /// agent 没有在运行时只记下这个选择：会话建立后，与 agent 报告的当前值不同的选择会被补发。
    /// 没有这个选项，或 `value` 不在它的取值里时返回假。
    pub fn choose(&mut self, id: &str, config: &str, value: &str) -> bool {
        let known = self.task(id).and_then(|task| {
            let session = task.session.as_ref()?;
            let option = session.options.iter().find(|option| option.id == config)?;
            Some((session.id.clone(), option.clone()))
        });
        let Some((session, option)) = known else {
            return false;
        };
        if !option.values.iter().any(|choice| choice.value == value) {
            return false;
        }
        if let Some(task) = self.tasks.get_mut(id)
            && let Some(current) = task
                .session
                .as_mut()
                .and_then(|session| session.options.iter_mut().find(|own| own.id == config))
                .map(|own| &mut own.current)
        {
            *current = Some(value.to_owned());
        }
        let params = match (option.legacy, config) {
            (true, "model") => (acp::SET_MODEL, acp::model(&session, value)),
            (true, "mode") => (acp::SET_MODE, acp::mode(&session, value)),
            _ => (acp::SET_CONFIG, acp::config(&session, config, value)),
        };
        let live = self.links.get_mut(id);
        let sent = match live {
            // agent 没有在运行：选择已经记下，会话建立后补发。会话还在建立时同样如此。
            None => true,
            Some(live) if settling(live) => true,
            Some(live) => match live.link.request(params.0, &params.1) {
                Some(request) => {
                    live.waiting.push((request, Waiting::Config));
                    true
                }
                None => false,
            },
        };
        self.touch(id);
        sent
    }

    /// 处理连接上取到的一项。
    pub(super) fn arrived(&mut self, id: &str, arrival: Arrival) {
        let message = match arrival {
            Arrival::Message(message) => message,
            Arrival::Skipped(_) => return self.note(id, Note::Oversized, String::new()),
            Arrival::Exited(ended) => return self.disconnected(id, ended),
        };
        if let Message::Response {
            id: request,
            result,
            error,
        } = &message
        {
            return self.replied(id, request.clone(), result.clone(), error.clone());
        }
        // 恢复会话之后 agent 会把历史重发一遍，这些更新不并进记录。
        if matches!(message, Message::Notice { .. }) && self.links.get(id).is_some_and(settling) {
            return;
        }
        let session = self
            .tasks
            .get(id)
            .and_then(|task| task.session.as_ref())
            .map(|session| session.id.as_str());
        match acp::meaning(&message, session) {
            acp::Meaning::Ignored => {}
            acp::Meaning::Update(update) => self.updated(id, &update),
            acp::Meaning::Permission {
                id: request,
                tool,
                options,
            } => {
                self.asked(id, request.clone(), tool, options);
            }
            acp::Meaning::Unsupported {
                id: request,
                method,
            } => {
                if let Some(live) = self.links.get_mut(id) {
                    live.link.reject(&request, METHOD_NOT_FOUND, &method);
                }
            }
        }
    }

    /// agent 应答了一个请求。
    fn replied(&mut self, id: &str, request: Json, result: Json, error: Option<RpcError>) {
        let Some(number) = request.as_number() else {
            return;
        };
        let kind = self.links.get_mut(id).and_then(|live| {
            let at = live
                .waiting
                .iter()
                .position(|(sent, _)| *sent as f64 == number)?;
            Some(live.waiting.remove(at).1)
        });
        let Some(kind) = kind else {
            return;
        };
        let protocol = |result: &Json| clip(&result.compact());
        match kind {
            Waiting::Initialize => match error {
                Some(error) => self.fail(
                    id,
                    if acp::auth_required(&error) {
                        Fail::Auth
                    } else {
                        Fail::Protocol
                    },
                    error.message,
                ),
                None => match acp::negotiated(&result) {
                    Some(negotiated) => self.open_session(id, &negotiated),
                    None => self.fail(id, Fail::Protocol, protocol(&result)),
                },
            },
            Waiting::Resume => match (
                error,
                acp::session(&result).or_else(|| {
                    result.as_object()?;
                    let old = self.task(id)?.session.as_ref()?;
                    Some((old.id.clone(), old.options.clone()))
                }),
            ) {
                (Some(error), _) if acp::auth_required(&error) => {
                    self.fail(id, Fail::Auth, error.message)
                }
                (Some(error), _) => {
                    // agent 那边留不住这个会话：新建一个，并在记录里说明。
                    self.note(id, Note::Restarted, error.message);
                    self.request_session(id, false);
                }
                (None, Some((session, options))) => {
                    self.session_ready(id, session, options, false);
                }
                (None, None) => self.fail(id, Fail::Protocol, protocol(&result)),
            },
            Waiting::Fork => {
                self.pending_forks.remove(id);
                match (error, acp::session(&result)) {
                    (Some(error), _) => self.fail(
                        id,
                        if acp::auth_required(&error) {
                            Fail::Auth
                        } else {
                            Fail::Session
                        },
                        error.message,
                    ),
                    (None, Some((session, options))) => {
                        self.session_ready(id, session, options, true);
                    }
                    (None, None) => self.fail(id, Fail::Protocol, protocol(&result)),
                }
            }
            Waiting::Session => match (error, acp::session(&result)) {
                (Some(error), _) => self.fail(
                    id,
                    if acp::auth_required(&error) {
                        Fail::Auth
                    } else {
                        Fail::Session
                    },
                    error.message,
                ),
                (None, Some((session, options))) => {
                    self.session_ready(id, session, options, false);
                }
                (None, None) => self.fail(id, Fail::Protocol, protocol(&result)),
            },
            Waiting::Prompt => self.turn_ended(id, acp::stop(&result), error),
            Waiting::Config => {}
        }
    }

    /// 启动 agent 并发出 `initialize`。
    pub(super) fn launch(&mut self, id: &str) {
        let Some(task) = self.tasks.get_mut(id) else {
            return;
        };
        task.commands.clear();
        let Some(start) = self.starts.get(&task.agent) else {
            let agent = task.agent.clone();
            return self.fail(id, Fail::Missing, agent);
        };
        let cwd = task.cwd.clone();
        let launched = self.launcher.launch(start, &cwd, self.wake.clone());
        match launched {
            Ok(link) => {
                let mut live = Live::new(link);
                let params = acp::initialize(&self.client.0, &self.client.1);
                match live.link.request(acp::INITIALIZE, &params) {
                    Some(request) => {
                        live.waiting.push((request, Waiting::Initialize));
                        self.links.insert(id.to_owned(), live);
                    }
                    None => self.fail(id, Fail::Launch, String::new()),
                }
            }
            Err((fail, detail)) => self.fail(id, fail, detail),
        }
    }

    /// `initialize` 成功：等待分叉的新任务直接发出 `session/fork`；其余任务有保存的会话、
    /// agent 又能恢复时就恢复它，否则新建。
    fn open_session(&mut self, id: &str, negotiated: &Negotiated) {
        let pending = self.pending_forks.get(id).cloned();
        let saved = if negotiated.load_session {
            self.tasks
                .get(id)
                .filter(|task| task.restart_at.is_none())
                .and_then(|task| task.session.as_ref())
                .map(|session| session.id.clone())
        } else {
            None
        };
        if let Some(live) = self.links.get_mut(id) {
            live.resumable = negotiated.load_session;
            live.fork_session = negotiated.fork_session;
            live.about = negotiated.about.clone();
        }
        if let Some(source) = pending {
            if !negotiated.fork_session {
                self.pending_forks.remove(id);
                return self.fail(id, Fail::Session, "session/fork unsupported".to_owned());
            }
            let Some(cwd) = self
                .tasks
                .get(id)
                .map(|task| task.cwd.to_string_lossy().into_owned())
            else {
                return;
            };
            let params = acp::fork_session(&cwd, &source);
            let Some(live) = self.links.get_mut(id) else {
                return;
            };
            match live.link.request(acp::FORK_SESSION, &params) {
                Some(request) => {
                    live.waiting.push((request, Waiting::Fork));
                }
                None => self.fail(id, Fail::Exited, String::new()),
            }
            return;
        }
        self.request_session(id, saved.is_some());
    }

    /// 发出 `session/load` 或 `session/new`。
    fn request_session(&mut self, id: &str, resume: bool) {
        let (method, params, kind) = match self.tasks.get(id) {
            Some(task) if resume => {
                let cwd = task.cwd.to_string_lossy().into_owned();
                match task.session.as_ref() {
                    Some(session) => (
                        acp::LOAD_SESSION,
                        acp::load_session(&cwd, &session.id),
                        Waiting::Resume,
                    ),
                    None => (acp::NEW_SESSION, acp::new_session(&cwd), Waiting::Session),
                }
            }
            Some(task) => (
                acp::NEW_SESSION,
                acp::new_session(&task.cwd.to_string_lossy()),
                Waiting::Session,
            ),
            None => return,
        };

        let Some(live) = self.links.get_mut(id) else {
            return;
        };
        match live.link.request(method, &params) {
            Some(request) => {
                live.waiting.push((request, kind));
            }
            None => self.fail(id, Fail::Exited, String::new()),
        }
    }

    /// 会话建立了：记下编号与配置选项，补发用户在 agent 没有运行时做的选择，再发出等着的那条消息。
    /// `fork` 为真时这是分叉出的新任务：没有等着发送的消息，建立后直接可以继续。
    fn session_ready(&mut self, id: &str, session: String, options: Vec<ConfigOption>, fork: bool) {
        let wanted: Vec<(String, String)> = self
            .tasks
            .get(id)
            .and_then(|task| task.session.as_ref())
            .map(|old| {
                old.options
                    .iter()
                    .filter_map(|option| {
                        option
                            .current
                            .clone()
                            .map(|value| (option.id.clone(), value))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (about, fork_capable) = self
            .links
            .get_mut(id)
            .map(|live| (live.about.take(), live.fork_session))
            .unwrap_or((None, false));
        let waiting = self
            .tasks
            .get(id)
            .is_some_and(|task| task.state == State::Starting);
        if let Some(task) = self.tasks.get_mut(id) {
            task.session = Some(Session {
                id: session,
                about,
                options,
                fork: fork_capable,
            });
            if fork {
                task.state = State::Ready;
            }
            task.updated = now_ms();
        }
        for (config, value) in wanted {
            let current = self
                .task(id)
                .and_then(|task| task.session.as_ref())
                .and_then(|session| session.options.iter().find(|option| option.id == config))
                .and_then(|option| option.current.clone());
            if current.as_deref() != Some(value.as_str()) {
                self.choose(id, &config, &value);
            }
        }

        if let Some(live) = self.links.get_mut(id) {
            live.idle_since = Some(Instant::now());
        }
        let text = self.tasks.get(id).and_then(|task| {
            task.timeline
                .entries()
                .iter()
                .rev()
                .find_map(|entry| match entry {
                    Entry::User { text, .. } => Some(text.clone()),
                    _ => None,
                })
        });
        if !fork
            && waiting
            && let Some(text) = text
        {
            let replay = self.tasks.get(id).and_then(|task| {
                let at = task.restart_at?;
                Some(with_history(task.timeline.entries().get(..at)?, &text))
            });
            if let Some(body) = &replay
                && body != &text
                && let Some(live) = self.links.get_mut(id)
            {
                live.replay_prompt = Some(body.clone());
            }
            self.send_prompt(id, replay.as_deref().unwrap_or(&text));
            if replay.is_some()
                && let Some(task) = self.tasks.get_mut(id)
                && task.state == State::Running
            {
                task.restart_at = None;
                self.save(id);
            }
        }
        self.touch(id);
        if fork {
            self.list_dirty = true;
            self.save(id);
        }
    }

    /// 发出 `session/prompt`，这一轮开始。
    fn send_prompt(&mut self, id: &str, text: &str) {
        let Some(session) = self
            .tasks
            .get(id)
            .and_then(|task| task.session.as_ref())
            .map(|session| session.id.clone())
        else {
            return self.fail(id, Fail::Session, String::new());
        };
        let Some(live) = self.links.get_mut(id) else {
            return;
        };
        let mut params = acp::prompt(&session, text);
        if let Some(images) = self.images.remove(id)
            && let Json::Object(fields) = &mut params
            && let Some(Json::Array(blocks)) = fields.get_mut("prompt")
        {
            blocks.extend(images);
        }
        match live.link.request(acp::PROMPT, &params) {
            Some(request) => {
                live.waiting.push((request, Waiting::Prompt));
                live.idle_since = None;
                if let Some(task) = self.tasks.get_mut(id) {
                    task.state = State::Running;
                }
                self.touch(id);
            }
            None => self.fail(id, Fail::Exited, String::new()),
        }
    }

    /// 并入一个会话更新。
    fn updated(&mut self, id: &str, update: &Update) {
        if let Update::User(body) = update
            && self
                .links
                .get(id)
                .and_then(|live| live.replay_prompt.as_ref())
                == Some(body)
        {
            return;
        }
        let previous = self.task(id).map_or(0, |t| t.timeline.entries().len());
        let edited = match update {
            Update::Config(options) => {
                if let Some(session) = self
                    .tasks
                    .get_mut(id)
                    .and_then(|task| task.session.as_mut())
                {
                    session.options = options.clone();
                }
                false
            }
            Update::Commands(commands) => {
                if let Some(task) = self.tasks.get_mut(id) {
                    task.commands.clone_from(commands);
                }
                false
            }
            Update::Usage { used, size } => {
                if let Some(task) = self.tasks.get_mut(id) {
                    task.usage = Some((*used, *size));
                }
                false
            }
            other => self
                .tasks
                .get_mut(id)
                .map(|task| task.timeline.apply(other))
                .unwrap_or(false),
        };
        if let Some(task) = self.tasks.get_mut(id) {
            if edited && let Some(turn) = task.turn.as_mut() {
                turn.edited = true;
            }
            task.updated = now_ms();
        }
        // 一批事件中只要有结构变化或两条不同的回复，仍走完整刷新。
        if matches!(update, Update::Agent { .. })
            && let Some(at) = self.task(id).and_then(|t| t.timeline.reply_index())
            && at < previous
            && !self.dirty.contains(id)
            && self.replies.get(id).is_none_or(|old| *old == at)
        {
            self.replies.insert(id.to_owned(), at);
            if let Some(live) = self.links.get_mut(id) {
                live.unsaved.get_or_insert_with(Instant::now);
            }
            return;
        }
        self.touch(id);
    }

    /// agent 请求执行一次操作的许可：加一张卡片等用户选择。这一轮已经不在进行时直接按取消应答。
    fn asked(&mut self, id: &str, request: Json, tool: ToolUpdate, options: Vec<PermissionOption>) {
        let running = self
            .tasks
            .get(id)
            .is_some_and(|task| task.state == State::Running);
        let Some(live) = self.links.get_mut(id) else {
            return;
        };
        if !running {
            live.link.respond(&request, &acp::permission(None));
            return;
        }
        self.tokens += 1;
        let token = format!("k{}-{}", crate::store::fresh_id(), self.tokens);
        let ask = Ask {
            token: token.clone(),
            title: tool.title.unwrap_or_default(),
            kind: tool.kind.unwrap_or(ToolKind::Other),
            input: tool.input.unwrap_or_default(),
            paths: tool
                .locations
                .unwrap_or_default()
                .into_iter()
                .map(|location| location.path)
                .collect(),
            options,
            outcome: None,
        };
        if let Some(task) = self.tasks.get_mut(id) {
            task.timeline.ask(ask);
            task.updated = now_ms();
        }
        if let Some(live) = self.links.get_mut(id) {
            live.asks.push((token, request));
        }
        self.touch(id);
        self.signals
            .push_back(Signal::Attention(id.to_owned(), Attention::Permission));
    }

    /// `session/prompt` 有了应答：这一轮结束。
    fn turn_ended(&mut self, id: &str, stop: StopReason, error: Option<RpcError>) {
        let now = now_ms();
        if let Some(live) = self.links.get_mut(id) {
            live.replay_prompt = None;
            for (_, request) in live.asks.drain(..) {
                live.link.respond(&request, &acp::permission(None));
            }
            live.cancel_at = None;
            live.idle_since = Some(Instant::now());
        }
        if let Some(error) = error {
            let fail = if acp::auth_required(&error) {
                Fail::Auth
            } else {
                Fail::Session
            };
            return self.fail(id, fail, error.message);
        }
        // 用户自己停下的这一轮不用再提醒。
        let cancelled = stop == StopReason::Cancelled;
        let edited = self
            .tasks
            .get_mut(id)
            .map(|task| {
                let turn = task.turn.take();
                task.timeline.cancel_open_tools();
                let unanswered = task.timeline.unanswered().collect::<Vec<_>>();
                for at in unanswered {
                    task.timeline.resolve(at, Outcome::Cancelled);
                }
                task.timeline.end(TurnEnd {
                    started: turn.map_or(now, |turn| turn.started),
                    ended: now,
                    stop,
                });
                task.state = State::Ready;
                task.updated = now;
                turn.is_some_and(|turn| turn.edited)
            })
            .unwrap_or(false);
        if edited {
            self.measure(id);
        }
        self.touch(id);
        self.list_dirty = true;
        if !cancelled {
            self.signals
                .push_back(Signal::Attention(id.to_owned(), Attention::Finished));
        }
        self.save(id);
    }

    /// 进程退出了。启动或运行中退出是失败；取消途中退出按取消收尾；空闲时退出不用管。
    fn disconnected(&mut self, id: &str, ended: Ended) {
        let state = self.tasks.get(id).map(|task| task.state.clone());
        let stderr = self
            .links
            .get(id)
            .map(|live| clip(&live.link.stderr_tail()))
            .unwrap_or_default();
        let Some(live) = self.links.remove(id) else {
            return;
        };
        live.link.terminate();
        let detail = if stderr.trim().is_empty() {
            format!("{ended:?}")
        } else {
            stderr
        };
        match state {
            Some(State::Starting | State::Running) => self.fail(id, Fail::Exited, detail),
            Some(State::Cancelling) => self.turn_ended(id, StopReason::Cancelled, None),
            _ => {}
        }
        self.release(id);
    }

    /// 任务无法继续：没有做完的轮次按中断记下，结束进程。
    pub(super) fn fail(&mut self, id: &str, fail: Fail, detail: String) {
        self.images.remove(id);
        self.pending_forks.remove(id);
        self.close_turn(id, StopReason::Interrupted);
        if let Some(live) = self.links.remove(id) {
            live.link.terminate();
        }
        let now = now_ms();
        if let Some(task) = self.tasks.get_mut(id) {
            task.state = State::Failed { fail, detail };
            task.updated = now;
        }
        self.touch(id);
        self.list_dirty = true;
        self.signals
            .push_back(Signal::Attention(id.to_owned(), Attention::Failed));
        self.save(id);
        self.release(id);
    }

    /// 退出：没有做完的轮次按中断记下，结束进程。
    pub(super) fn disconnect(&mut self, id: &str) {
        self.images.remove(id);
        self.pending_forks.remove(id);
        self.close_turn(id, StopReason::Interrupted);
        if let Some(live) = self.links.remove(id) {
            live.link.terminate();
        }
        self.touch(id);
        self.save(id);
    }

    /// 结束连接但保留会话：之后发消息时恢复会话。
    pub(super) fn drop_link(&mut self, id: &str) {
        if let Some(live) = self.links.remove(id) {
            live.link.terminate();
        }
        self.release(id);
    }

    /// 取消之后 agent 迟迟不停：结束进程，这一轮按取消收尾。
    pub(super) fn halt(&mut self, id: &str) {
        self.turn_ended(id, StopReason::Cancelled, None);
        self.drop_link(id);
    }

    /// 把正在进行的这一轮记成结束：没有结束的工具调用与没有等到选择的权限请求都记成取消。
    fn close_turn(&mut self, id: &str, stop: StopReason) {
        let now = now_ms();
        if let Some(live) = self.links.get_mut(id) {
            for (_, request) in live.asks.drain(..) {
                live.link.respond(&request, &acp::permission(None));
            }
        }
        let Some(task) = self.tasks.get_mut(id) else {
            return;
        };
        let Some(turn) = task.turn.take() else {
            return;
        };
        task.timeline.cancel_open_tools();
        let unanswered = task.timeline.unanswered().collect::<Vec<_>>();
        for at in unanswered {
            task.timeline.resolve(at, Outcome::Cancelled);
        }
        task.timeline.end(TurnEnd {
            started: turn.started,
            ended: now,
            stop,
        });
        task.state = State::Ready;
        task.updated = now;
        self.touch(id);
    }

    /// 在记录里加一条说明。
    fn note(&mut self, id: &str, note: Note, detail: String) {
        if let Some(task) = self.tasks.get_mut(id) {
            task.timeline.note(note, detail);
        }
        self.touch(id);
    }
}

/// 截短失败原因里的细节。
fn clip(text: &str) -> String {
    text.chars().take(MAX_DETAIL).collect()
}

/// 会话是否还在建立：`initialize` 或建立会话的请求还没有应答。
pub(super) fn settling(live: &Live) -> bool {
    live.waiting.iter().any(|(_, kind)| {
        matches!(
            kind,
            Waiting::Initialize | Waiting::Session | Waiting::Resume | Waiting::Fork
        )
    })
}
