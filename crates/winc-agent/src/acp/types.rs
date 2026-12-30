//! ACP 消息里用到的类型。

/// 工具调用的种类，按 agent 的报告。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    /// 读取文件或数据。
    Read,
    /// 修改文件或内容。
    Edit,
    /// 删除文件或数据。
    Delete,
    /// 移动或改名。
    Move,
    /// 搜索。
    Search,
    /// 运行命令或代码。
    Execute,
    /// 思考与计划。
    Think,
    /// 获取外部数据。
    Fetch,
    /// 切换会话模式。
    SwitchMode,
    /// 其他，或认不出的种类。
    Other,
}

impl ToolKind {
    /// 由协议里的名称得到种类；没有名称或认不出时为 [`ToolKind::Other`]。
    pub fn parse(name: Option<&str>) -> Self {
        match name {
            Some("read") => Self::Read,
            Some("edit") => Self::Edit,
            Some("delete") => Self::Delete,
            Some("move") => Self::Move,
            Some("search") => Self::Search,
            Some("execute") => Self::Execute,
            Some("think") => Self::Think,
            Some("fetch") => Self::Fetch,
            Some("switch_mode") => Self::SwitchMode,
            _ => Self::Other,
        }
    }

    /// 协议里的名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Edit => "edit",
            Self::Delete => "delete",
            Self::Move => "move",
            Self::Search => "search",
            Self::Execute => "execute",
            Self::Think => "think",
            Self::Fetch => "fetch",
            Self::SwitchMode => "switch_mode",
            Self::Other => "other",
        }
    }

    /// 是否会改动工作目录里的文件。
    pub fn writes(self) -> bool {
        matches!(self, Self::Edit | Self::Delete | Self::Move)
    }
}

/// 工具调用的状态。`Cancelled` 不来自协议：取消一轮时，客户端把没有结束的调用标成这样。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 还没有开始：输入还在传输，或者在等批准。
    Pending,
    /// 正在运行。
    InProgress,
    /// 成功结束。
    Completed,
    /// 失败。
    Failed,
    /// 被取消。
    Cancelled,
}

impl Status {
    /// 由协议里的名称得到状态；没有名称或认不出时为 `None`。
    pub fn parse(name: Option<&str>) -> Option<Self> {
        match name {
            Some("pending") => Some(Self::Pending),
            Some("in_progress") => Some(Self::InProgress),
            Some("completed") => Some(Self::Completed),
            Some("failed") => Some(Self::Failed),
            _ => None,
        }
    }

    /// 协议里的名称；取消是自己标上的，写成失败。
    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Failed | Self::Cancelled => "failed",
        }
    }

    /// 是否已经结束：完成、失败或取消。
    pub fn finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// 一轮结束的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    /// 模型答完了，没有要求再调用工具。
    EndTurn,
    /// 到达输出上限。
    MaxTokens,
    /// 一轮里对模型的请求过多。
    MaxTurnRequests,
    /// agent 拒绝继续。
    Refusal,
    /// 客户端取消了这一轮。
    Cancelled,
    /// 进程被终止，这一轮没有做完；不来自协议。
    Interrupted,
    /// 协议里认不出的原因，值为名称。
    Other(String),
}

impl StopReason {
    /// 由协议里的名称得到原因。
    pub fn parse(name: &str) -> Self {
        match name {
            "end_turn" => Self::EndTurn,
            "max_tokens" => Self::MaxTokens,
            "max_turn_requests" => Self::MaxTurnRequests,
            "refusal" => Self::Refusal,
            "cancelled" => Self::Cancelled,
            "interrupted" => Self::Interrupted,
            other => Self::Other(other.to_owned()),
        }
    }

    /// 协议里的名称。
    pub fn name(&self) -> &str {
        match self {
            Self::EndTurn => "end_turn",
            Self::MaxTokens => "max_tokens",
            Self::MaxTurnRequests => "max_turn_requests",
            Self::Refusal => "refusal",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
            Self::Other(other) => other,
        }
    }
}

/// 工具调用涉及的一个文件位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// 文件的绝对路径。
    pub path: String,
    /// 行号，从 1 起；没有给出时为 `None`。
    pub line: Option<u32>,
}

/// 工具调用产生的一段内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// 文字。
    Text(String),
    /// 对一个文件的修改。
    Diff {
        /// 文件的绝对路径。
        path: String,
        /// 原来的内容；新文件时为 `None`。
        old: Option<String>,
        /// 新的内容。
        new: String,
    },
    /// 其他内容，例如终端的编号。
    Other,
}

/// 一次工具调用的当前状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    /// 给人看的标题。
    pub title: String,
    /// 种类。
    pub kind: ToolKind,
    /// 状态。
    pub status: Status,
    /// 产生的内容。
    pub content: Vec<Content>,
    /// 涉及的文件。
    pub locations: Vec<Location>,
    /// 是否为 MCP 工具调用。
    pub mcp: bool,
}

impl Tool {
    /// 由创建这次调用的更新得到它的最初状态。
    pub fn new(update: &ToolUpdate) -> Self {
        Self {
            title: update.title.clone().unwrap_or_default(),
            kind: update.kind.unwrap_or(ToolKind::Other),
            status: update.status.unwrap_or(Status::Pending),
            content: update.content.clone().unwrap_or_default(),
            locations: update.locations.clone().unwrap_or_default(),
            mcp: update.mcp.unwrap_or(false),
        }
    }

    /// 并入一次更新：只替换给出的字段。
    pub fn apply(&mut self, update: ToolUpdate) {
        if let Some(title) = update.title {
            self.title = title;
        }
        if let Some(kind) = update.kind {
            self.kind = kind;
        }
        if let Some(status) = update.status {
            self.status = status;
        }
        if let Some(content) = update.content {
            self.content = content;
        }
        if let Some(locations) = update.locations {
            self.locations = locations;
        }
        if let Some(mcp) = update.mcp {
            self.mcp = mcp;
        }
    }
}

/// 一次工具调用，或对它的更新；更新只带其中一部分字段。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolUpdate {
    /// 调用的编号，会话内唯一。
    pub id: String,
    /// 给人看的标题。
    pub title: Option<String>,
    /// 种类。
    pub kind: Option<ToolKind>,
    /// 状态。
    pub status: Option<Status>,
    /// 产生的内容；给出时整份替换。
    pub content: Option<Vec<Content>>,
    /// 涉及的文件。
    pub locations: Option<Vec<Location>>,
    /// 调用的原始输入，写成一行 JSON，在权限请求里原样显示。
    pub input: Option<String>,
    /// 报告是否标明这是 MCP 工具调用；更新未提及时为 `None`。
    pub mcp: Option<bool>,
}

/// 权限选项的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionKind {
    /// 只允许这一次。
    AllowOnce,
    /// 允许并记住这个选择。
    AllowAlways,
    /// 只拒绝这一次。
    RejectOnce,
    /// 拒绝并记住这个选择。
    RejectAlways,
    /// 认不出的种类，按选项自己的文字处理。
    Other,
}

impl PermissionKind {
    /// 由协议里的名称得到种类。
    pub fn parse(name: Option<&str>) -> Self {
        match name {
            Some("allow_once") => Self::AllowOnce,
            Some("allow_always") => Self::AllowAlways,
            Some("reject_once") => Self::RejectOnce,
            Some("reject_always") => Self::RejectAlways,
            _ => Self::Other,
        }
    }

    /// 协议里的名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::AllowOnce => "allow_once",
            Self::AllowAlways => "allow_always",
            Self::RejectOnce => "reject_once",
            Self::RejectAlways => "reject_always",
            Self::Other => "other",
        }
    }

    /// 选它是否表示放行。
    pub fn allows(self) -> bool {
        matches!(self, Self::AllowOnce | Self::AllowAlways)
    }
}

/// 权限请求里的一个选项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionOption {
    /// 选项的编号，应答时原样带回。
    pub id: String,
    /// 选项的文字。
    pub name: String,
    /// 种类。
    pub kind: PermissionKind,
}

/// 配置选项的一个取值。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// 取值，设置时原样带回。
    pub value: String,
    /// 给人看的名称。
    pub name: String,
    /// 说明。
    pub description: Option<String>,
}

/// 会话的一个配置选项，例如模型、推理档位、权限模式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigOption {
    /// 选项的编号。
    pub id: String,
    /// 给人看的名称。
    pub name: String,
    /// 类别：`model`、`thought_level`、`mode` 等。
    pub category: Option<String>,
    /// 当前取值；agent 没有报告时为 `None`。
    pub current: Option<String>,
    /// 取自旧写法的 `models` 或 `modes`，设置时用 `session/set_model` 或 `session/set_mode`。
    pub legacy: bool,
    /// 可以取的值。
    pub values: Vec<Choice>,
}

/// 初始化的协商结果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Negotiated {
    /// agent 能否恢复保存的会话。
    pub load_session: bool,
    /// agent 能否分叉会话（实验性的 `session/fork`）。
    pub fork_session: bool,
    /// agent 报告的登录方式的名称。
    pub logins: Vec<String>,
    /// agent 报告的名称与版本。
    pub about: Option<String>,
}

/// 计划条目的进度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanStatus {
    /// 等待。
    Pending,
    /// 执行中。
    InProgress,
    /// 已结束。
    Completed,
}
/// 一条计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanEntry {
    /// 说明。
    pub content: String,
    /// 进度。
    pub status: PlanStatus,
}
/// 来自 agent 的会话更新。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// 用户文本。
    User(String),
    /// 回复片段。
    Agent {
        /// 内容。
        text: String,
        /// 消息编号。
        message: Option<String>,
    },
    /// 思考片段。
    Thought(String),
    /// 工具状态变化。
    Tool(ToolUpdate),
    /// 计划。
    Plan(Vec<PlanEntry>),
    /// 可用设置。
    Config(Vec<ConfigOption>),
    /// 可用命令。
    Commands(Vec<SlashCommand>),
    /// 上下文占用。
    Usage {
        /// 已用量。
        used: u64,
        /// 容量。
        size: u64,
    },
}

/// 当前会话允许的斜杠命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    /// 不含起始斜杠的命令名。
    pub name: String,
    /// 由 agent 提供的简短说明。
    pub description: String,
    /// 输入参数提示。
    pub hint: String,
}
