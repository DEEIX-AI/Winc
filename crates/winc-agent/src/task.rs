//! 一个任务：一次 agent 会话的全部状态，以及它在会话文件中的写法。

use std::path::{Path, PathBuf};

use winc_config::Json;

use crate::acp::{ConfigOption, StopReason};
use crate::git::{Change, Changes};
use crate::json::{list, string, text};
use crate::timeline::{Entry, Timeline, TurnEnd};

/// 会话文件的格式版本。
const FORMAT: u64 = 1;

/// 任务此刻的处境。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// 等用户发消息。
    Ready,
    /// 正在启动 agent、建立会话。
    Starting,
    /// agent 正在处理一条消息。
    Running,
    /// 已请求取消，等 agent 停下来。
    Cancelling,
    /// 无法继续，见附带的原因。
    Failed {
        /// 原因的种类。
        fail: Fail,
        /// 原始的细节，例如标准错误的末尾。
        detail: String,
    },
}

/// 任务无法继续的原因。界面按种类给出说明，细节原样附带。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// 目录里没有这个 agent。
    Missing,
    /// 找不到 agent 的程序。
    Program,
    /// 程序无法启动。
    Launch,
    /// 启动后迟迟没有应答。
    Timeout,
    /// agent 的应答不是这个客户端支持的协议。
    Protocol,
    /// 还没有登录。
    Auth,
    /// 会话建立不起来。
    Session,
    /// agent 进程意外退出。
    Exited,
}

impl Fail {
    /// 会话文件里的名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Program => "program",
            Self::Launch => "launch",
            Self::Timeout => "timeout",
            Self::Protocol => "protocol",
            Self::Auth => "auth",
            Self::Session => "session",
            Self::Exited => "exited",
        }
    }

    /// 由会话文件里的名称得到原因；认不出时按进程退出。
    pub fn parse(name: &str) -> Self {
        match name {
            "missing" => Self::Missing,
            "program" => Self::Program,
            "launch" => Self::Launch,
            "timeout" => Self::Timeout,
            "protocol" => Self::Protocol,
            "auth" => Self::Auth,
            "session" => Self::Session,
            _ => Self::Exited,
        }
    }

    /// 先登录是否就能恢复。
    pub fn is_sign_in(self) -> bool {
        self == Self::Auth
    }
}

/// agent 一侧的会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// agent 给出的会话编号，恢复会话时带回。
    pub id: String,
    /// agent 报告的名称与版本。
    pub about: Option<String>,
    /// 配置选项：模型、推理档位、权限模式等。
    pub options: Vec<ConfigOption>,
    /// agent 是否支持分叉会话。
    pub fork: bool,
}

/// 一轮的进展。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    /// 开始的时间（Unix 毫秒）。
    pub started: u64,
    /// 这一轮里是否有会改动文件的工具调用。
    pub edited: bool,
}

/// 任务在列表里归入的一组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// agent 正在工作。
    Running,
    /// 有权限请求在等用户选择。
    Waiting,
    /// 改动还没有查看过。
    Review,
    /// 无法继续。
    Failed,
    /// 其他。
    Earlier,
}

impl Group {
    /// 列表里的顺序。
    pub const ALL: [Group; 5] = [
        Group::Running,
        Group::Waiting,
        Group::Review,
        Group::Failed,
        Group::Earlier,
    ];

    /// 会话文件与页面里的名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Review => "review",
            Self::Failed => "failed",
            Self::Earlier => "earlier",
        }
    }
}

/// 一个任务。
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// 任务号，也是会话文件的文件名（不带扩展名）。
    pub id: String,
    /// agent 的标识，见 [`crate::catalog`]。
    pub agent: String,
    /// agent 的工作目录。
    pub cwd: PathBuf,
    /// 标题；没有消息时为 `None`。
    pub title: Option<String>,
    /// 已归档的任务可查看，恢复后才能继续发消息。
    pub archived: bool,
    /// 创建的时间（Unix 毫秒）。
    pub created: u64,
    /// 最近一次变化的时间（Unix 毫秒）。
    pub updated: u64,
    /// 处境。
    pub state: State,
    /// agent 一侧的会话；还没有建立时为 `None`。
    pub session: Option<Session>,
    /// 回滚后要带入新会话的历史前缀长度。旧会话仅保留配置，不能恢复。
    pub(crate) restart_at: Option<usize>,
    /// 会话记录。
    pub timeline: Timeline,
    /// 上下文的占用：已用与总量；agent 没有报告时为 `None`。
    pub usage: Option<(u64, u64)>,
    /// 当前连接报告的命令；不从历史会话恢复。
    pub commands: Vec<crate::acp::SlashCommand>,
    /// 工作目录里相对任务开始时的改动；没有统计过时为 `None`。
    pub changes: Option<Changes>,
    /// 改动是否查看过。
    pub reviewed: bool,
    /// 这个任务正被另一个窗口使用，这里只能查看。
    pub elsewhere: bool,
    /// 正在进行的一轮；没有时为 `None`。
    pub turn: Option<Turn>,
}

impl Task {
    /// 新建一个还没有发过消息的任务。
    pub fn new(id: String, agent: &str, cwd: &Path, now: u64) -> Self {
        Self {
            id,
            agent: agent.to_owned(),
            cwd: cwd.to_path_buf(),
            title: None,
            archived: false,
            created: now,
            updated: now,
            state: State::Ready,
            session: None,
            restart_at: None,
            timeline: Timeline::default(),
            commands: Vec::new(),
            usage: None,
            changes: None,
            reviewed: false,
            elsewhere: false,
            turn: None,
        }
    }

    /// 标题：没有时是「新任务」的占位，由界面按语言给出。
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// 归入列表里的哪一组。
    pub fn group(&self) -> Group {
        match &self.state {
            _ if self.timeline.pending() => Group::Waiting,
            State::Starting | State::Running | State::Cancelling => Group::Running,
            State::Failed { .. } => Group::Failed,

            State::Ready
                if self
                    .changes
                    .as_ref()
                    .is_some_and(|changes| !changes.files.is_empty())
                    && !self.reviewed =>
            {
                Group::Review
            }
            State::Ready => Group::Earlier,
        }
    }

    /// 会话文件中的写法。
    pub(crate) fn save(&self) -> Json {
        let path = self.cwd.to_string_lossy().into_owned();
        let mut fields = vec![
            ("format", Json::Number(FORMAT as f64)),
            ("id", string(&self.id)),
            ("agent", string(&self.agent)),
            ("cwd", string(path)),
            (
                "title",
                self.title.as_deref().map(string).unwrap_or(Json::Null),
            ),
            ("created", Json::Number(self.created as f64)),
            ("updated", Json::Number(self.updated as f64)),
            (
                "restartAt",
                self.restart_at
                    .map_or(Json::Null, |at| Json::Number(at as f64)),
            ),
            (
                "session",
                self.session
                    .as_ref()
                    .map(Session::save)
                    .unwrap_or(Json::Null),
            ),
            (
                "usage",
                self.usage
                    .map(|(used, size)| {
                        Json::Array(vec![Json::Number(used as f64), Json::Number(size as f64)])
                    })
                    .unwrap_or(Json::Null),
            ),
            (
                "changes",
                self.changes
                    .as_ref()
                    .map(Changes::save)
                    .unwrap_or(Json::Null),
            ),
            ("reviewed", Json::Bool(self.reviewed)),
            ("archived", Json::Bool(self.archived)),
            ("entries", self.timeline.save()),
        ];
        if let State::Failed { fail, detail } = &self.state {
            fields.push(("failed", string(fail.name())));
            fields.push(("detail", string(detail)));
        }
        Json::object(fields)
    }

    /// 从会话文件读回。进行中的一轮在上次保存后不可能还在进行，按中断记下。
    pub(crate) fn load(value: &Json) -> Option<Self> {
        let number = |key: &str| {
            value
                .get(key)
                .and_then(Json::as_number)
                .filter(|n| *n >= 0.0)
                .map(|n| n as u64)
        };
        let mut timeline = Timeline::load(value);
        let restart_at = number("restartAt").map(|n| n as usize);
        // 回滚停在用户消息上，尚未发出下一轮。
        let interrupted = timeline.settle() && restart_at != Some(timeline.entries().len());
        let mut task = Self {
            id: text(value, "id")?.to_owned(),
            agent: text(value, "agent")?.to_owned(),
            cwd: PathBuf::from(text(value, "cwd")?),
            title: text(value, "title").map(str::to_owned),
            created: number("created")?,
            updated: number("updated")?,
            state: match text(value, "failed") {
                Some(name) => State::Failed {
                    fail: Fail::parse(name),
                    detail: text(value, "detail").unwrap_or_default().to_owned(),
                },
                None => State::Ready,
            },
            session: value.get("session").and_then(Session::load),
            restart_at,
            commands: Vec::new(),
            usage: value
                .get("usage")
                .and_then(Json::as_array)
                .and_then(|pair| {
                    if let [used, size] = pair {
                        Some((used.as_number()? as u64, size.as_number()? as u64))
                    } else {
                        None
                    }
                }),
            changes: value.get("changes").and_then(Changes::load),
            archived: value
                .get("archived")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            reviewed: value.get("reviewed").and_then(Json::as_bool) == Some(true),
            elsewhere: false,
            turn: None,
            timeline,
        };
        if interrupted {
            let ended = task.updated;
            task.timeline.end(TurnEnd {
                started: task
                    .timeline
                    .entries()
                    .iter()
                    .rev()
                    .find_map(|entry| match entry {
                        Entry::User { at, .. } => Some(*at),
                        _ => None,
                    })
                    .unwrap_or(ended),
                ended,
                stop: StopReason::Interrupted,
            });
        }
        Some(task)
    }
}

impl Session {
    /// 会话文件中的写法。
    fn save(&self) -> Json {
        Json::object([
            ("id", string(&self.id)),
            (
                "about",
                self.about.as_deref().map(string).unwrap_or(Json::Null),
            ),
            (
                "options",
                Json::Array(self.options.iter().map(ConfigOption::save).collect()),
            ),
            ("fork", Json::Bool(self.fork)),
        ])
    }

    /// 从会话文件读回。
    fn load(value: &Json) -> Option<Self> {
        Some(Self {
            id: text(value, "id")?.to_owned(),
            about: text(value, "about").map(str::to_owned),
            options: list(value, "options")
                .iter()
                .map(ConfigOption::load)
                .collect(),
            fork: value.get("fork").and_then(Json::as_bool) == Some(true),
        })
    }
}

impl Changes {
    /// 会话文件中的写法。
    pub(crate) fn save(&self) -> Json {
        let files = self
            .files
            .iter()
            .map(|change| {
                Json::object([
                    ("path", string(&change.path)),
                    ("added", Json::Number(change.added as f64)),
                    ("removed", Json::Number(change.removed as f64)),
                ])
            })
            .collect();
        Json::object([
            ("files", Json::Array(files)),
            ("added", Json::Number(self.added as f64)),
            ("removed", Json::Number(self.removed as f64)),
        ])
    }

    /// 从会话文件读回。
    fn load(value: &Json) -> Option<Self> {
        let files: Vec<Change> = list(value, "files")
            .iter()
            .filter_map(|file| {
                Some(Change {
                    path: text(file, "path")?.to_owned(),
                    added: file.get("added").and_then(Json::as_number)? as u64,
                    removed: file.get("removed").and_then(Json::as_number)? as u64,
                })
            })
            .collect();
        Some(Self {
            added: value.get("added").and_then(Json::as_number)? as u64,
            removed: value.get("removed").and_then(Json::as_number)? as u64,
            files,
        })
    }
}
