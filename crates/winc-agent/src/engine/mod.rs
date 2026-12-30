//! 驱动任务：启动 agent，把协议事件折进任务，收尾一轮，定时落盘并回收空闲的进程。
//!
//! [`Runner`] 不阻塞：宿主在事件循环里反复调用 [`Runner::poll`]，取走这段时间里的变化。连接上有
//! 消息到达时，它通过唤醒回调（[`Wake`]）通知宿主。协议本身的处理在 `drive`。

mod drive;
mod library;
pub(crate) use library::Change;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winc_config::Json;

use super::catalog::Start;
use super::git::{self, Changes};
use super::locate;
use super::rpc::{Link, PeerLink};
use super::store::{Claim, Store, fresh_id};
use super::task::{Fail, State, Task};
use super::timeline::Entry;

/// 唤醒宿主的回调，从后台线程调用。
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// 各个等待的时长。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// 启动 agent 并建立会话的上限。经 `npx` 启动的适配器第一次运行要下载，可能要好几分钟。
    pub startup: Duration,
    /// 请求取消后等 agent 停下的时间，超过就终止进程。
    pub cancel: Duration,
    /// 任务空闲多久后结束 agent 进程，下次发消息时恢复会话。
    pub idle: Duration,
    /// 一轮进行中每隔多久保存一次。
    pub save: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            startup: Duration::from_secs(300),
            cancel: Duration::from_secs(10),
            idle: Duration::from_secs(5 * 60),
            save: Duration::from_secs(5),
        }
    }
}

/// 启动 agent 进程。
pub trait Launcher: Send {
    /// 按启动方式 `start` 在工作目录 `cwd` 里启动 agent。
    ///
    /// # Errors
    ///
    /// 找不到程序或进程无法启动时返回原因的种类与细节。
    fn launch(
        &self,
        start: &Start,
        cwd: &Path,
        wake: Wake,
    ) -> Result<Box<dyn Link>, (Fail, String)>;
}

/// 以子进程启动 agent。
#[derive(Debug, Clone, Copy, Default)]
pub struct Process;

impl Launcher for Process {
    fn launch(
        &self,
        start: &Start,
        cwd: &Path,
        wake: Wake,
    ) -> Result<Box<dyn Link>, (Fail, String)> {
        let (program, args) = start
            .command
            .split_first()
            .ok_or((Fail::Launch, "命令行为空".to_owned()))?;
        let program =
            locate::program(program).ok_or_else(|| (Fail::Program, program.to_owned()))?;
        let mut command = std::process::Command::new(program);
        command.args(args).current_dir(cwd);
        // 经看护进程启动：winc-agent 被强行结束时，agent 跟着结束。
        #[cfg(unix)]
        let command = crate::supervise::watched(command, std::process::id());
        let link = PeerLink::spawn(command, move || wake())
            .map_err(|error| (Fail::Launch, error.to_string()))?;
        Ok(Box::new(link))
    }
}

/// 这段时间里的一个变化，界面据此重画或提醒。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    /// 任务的内容或状态变了。
    Task(String),
    /// 只有一条既有回复追加了文字。
    Reply(String, usize),
    /// 任务列表变了。
    List,
    /// 需要用户留意：任务号与事情的种类。
    Attention(String, Attention),
}

/// 需要用户留意的事情。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attention {
    /// 有权限请求在等用户选择。
    Permission,
    /// 一轮结束了。
    Finished,
    /// 任务无法继续。
    Failed,
}

/// 消息没有发出去的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// 没有这个任务。
    Unknown,
    /// 另一个窗口正在使用这个任务。
    Elsewhere,
    /// agent 正在启动、工作或取消，现在不能接新的消息。
    Busy,
    /// 消息是空的。
    Empty,
}

/// 分叉任务失败的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForkError {
    /// 没有这个任务，或所指的位置不是一轮结束。
    Unknown,
    /// 任务正被别的窗口使用、归档或未占用。
    Elsewhere,
    /// 任务还在启动、工作或取消，现在不能分叉。
    Busy,
    /// agent 没有报告支持分叉，或这个会话不能分叉。
    Unsupported,
    /// 只能从最新的一轮结束处开始分叉。
    Stale,
    /// 会话文件或占用写不下去。
    Storage,
}

/// 一条连接上等待应答的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Waiting {
    /// `initialize`。
    Initialize,
    /// `session/new`。
    Session,
    /// `session/load`。
    Resume,
    /// `session/fork`，分叉完成后新任务可以继续发消息。
    Fork,
    /// `session/prompt`，应答时一轮结束。
    Prompt,
    /// 设置配置选项，结果不用处理。
    Config,
}

/// 一个任务的连接与它的进行情况。
struct Live {
    link: Box<dyn Link>,
    /// 等待应答的请求。
    waiting: Vec<(u64, Waiting)>,
    /// 等待用户选择的权限请求：卡片的标识与请求的编号。
    asks: Vec<(String, Json)>,
    /// agent 在初始化时报告的名称与版本，建立会话时记到任务里。
    about: Option<String>,
    /// 部分客户端会回显带上历史的完整提示词，避免重复写入记录。
    replay_prompt: Option<String>,
    /// 启动的时刻。
    launched: Instant,
    /// 发出取消的时刻。
    cancel_at: Option<Instant>,
    /// 只回收可恢复的会话。
    resumable: bool,
    /// agent 是否支持分叉会话。
    fork_session: bool,
    /// 空闲开始的时刻；一轮进行中为 `None`。
    idle_since: Option<Instant>,
    /// 最早的未保存改动；没有时为 `None`。
    unsaved: Option<Instant>,
}

impl Live {
    fn new(link: Box<dyn Link>) -> Self {
        Self {
            link,
            waiting: Vec::new(),
            asks: Vec::new(),
            about: None,
            replay_prompt: None,
            launched: Instant::now(),
            cancel_at: None,
            resumable: false,
            fork_session: false,
            idle_since: None,
            unsaved: None,
        }
    }
}

/// 驱动一个项目的全部任务。
pub struct Runner {
    store: Store,
    launcher: Box<dyn Launcher>,
    timing: Timing,
    client: (String, String),
    wake: Wake,
    starts: BTreeMap<String, Start>,
    tasks: BTreeMap<String, Task>,
    links: BTreeMap<String, Live>,
    claims: BTreeMap<String, Claim>,
    /// 这个窗口里开着标签的任务。
    opened: BTreeSet<String>,
    dirty: BTreeSet<String>,
    replies: BTreeMap<String, usize>,
    list_dirty: bool,
    signals: VecDeque<Signal>,
    /// 进行中的改动统计。
    stats: Vec<(String, Receiver<Option<Changes>>)>,
    /// 等待从源会话分叉的新任务：新任务号到源会话编号。
    pending_forks: BTreeMap<String, String>,
    tokens: u64,
    images: BTreeMap<String, Vec<Json>>,
}

impl Runner {
    /// 创建驱动器。`client` 是报给 agent 的名称与版本，`launcher` 负责启动进程。
    pub fn new(
        store: Store,
        launcher: Box<dyn Launcher>,
        timing: Timing,
        client: (&str, &str),
    ) -> Self {
        Self {
            store,
            launcher,
            timing,
            client: (client.0.to_owned(), client.1.to_owned()),
            wake: Arc::new(|| {}),
            starts: BTreeMap::new(),
            tasks: BTreeMap::new(),
            links: BTreeMap::new(),
            claims: BTreeMap::new(),
            opened: BTreeSet::new(),
            dirty: BTreeSet::new(),
            replies: BTreeMap::new(),
            list_dirty: false,
            signals: VecDeque::new(),
            stats: Vec::new(),
            pending_forks: BTreeMap::new(),
            tokens: 0,
            images: BTreeMap::new(),
        }
    }

    /// 设定唤醒回调：连接上有消息到达或进程退出时调用。
    pub fn set_wake(&mut self, wake: Wake) {
        self.wake = wake;
    }

    /// 设定各个 agent 的启动方式。
    pub fn set_starts(&mut self, starts: impl IntoIterator<Item = Start>) {
        self.starts = starts
            .into_iter()
            .map(|start| (start.agent.id.to_owned(), start))
            .collect();
    }

    /// 各个 agent 的启动方式，按目录的顺序。
    pub fn starts(&self) -> impl Iterator<Item = &Start> {
        self.starts.values()
    }

    /// 读入目录里的全部任务，列表用。
    pub fn load(&mut self) {
        for id in self.store.ids() {
            if self.tasks.contains_key(&id) {
                continue;
            }
            if let Ok(task) = self.store.load(&id) {
                self.tasks.insert(id, task);
            }
        }
    }

    /// 全部任务。
    pub fn tasks(&self) -> impl Iterator<Item = &Task> {
        self.tasks.values()
    }

    /// 任务 `id`。
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.get(id)
    }

    /// 任务 `id` 的会话文件，界面按它在编辑区打开标签。
    pub fn file(&self, id: &str) -> PathBuf {
        self.store.file(id)
    }

    /// 任务的标签打开了：占用它。另一个窗口正在使用时，这里只能查看。读不到任务时返回假。
    pub fn open(&mut self, id: &str) -> bool {
        self.opened.insert(id.to_owned());
        if self.claims.contains_key(id) {
            return true;
        }
        let claim = Claim::acquire(&self.store.file(id));
        let Ok(mut task) = self.store.load(id) else {
            self.opened.remove(id);
            return false;
        };
        match claim {
            Ok(Some(claim)) => {
                self.claims.insert(id.to_owned(), claim);
            }
            _ => task.elsewhere = true,
        }
        self.tasks.insert(id.to_owned(), task);
        self.dirty.insert(id.to_owned());
        true
    }

    /// 任务的标签关了。没有进程在跑时不再占用它。
    pub fn close(&mut self, id: &str) {
        self.opened.remove(id);
        self.release(id);
    }

    /// 新建一个任务并占用它。目录里没有这个 agent，或文件写不下去时为 `None`。
    pub fn create(&mut self, agent: &str, cwd: &Path) -> Option<Task> {
        self.starts.get(agent)?;
        let task = Task::new(fresh_id(), agent, cwd, now_ms());
        self.store.create(&task).ok()?;
        let claim = Claim::acquire(&self.store.file(&task.id)).ok().flatten()?;

        self.claims.insert(task.id.clone(), claim);
        self.opened.insert(task.id.clone());
        self.tasks.insert(task.id.clone(), task.clone());
        self.list_dirty = true;
        Some(task)
    }

    /// 从任务 `id` 的某一轮结束处分叉出一个新任务。新任务的对话记录只到这一轮为止，
    /// agent 一侧经 `session/fork` 复制到同一位置的上下文。新任务在后台启动 agent 分叉，
    /// 返回时状态为启动中，分叉完成后变为空闲。
    ///
    /// # Errors
    ///
    /// 源任务不存在、正忙、不支持分叉或位置不对时返回原因。
    pub fn fork(&mut self, id: &str, end: usize) -> Result<Task, ForkError> {
        let Some(source) = self.tasks.get(id) else {
            return Err(ForkError::Unknown);
        };
        if source.elsewhere || source.archived || !self.claims.contains_key(id) {
            return Err(ForkError::Elsewhere);
        }
        if source.turn.is_some() || !matches!(source.state, State::Ready | State::Failed { .. }) {
            return Err(ForkError::Busy);
        }
        let session = source.session.as_ref().ok_or(ForkError::Unsupported)?;
        if !session.fork {
            return Err(ForkError::Unsupported);
        }
        let entries = source.timeline.entries();
        if !matches!(entries.get(end), Some(Entry::End(_))) {
            return Err(ForkError::Unknown);
        }
        if entries[end + 1..]
            .iter()
            .any(|entry| matches!(entry, Entry::End(_)))
        {
            return Err(ForkError::Stale);
        }
        let now = now_ms();
        let new_id = fresh_id();
        let mut task = Task::new(new_id.clone(), &source.agent, &source.cwd, now);
        task.title = source.title.clone();
        task.timeline = source.timeline.prefix(end + 1);
        task.state = State::Starting;
        let source_session = session.id.clone();
        self.store.create(&task).map_err(|_| ForkError::Storage)?;
        let claim = match Claim::acquire(&self.store.file(&new_id)) {
            Ok(Some(claim)) => claim,
            _ => {
                let _ = std::fs::remove_file(self.store.file(&new_id));
                return Err(ForkError::Storage);
            }
        };
        self.claims.insert(new_id.clone(), claim);
        self.opened.insert(new_id.clone());
        self.tasks.insert(new_id.clone(), task.clone());
        self.pending_forks.insert(new_id.clone(), source_session);
        self.dirty.insert(new_id.clone());
        self.list_dirty = true;
        self.launch(&new_id);
        Ok(task)
    }

    /// 更换任务使用的 agent 或工作目录。
    ///
    /// ACP 没有跨 agent 迁移会话的通用接口。已有对话会保留在本地时间线里，
    /// 下次发送消息时由 `drive` 把这段历史作为上下文带给新的 agent。
    pub fn prepare(&mut self, id: &str, agent: &str, cwd: &Path) -> bool {
        if !self.starts.contains_key(agent) {
            return false;
        }
        let changed = {
            let Some(task) = self.tasks.get_mut(id) else {
                return false;
            };
            // 正在执行工具调用时不能中途替换连接，否则权限请求和这一轮的结果会丢失。
            if task.elsewhere
                || task.turn.is_some()
                || !matches!(task.state, State::Ready | State::Failed { .. })
            {
                return false;
            }
            if task.agent == agent && task.cwd == cwd {
                return false;
            }
            let had_history = !task.timeline.entries().is_empty();
            task.agent = agent.to_owned();
            task.cwd = cwd.to_path_buf();
            // 新 agent 无法加载旧 agent 的 ACP session。让下一条消息带上已有时间线，
            // 同时保留时间线本身，页面上的对话不会闪回或丢失。
            task.session = None;
            task.restart_at = had_history.then_some(task.timeline.entries().len());
            task.usage = None;
            task.commands.clear();
            task.state = State::Ready;
            true
        };
        if !changed {
            return false;
        }
        self.drop_link(id);
        self.touch(id);
        self.save(id);
        self.list_dirty = true;
        true
    }

    /// 截断对话前先落盘。保留本地文件和审查状态，下一次发送必须另起 ACP 会话。
    pub(crate) fn rewind(&mut self, id: &str, index: usize, resend: bool) -> bool {
        let Some(task) = self.tasks.get(id) else {
            return false;
        };
        if !self.claims.contains_key(id)
            || task.archived
            || task.elsewhere
            || task.turn.is_some()
            || !matches!(task.state, State::Ready | State::Failed { .. })
            || !matches!(task.timeline.entries().get(index), Some(Entry::User { text, .. }) if !text.trim().is_empty())
        {
            return false;
        }
        let keep = index + usize::from(!resend);
        let mut next = task.clone();
        next.timeline = task.timeline.prefix(keep);
        next.restart_at = Some(keep);
        next.state = State::Ready;
        next.updated = now_ms();
        next.usage = None;
        if let Some(session) = &mut next.session {
            session.fork = false;
        }
        if self.store.save(&next).is_err() {
            return false;
        }
        self.drop_link(id);
        self.images.remove(id);
        self.replies.remove(id);
        self.tasks.insert(id.to_owned(), next);
        self.touch(id);
        self.list_dirty = true;
        true
    }

    /// 将图片随下一条消息一起发出，不把图片数据写到会话文件。
    pub(crate) fn attach(&mut self, id: &str, images: Vec<Json>) {
        self.images.insert(id.to_owned(), images);
    }
    /// 用户发了一条消息。
    ///
    /// # Errors
    ///
    /// 任务忙、只读、不存在或输入为空时拒绝发送。
    pub fn prompt(&mut self, id: &str, text: &str) -> Result<(), Refusal> {
        if text.trim().is_empty() {
            return Err(Refusal::Empty);
        }
        let Some(task) = self.tasks.get_mut(id) else {
            return Err(Refusal::Unknown);
        };
        if task.archived || task.elsewhere || !self.claims.contains_key(id) {
            return Err(Refusal::Elsewhere);
        }
        if !matches!(task.state, State::Ready | State::Failed { .. }) {
            return Err(Refusal::Busy);
        }
        self.begin(id, text);
        Ok(())
    }

    /// 用户要求停止：取消当前的一轮，或者中止还在进行的启动。
    pub fn cancel(&mut self, id: &str) {
        self.stop(id);
    }

    /// 改动查看过了，列表里不再算「待查看」。
    pub fn reviewed(&mut self, id: &str) {
        if let Some(task) = self.tasks.get_mut(id) {
            task.reviewed = true;
        }
        self.list_dirty = true;
        self.touch(id);
        self.save(id);
    }

    /// 测试里把进行中的一轮开始时间提前，观察工作状态行随时间更新。
    #[cfg(test)]
    pub(crate) fn rewind_turn(&mut self, id: &str, millis: u64) {
        if let Some(task) = self.tasks.get_mut(id)
            && let Some(turn) = task.turn.as_mut()
        {
            turn.started = turn.started.saturating_sub(millis);
        }
    }

    /// 处理已到达的消息与到期的定时，返回这段时间里的变化。
    pub fn poll(&mut self) -> Vec<Signal> {
        let ids: Vec<String> = self.links.keys().cloned().collect();
        for id in ids {
            let mut arrivals = Vec::new();
            if let Some(live) = self.links.get_mut(&id) {
                live.link.drain(&mut arrivals);
            }
            for arrival in arrivals {
                self.arrived(&id, arrival);
            }
        }
        self.expire();
        self.collect();
        let mut signals: Vec<Signal> = self.signals.drain(..).collect();
        if self.list_dirty {
            self.list_dirty = false;
            signals.push(Signal::List);
        }
        signals.extend(self.dirty.iter().cloned().map(Signal::Task));
        for (id, index) in std::mem::take(&mut self.replies) {
            if !self.dirty.contains(&id) {
                signals.push(Signal::Reply(id, index));
            }
        }
        self.dirty.clear();
        signals
    }

    /// 退出前调用：没有做完的轮次按中断记下并保存，结束全部进程。
    pub fn shutdown(&mut self) {
        let ids: Vec<String> = self.links.keys().cloned().collect();
        for id in ids {
            self.disconnect(&id);
        }
        for id in self.claims.keys().cloned().collect::<Vec<_>>() {
            self.save(&id);
        }
    }

    /// 到期的定时：启动超时、取消超时、空闲回收与定时保存。
    fn expire(&mut self) {
        let now = Instant::now();
        let mut timeouts = Vec::new();
        let mut cancels = Vec::new();
        let mut idles = Vec::new();
        let mut saves = Vec::new();
        for (id, live) in &self.links {
            if drive::settling(live) && now.duration_since(live.launched) >= self.timing.startup {
                timeouts.push(id.clone());
            } else if live
                .cancel_at
                .is_some_and(|at| now.duration_since(at) >= self.timing.cancel)
            {
                cancels.push(id.clone());
            } else if live.resumable
                && self
                    .tasks
                    .get(id)
                    .is_some_and(|task| task.state == State::Ready)
                && live.waiting.is_empty()
                && live
                    .idle_since
                    .is_some_and(|since| now.duration_since(since) >= self.timing.idle)
            {
                idles.push(id.clone());
            }
            if live
                .unsaved
                .is_some_and(|since| now.duration_since(since) >= self.timing.save)
            {
                saves.push(id.clone());
            }
        }
        for id in timeouts {
            self.fail(&id, Fail::Timeout, String::new());
        }
        for id in cancels {
            self.halt(&id);
        }
        for id in idles {
            self.drop_link(&id);
        }
        for id in saves {
            self.save(&id);
        }
    }

    /// 取回算完的改动统计，只认每个任务最近发起的那一次。
    fn collect(&mut self) {
        let mut done = Vec::new();
        for (at, (id, receiver)) in self.stats.iter().enumerate() {
            match receiver.try_recv() {
                Ok(changes) => done.push((at, id.clone(), Some(changes))),
                Err(TryRecvError::Disconnected) => done.push((at, id.clone(), None)),
                Err(TryRecvError::Empty) => {}
            }
        }
        for (at, id, changes) in done.into_iter().rev() {
            self.stats.swap_remove(at);
            let Some(changes) = changes else {
                continue;
            };
            if let Some(task) = self.tasks.get_mut(&id) {
                task.changes = changes;
                task.reviewed = false;
            }
            self.touch(&id);
            self.save(&id);
            self.list_dirty = true;
        }
    }

    /// 记下任务 `id` 变了：界面要重画，文件要重写。
    fn touch(&mut self, id: &str) {
        self.dirty.insert(id.to_owned());
        if let Some(live) = self.links.get_mut(id) {
            live.unsaved.get_or_insert_with(Instant::now);
        }
    }

    /// 把任务写进文件；写成功之前一直算作有未保存的改动。
    fn save(&mut self, id: &str) {
        if !self.claims.contains_key(id) {
            return;
        }
        let Some(task) = self.tasks.get(id) else {
            return;
        };
        if self.store.save(task).is_err() {
            return;
        }
        if let Some(live) = self.links.get_mut(id) {
            live.unsaved = None;
        }
    }

    /// 标签页关着、也没有进程时不再占用。
    fn release(&mut self, id: &str) {
        if !self.opened.contains(id) && !self.links.contains_key(id) {
            self.claims.remove(id);
        }
    }

    /// 在后台统计任务工作目录里的改动。
    pub(crate) fn measure(&mut self, id: &str) {
        let Some(cwd) = self.tasks.get(id).map(|task| task.cwd.clone()) else {
            return;
        };
        let (send, receive) = channel();
        self.stats.retain(|(task, _)| task != id);
        self.stats.push((id.to_owned(), receive));
        std::thread::spawn(move || {
            let _ = send.send(git::changes(&cwd));
        });
    }
}

/// 当前时间（Unix 毫秒）。
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// 从消息里取标题：第一个不空的行的前 40 个字符。
fn title(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    line.chars().take(40).collect()
}
