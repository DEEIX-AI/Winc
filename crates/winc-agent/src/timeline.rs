//! 会话记录：把协议事件按先后折成条目。
//!
//! 连续的文字片段并成一条消息；工具调用按编号就地更新；权限请求是一张卡片，用户选择后记下结果。

use std::collections::HashMap;

use winc_config::Json;

#[cfg(test)]
use crate::acp::ToolUpdate;
use crate::acp::Update;
use crate::acp::{PermissionOption, PlanEntry, Status, StopReason, Tool, ToolKind};
use crate::json::{list, string, text};

/// 说明的种类。界面按种类给出文字，细节原样附带。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    /// 一轮没有做完：进程退出或窗口关闭。
    Interrupted,
    /// agent 一侧的会话无法恢复，已经新建；之前的对话 agent 不再记得。
    Restarted,
    /// agent 报告了错误，细节是它的说明。
    Agent,
    /// 一条消息过长，被丢弃。
    Oversized,
}

impl Note {
    /// 会话文件里的名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::Interrupted => "interrupted",
            Self::Restarted => "restarted",
            Self::Agent => "agent",
            Self::Oversized => "oversized",
        }
    }

    /// 由会话文件里的名称得到种类；认不出时按中断。
    pub fn parse(name: &str) -> Self {
        match name {
            "restarted" => Self::Restarted,
            "agent" => Self::Agent,
            "oversized" => Self::Oversized,
            _ => Self::Interrupted,
        }
    }
}

/// 一次权限请求。
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// 卡片的标识，任务内唯一；页面用它认出点的是哪一张卡片。
    pub token: String,
    /// 请求的标题，agent 给出的原文。
    pub title: String,
    /// 操作的种类。
    pub kind: ToolKind,
    /// 调用的原始输入（一行 JSON），没有时为空。
    pub input: String,
    /// 涉及的文件。
    pub paths: Vec<String>,
    /// 可以选择的选项。
    pub options: Vec<PermissionOption>,
    /// 结果；还在等待用户时为 `None`。
    pub outcome: Option<Outcome>,
}

/// 权限请求的结果。
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// 用户选了这个选项。
    Chosen(PermissionOption),
    /// 这一轮被取消，请求没有等到选择。
    Cancelled,
}

/// 一轮的结束。
#[derive(Debug, Clone, PartialEq)]
pub struct TurnEnd {
    /// 开始的时间（Unix 毫秒）。
    pub started: u64,
    /// 结束的时间（Unix 毫秒）。
    pub ended: u64,
    /// 结束的原因。
    pub stop: StopReason,
}

/// 记录中的一个条目。
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// 用户发的一条消息，`at` 是发出的时间（Unix 毫秒）。
    User {
        /// 内容。
        text: String,
        /// 发出的时间（Unix 毫秒）。
        at: u64,
    },
    /// agent 的回复，Markdown。
    Agent {
        /// 内容。
        text: String,
    },
    /// agent 的思考过程。
    Thought {
        /// 内容。
        text: String,
    },
    /// 一次工具调用。
    Tool {
        /// 调用的编号。
        id: String,
        /// 调用的状态。
        tool: Tool,
    },
    /// agent 的计划。
    Plan(Vec<PlanEntry>),
    /// 一次权限请求与它的结果。
    Ask(Ask),
    /// 一轮的结束。
    End(TurnEnd),
    /// 说明：中断、错误、提醒。
    Note {
        /// 种类。
        note: Note,
        /// 细节，例如 agent 给出的错误说明；没有时为空。
        detail: String,
    },
}

/// 会话记录，以及按编号找到条目用的索引。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Timeline {
    entries: Vec<Entry>,
    tools: HashMap<String, usize>,
    messages: HashMap<String, usize>,
    /// 正在接续的回复与思考：后面的片段并进去，遇到别的事件就结束。
    agent: Option<usize>,
    thought: Option<usize>,
    /// 当前这一轮里的工具调用与计划，取消时用到。
    turn_tools: Vec<usize>,
    turn_plan: Option<usize>,
}

impl Timeline {
    /// 全部条目。
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn reply_index(&self) -> Option<usize> {
        self.agent
    }

    /// 是否有权限请求还在等用户选择。
    pub fn pending(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry, Entry::Ask(ask) if ask.outcome.is_none()))
    }

    /// 没有等到选择的权限请求的下标。
    pub fn unanswered(&self) -> impl Iterator<Item = usize> + '_ {
        self.entries.iter().enumerate().filter_map(|(at, entry)| {
            matches!(entry, Entry::Ask(ask) if ask.outcome.is_none()).then_some(at)
        })
    }

    /// 记下用户发出的一条消息，开始一轮。
    pub fn user(&mut self, text: String, at: u64) {
        self.close();
        // 上一轮的消息编号到此为止：有的 agent 每一轮都沿用同一个编号，新一轮的片段不能接进旧回复。
        self.messages.clear();
        self.tools.clear();
        self.entries.push(Entry::User { text, at });
        self.turn_tools.clear();
        self.turn_plan = None;
    }

    /// 并入一个更新，返回它是否是一次会改动文件的工具调用。
    pub fn apply(&mut self, update: &Update) -> bool {
        match update {
            Update::User(text) => {
                // agent 有时把用户的消息重发一遍（`user_message_chunk`）：已经记下的不重复记。
                if matches!(self.entries.last(), Some(Entry::User { text: own, .. }) if own == text)
                {
                    return false;
                }
                self.user(text.clone(), 0);
            }
            Update::Agent { text, message } => {
                let named = message
                    .as_ref()
                    .and_then(|id| self.messages.get(id).copied());
                let at = match named.or(self.agent) {
                    Some(at) => at,
                    None => {
                        self.close();
                        let at = self.entries.len();
                        self.entries.push(Entry::Agent {
                            text: String::new(),
                        });
                        if let Some(id) = message {
                            self.messages.insert(id.clone(), at);
                        }
                        at
                    }
                };
                self.close_thought();
                self.agent = Some(at);
                if let Some(Entry::Agent { text: own, .. }) = self.entries.get_mut(at) {
                    own.push_str(text);
                }
            }
            Update::Thought(text) => {
                let at = match self.thought {
                    Some(at) => at,
                    None => {
                        self.close();
                        let at = self.entries.len();
                        self.entries.push(Entry::Thought {
                            text: String::new(),
                        });
                        at
                    }
                };
                self.agent = None;
                self.thought = Some(at);
                if let Some(Entry::Thought { text: own, .. }) = self.entries.get_mut(at) {
                    own.push_str(text);
                }
            }
            Update::Tool(update) => {
                self.close();
                let mut edited = update.kind.is_some_and(ToolKind::writes);
                match self.tools.get(&update.id).copied() {
                    Some(at) => {
                        if let Some(Entry::Tool { tool, .. }) = self.entries.get_mut(at) {
                            edited |= tool.kind.writes();
                            tool.apply(update.clone());
                        }
                    }
                    None => {
                        let at = self.entries.len();
                        self.tools.insert(update.id.clone(), at);
                        self.entries.push(Entry::Tool {
                            id: update.id.clone(),
                            tool: Tool::new(update),
                        });
                        self.turn_tools.push(at);
                    }
                }
                return edited;
            }
            Update::Plan(entries) => {
                self.close();
                let at = match self.turn_plan {
                    Some(at) => at,
                    None => {
                        let at = self.entries.len();
                        self.turn_plan = Some(at);
                        self.entries.push(Entry::Plan(Vec::new()));
                        at
                    }
                };
                if let Some(Entry::Plan(plan)) = self.entries.get_mut(at) {
                    *plan = entries.clone();
                }
            }
            Update::Config(_) | Update::Commands(_) | Update::Usage { .. } => return false,
        }
        false
    }

    /// 加一张权限请求的卡片，返回它的下标。
    pub fn ask(&mut self, ask: Ask) -> usize {
        self.close();
        let at = self.entries.len();
        self.entries.push(Entry::Ask(ask));
        at
    }

    /// 记下权限请求的结果。
    pub fn resolve(&mut self, at: usize, outcome: Outcome) {
        if let Some(Entry::Ask(ask)) = self.entries.get_mut(at) {
            ask.outcome = Some(outcome);
        }
    }

    /// 结束当前的一轮。
    pub fn end(&mut self, end: TurnEnd) {
        self.close();
        self.entries.push(Entry::End(end));
        self.turn_tools.clear();
        self.turn_plan = None;
    }

    /// 把这一轮里还没有结束的工具调用标成已取消。
    pub fn cancel_open_tools(&mut self) {
        for at in self.turn_tools.drain(..) {
            if let Some(Entry::Tool { tool, .. }) = self.entries.get_mut(at)
                && !tool.status.finished()
            {
                tool.status = Status::Cancelled;
            }
        }
    }

    /// 加一条说明。
    pub fn note(&mut self, note: Note, detail: String) {
        self.close();
        self.entries.push(Entry::Note { note, detail });
    }

    /// 只保留前 `count` 个条目，供分叉出新任务。
    pub fn prefix(&self, count: usize) -> Self {
        let mut timeline = Self::default();
        for entry in self.entries.iter().take(count) {
            let at = timeline.entries.len();
            if let Entry::Tool { id, .. } = entry {
                timeline.tools.insert(id.clone(), at);
                timeline.turn_tools.push(at);
            }
            if matches!(entry, Entry::End(_)) {
                timeline.turn_tools.clear();
            }
            timeline.entries.push(entry.clone());
        }
        timeline
    }

    /// 结束正在接续的回复与思考。
    fn close(&mut self) {
        self.agent = None;
        self.thought = None;
    }

    /// 只结束正在接续的回复。
    fn close_thought(&mut self) {
        self.thought = None;
    }

    /// 会话文件中的写法。
    pub(crate) fn save(&self) -> Json {
        Json::Array(self.entries.iter().map(save_entry).collect())
    }

    /// 从会话文件读回，并重建索引。
    pub(crate) fn load(value: &Json) -> Self {
        let mut timeline = Self::default();
        for item in list(value, "entries") {
            let Some(mut entry) = load_entry(item) else {
                continue;
            };
            // 上次保存时没有等到选择：那一轮早已结束。
            if let Entry::Ask(ask) = &mut entry
                && ask.outcome.is_none()
            {
                ask.outcome = Some(Outcome::Cancelled);
            }
            let at = timeline.entries.len();
            if let Entry::Tool { id, .. } = &entry {
                timeline.tools.insert(id.clone(), at);
                timeline.turn_tools.push(at);
            }
            if matches!(entry, Entry::End(_)) {
                timeline.turn_tools.clear();
            }
            timeline.entries.push(entry);
        }
        timeline
    }

    /// 读回之后调用：上次保存时还在进行的工具调用不会再有下文。
    pub(crate) fn settle(&mut self) -> bool {
        let mut open = self
            .entries
            .iter()
            .rev()
            .find(|e| matches!(e, Entry::End(_) | Entry::User { .. }))
            .is_some_and(|e| matches!(e, Entry::User { .. }));
        self.turn_tools.clear();
        for entry in &mut self.entries {
            if let Entry::Tool { tool, .. } = entry
                && !tool.status.finished()
            {
                tool.status = Status::Cancelled;
                open = true;
            }
        }
        open
    }
}

/// 条目的写法。
fn save_entry(entry: &Entry) -> Json {
    match entry {
        Entry::User { text, at } => Json::object([
            ("type", string("user")),
            ("text", string(text)),
            ("at", Json::Number(*at as f64)),
        ]),
        Entry::Agent { text } => Json::object([("type", string("agent")), ("text", string(text))]),
        Entry::Thought { text } => {
            Json::object([("type", string("thought")), ("text", string(text))])
        }
        Entry::Tool { id, tool } => Json::object([
            ("type", string("tool")),
            ("id", string(id)),
            ("tool", tool.save()),
        ]),
        Entry::Plan(plan) => Json::object([
            ("type", string("plan")),
            (
                "entries",
                Json::Array(plan.iter().map(PlanEntry::save).collect()),
            ),
        ]),
        Entry::Ask(ask) => ask.save(),
        Entry::End(end) => Json::object([
            ("type", string("end")),
            ("started", Json::Number(end.started as f64)),
            ("ended", Json::Number(end.ended as f64)),
            ("stop", string(end.stop.name())),
        ]),
        Entry::Note { note, detail } => Json::object([
            ("type", string("note")),
            ("note", string(note.name())),
            ("detail", string(detail)),
        ]),
    }
}

/// 读回一个条目；写法不对时为 `None`。
fn load_entry(value: &Json) -> Option<Entry> {
    let time = |key: &str| {
        value
            .get(key)
            .and_then(Json::as_number)
            .filter(|n| *n >= 0.0)
            .map(|n| n as u64)
    };
    Some(match text(value, "type")? {
        "user" => Entry::User {
            text: text(value, "text")?.to_owned(),
            at: time("at")?,
        },
        "agent" => Entry::Agent {
            text: text(value, "text").unwrap_or_default().to_owned(),
        },
        "thought" => Entry::Thought {
            text: text(value, "text").unwrap_or_default().to_owned(),
        },
        "tool" => Entry::Tool {
            id: text(value, "id")?.to_owned(),
            tool: Tool::load(value.get("tool")?)?,
        },
        "plan" => Entry::Plan(
            list(value, "entries")
                .iter()
                .filter_map(PlanEntry::load)
                .collect(),
        ),
        "ask" => Entry::Ask(Ask::load(value)?),
        "end" => Entry::End(TurnEnd {
            started: time("started")?,
            ended: time("ended")?,
            stop: StopReason::parse(text(value, "stop").unwrap_or("end_turn")),
        }),
        // 认不出的条目留作一条说明，不因为一个条目丢掉整份记录。
        _ => Entry::Note {
            note: Note::parse(text(value, "note").unwrap_or("interrupted")),
            detail: text(value, "detail").unwrap_or_default().to_owned(),
        },
    })
}

impl Ask {
    /// 会话文件中的写法。
    fn save(&self) -> Json {
        Json::object([
            ("type", string("ask")),
            ("token", string(&self.token)),
            ("title", string(&self.title)),
            ("kind", string(self.kind.name())),
            ("input", string(&self.input)),
            (
                "paths",
                Json::Array(self.paths.iter().map(string).collect()),
            ),
            (
                "options",
                Json::Array(self.options.iter().map(PermissionOption::save).collect()),
            ),
            (
                "outcome",
                match &self.outcome {
                    None => Json::Null,
                    Some(Outcome::Cancelled) => string("cancelled"),
                    Some(Outcome::Chosen(option)) => option.save(),
                },
            ),
        ])
    }

    /// 从会话文件读回。
    fn load(value: &Json) -> Option<Self> {
        let outcome = match value.get("outcome") {
            None | Some(Json::Null) => None,
            Some(Json::String(cancelled)) if cancelled == "cancelled" => Some(Outcome::Cancelled),
            Some(option) => Some(Outcome::Chosen(PermissionOption::load(option)?)),
        };
        Some(Self {
            token: text(value, "token")?.to_owned(),
            title: text(value, "title").unwrap_or_default().to_owned(),
            kind: ToolKind::parse(text(value, "kind")),
            input: text(value, "input").unwrap_or_default().to_owned(),
            paths: list(value, "paths")
                .iter()
                .filter_map(|path| Json::as_str(path).map(str::to_owned))
                .collect(),
            options: list(value, "options")
                .iter()
                .filter_map(PermissionOption::load)
                .collect(),
            outcome,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(text: &str) -> Update {
        Update::Agent {
            text: text.to_owned(),
            message: None,
        }
    }

    fn call(id: &str, status: Status) -> Update {
        Update::Tool(ToolUpdate {
            id: id.to_owned(),
            title: Some(format!("调用 {id}")),
            kind: Some(ToolKind::Edit),
            status: Some(status),
            ..ToolUpdate::default()
        })
    }

    /// 连续的片段并成一条回复，中间隔着工具调用就是两条；工具调用按编号更新；取消后没有结束的
    /// 调用标成已取消。
    #[test]
    fn chunks_merge_and_tools_update_in_place() {
        let mut timeline = Timeline::default();
        timeline.user("你好".to_owned(), 10);
        assert!(!timeline.apply(&chunk("你")));
        timeline.apply(&chunk("好"));
        timeline.apply(&call("c1", Status::InProgress));
        timeline.apply(&chunk("改好了"));
        assert!(timeline.apply(&call("c1", Status::Completed)));
        timeline.apply(&call("c2", Status::Pending));
        timeline.cancel_open_tools();
        timeline.end(TurnEnd {
            started: 10,
            ended: 20,
            stop: StopReason::Cancelled,
        });
        let kinds = |timeline: &Timeline| {
            timeline
                .entries()
                .iter()
                .map(|entry| match entry {
                    Entry::User { .. } => "user",
                    Entry::Agent { text, .. } => match text.as_str() {
                        "你好" => "agent:你好",
                        "改好了" => "agent:改好了",
                        _ => "agent:?",
                    },
                    Entry::Tool { tool, .. } => match tool.status {
                        Status::Completed => "tool:ok",
                        Status::Cancelled => "tool:cancelled",
                        _ => "tool:?",
                    },
                    Entry::End(_) => "end",
                    _ => "other",
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(&timeline),
            [
                "user",
                "agent:你好",
                "tool:ok",
                "agent:改好了",
                "tool:cancelled",
                "end"
            ]
        );
    }

    /// 新的一轮里 agent 沿用上一轮的消息编号时，片段接在这一轮的新回复后面，不并进上一轮的回复。
    #[test]
    fn a_message_id_reused_in_a_later_turn_starts_a_new_reply() {
        let chunk = |text: &str| Update::Agent {
            text: text.to_owned(),
            message: Some("same".to_owned()),
        };
        let mut timeline = Timeline::default();
        timeline.user("第一问".to_owned(), 1);
        timeline.apply(&chunk("第一答"));
        timeline.end(TurnEnd {
            started: 1,
            ended: 2,
            stop: StopReason::EndTurn,
        });
        timeline.user("第二问".to_owned(), 3);
        timeline.apply(&chunk("第二答"));
        timeline.apply(&chunk("，还在继续"));
        let replies: Vec<&str> = (timeline.entries.iter())
            .filter_map(|entry| match entry {
                Entry::Agent { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(replies, ["第一答", "第二答，还在继续"]);
    }

    /// 写进会话文件再读回，条目相同；没有等到选择的权限请求记成取消，没有结束的工具调用也是。
    #[test]
    fn entries_survive_a_save() {
        let mut timeline = Timeline::default();
        timeline.user("第一条".to_owned(), 1);
        let at = timeline.ask(Ask {
            token: "k1".to_owned(),
            title: "运行 cargo test".to_owned(),
            kind: ToolKind::Execute,
            input: r#"{"command":"cargo test"}"#.to_owned(),
            paths: Vec::new(),
            options: Vec::new(),
            outcome: None,
        });
        timeline.resolve(at, Outcome::Cancelled);
        timeline.ask(Ask {
            token: "k2".to_owned(),
            title: "读取文件".to_owned(),
            kind: ToolKind::Read,
            input: String::new(),
            paths: vec!["/w/a.rs".to_owned()],
            options: Vec::new(),
            outcome: None,
        });
        timeline.apply(&call("c9", Status::InProgress));
        let saved = Json::object([("entries", timeline.save())]);
        let mut loaded = Timeline::load(&saved);
        timeline.resolve(timeline.entries().len() - 2, Outcome::Cancelled);
        assert_eq!(loaded, timeline);
        assert!(loaded.settle());
        assert_eq!(
            loaded.entries().last(),
            Some(&Entry::Tool {
                id: "c9".to_owned(),
                tool: Tool {
                    title: "调用 c9".to_owned(),
                    kind: ToolKind::Edit,
                    status: Status::Cancelled,
                    content: Vec::new(),
                    locations: Vec::new(),
                    mcp: false,
                },
            })
        );
    }
}
