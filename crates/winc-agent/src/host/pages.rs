//! 生成任务列表和任务页。保留每个标签最近一次绘制的节点，只替换有变化的部分。
use super::*;
use crate::{
    acp::{Content, PermissionKind, StopReason},
    task::{Fail, Group},
    timeline::{Note, Outcome},
};
pub(super) fn label(t: &str) -> Json {
    obj([("type", s("text")), ("text", s(t))])
}
fn btn(id: &str, t: &str, primary: bool) -> Json {
    obj([
        ("type", s("button")),
        ("text", s(t)),
        ("id", s(id)),
        ("primary", flag(primary)),
    ])
}
fn row(nodes: Vec<Json>) -> Json {
    obj([
        ("type", s("box")),
        ("direction", s("row")),
        ("children", arr(nodes)),
    ])
}
fn fold(id: &str, title: &str, children: Vec<Json>) -> Json {
    obj([
        ("type", s("tabs")),
        ("id", s(id)),
        ("kind", s("disclosure")),
        ("titles", arr(vec![s(title)])),
        (
            "children",
            arr(vec![obj([("type", s("box")), ("children", arr(children))])]),
        ),
    ])
}
fn select(id: &str, options: Vec<Json>, current: Option<usize>) -> Json {
    obj([
        ("type", s("select")),
        ("id", s(id)),
        ("options", arr(options)),
        ("value", current.map_or(Json::Null, |i| num(i as f64))),
    ])
}
fn code(t: &str) -> Vec<Json> {
    let mut rest = t;
    let mut nodes = Vec::new();
    while !rest.is_empty() {
        let n = rest.floor_char_boundary(1900.min(rest.len()));
        nodes.push(obj([("type", s("code")), ("text", s(&rest[..n]))]));
        rest = &rest[n..];
    }
    nodes
}
impl Host {
    pub(super) fn draw(&mut self, tab: u64, page: &str, nodes: Vec<Json>) {
        self.send(
            "winc/render",
            obj([
                ("page", s(page)),
                ("tab", num(tab as f64)),
                ("nodes", arr(nodes)),
            ]),
        );
    }
    fn update(&mut self, tab: u64, page: &str, id: &str, node: Json) {
        self.send(
            "winc/update",
            obj([
                ("page", s(page)),
                ("tab", num(tab as f64)),
                ("id", s(id)),
                ("node", node),
            ]),
        );
    }
    pub(super) fn panel(&mut self) {
        let Some(tab) = self.panel else {
            return;
        };
        let Some(r) = &self.runner else {
            self.draw(
                tab,
                "agents",
                vec![label(
                    self.tr("请先打开本机文件夹。", "Open a local folder first."),
                )],
            );
            return;
        };
        let mut groups = Vec::new();
        let query = self.search.to_lowercase();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        for group in Group::ALL {
            let title = match group {
                Group::Running => self.tr("运行中", "Running"),
                Group::Waiting => self.tr("等待确认", "Needs approval"),
                Group::Review => self.tr("待查看", "Review"),
                Group::Failed => self.tr("失败", "Failed"),
                Group::Earlier => self.tr("更早", "Earlier"),
            };
            let mut tasks: Vec<_> = r
                .tasks()
                .filter(|t| {
                    t.group() == group
                        && format!("{} {}", t.agent, t.title().unwrap_or_default())
                            .to_lowercase()
                            .contains(&query)
                })
                .collect();
            tasks.sort_by_key(|t| std::cmp::Reverse(t.updated));
            if tasks.is_empty() {
                continue;
            }
            let items = tasks
                .into_iter()
                .map(|t| {
                    let mins = now.saturating_sub(t.updated / 1000) / 60;
                    let ago = match mins {
                        0 => self.tr("刚刚", "now").to_owned(),
                        1..60 => format!("{mins}{}", self.tr("分", "m")),
                        60..1440 => format!("{}{}", mins / 60, self.tr("小时", "h")),
                        _ => format!("{}{}", mins / 1440, self.tr("天", "d")),
                    };
                    obj([
                        ("id", s(&t.id)),
                        (
                            "text",
                            s(t.title().unwrap_or(self.tr("新任务", "New task"))),
                        ),
                        ("detail", s(ago)),
                        ("tooltip", s(format!("{} · {}", t.agent, t.cwd.display()))),
                    ])
                })
                .collect();
            groups.push(obj([
                ("id", s(group.name())),
                ("text", s(title)),
                ("expanded", flag(true)),
                ("items", arr(items)),
            ]));
        }
        let nodes = vec![
            row(vec![
                btn("new", self.tr("＋ 新建任务", "＋ New task"), true),
                btn("settings", self.tr("设置", "Settings"), false),
            ]),
            obj([
                ("type", s("input")),
                ("id", s("search")),
                ("placeholder", s(self.tr("搜索任务", "Search tasks"))),
                ("value", s(&self.search)),
            ]),
            obj([
                ("type", s("tree")),
                ("id", s("tasks")),
                ("items", arr(groups)),
            ]),
        ];
        self.draw(tab, "agents", nodes);
    }
    pub(super) fn render(&mut self, tab: u64) {
        let Some(t) = self.tabs.get(&tab) else {
            return;
        };
        let Some(task) = self.runner.as_ref().and_then(|r| r.task(&t.task)) else {
            return;
        };
        let nodes = self.nodes(task, t);
        let title = task
            .title()
            .unwrap_or(self.tr("新任务", "New task"))
            .to_owned();
        let Some(t) = self.tabs.get_mut(&tab) else {
            return;
        };
        let changed = title != t.title;
        t.title = title.clone();
        let old = std::mem::replace(&mut t.previous, nodes.clone());
        if changed {
            self.send(
                "winc/setTitle",
                obj([
                    ("page", s("task")),
                    ("tab", num(tab as f64)),
                    ("title", s(title)),
                ]),
            );
        }
        if old.len() != nodes.len() {
            self.draw(tab, "task", nodes);
        } else {
            for (before, node) in old.iter().zip(nodes) {
                if *before != node {
                    let id = text(before, "id").unwrap_or_default();
                    self.update(tab, "task", id, node);
                }
            }
        }
    }
    fn nodes(&self, task: &Task, t: &Tab) -> Vec<Json> {
        let mut header = vec![];
        let mut log = vec![];
        let mut controls = vec![];
        let editable = !task.elsewhere && task.timeline.entries().is_empty();
        if editable {
            header.push(row(vec![
                select(
                    "agent",
                    self.available.iter().map(|a| s(a.name)).collect(),
                    self.available.iter().position(|a| a.id == task.agent),
                ),
                select(
                    "place",
                    self.places
                        .iter()
                        .map(|p| {
                            s(format!(
                                "{} · {}",
                                p.branch.as_deref().unwrap_or("Git"),
                                p.path.display()
                            ))
                        })
                        .collect(),
                    self.places.iter().position(|p| p.path == task.cwd),
                ),
            ]));
        } else {
            header.push(label(&format!(
                "{} · {}",
                catalog::find(&task.agent).map_or(task.agent.as_str(), |a| a.name),
                task.cwd.display()
            )));
        }
        let entries = task.timeline.entries();
        // 页面有文字总量和节点数限制，优先保留最新内容和未决的权限卡片。
        let mut history = Vec::new();
        let mut pending = Vec::new();
        let mut room = 600_000usize;
        for (i, e) in entries.iter().enumerate().rev() {
            let ask = matches!(e,Entry::Ask(a) if a.outcome.is_none());
            if !ask && (room == 0 || history.len() >= 120) {
                continue;
            }
            let mut group = Vec::new();
            self.entry(&mut group, i, e);
            if ask {
                pending.push(group);
                continue;
            }
            let size = group.iter().map(|n| n.compact().len()).sum::<usize>();
            if size > room {
                room = 0;
                continue;
            }
            room -= size;
            history.push(group);
        }
        if history.len() + pending.len() < entries.len() {
            log.push(label(self.tr(
                "部分历史已省略，完整记录在会话文件中。",
                "Some history is hidden. The session file contains the full log.",
            )));
        }
        log.extend(history.into_iter().rev().flatten());
        log.extend(pending.into_iter().rev().flatten());
        if let Some(changes) = &task.changes
            && !changes.files.is_empty()
        {
            let title = format!(
                "{} {} · +{} −{}",
                changes.files.len(),
                self.tr("个工作区文件", "workspace files"),
                changes.added,
                changes.removed
            );
            let mut files = vec![btn("review", self.tr("标为已查看", "Mark reviewed"), false)];
            for (i, f) in changes.files.iter().enumerate().take(300) {
                files.push(btn(
                    &format!("review-{i}"),
                    &format!("{}  +{} −{}", f.path, f.added, f.removed),
                    false,
                ));
            }
            log.push(fold("changes", &title, files));
        }
        let busy = matches!(
            task.state,
            State::Running | State::Starting | State::Cancelling
        );
        if let State::Failed { fail, detail } = &task.state {
            let message = match fail {
                Fail::Auth => self.tr("请先登录", "Sign in first"),
                Fail::Program | Fail::Missing => self.tr(
                    "未找到程序，请安装或检查 ACP 命令",
                    "Install the agent or check its ACP command",
                ),
                Fail::Timeout => self.tr("启动超时", "Startup timed out"),
                Fail::Protocol => self.tr("需要 ACP v1", "ACP v1 required"),
                _ => self.tr("任务失败", "Task failed"),
            };
            log.push(label(message));
            log.extend(code(detail));
            if let Some(a) = catalog::find(&task.agent) {
                if let Some(url) = a.url {
                    log.push(obj([
                        ("type", s("link")),
                        ("text", s(a.name)),
                        ("url", s(url)),
                    ]));
                }
                if !a.login.is_empty() && matches!(a.id, "claude" | "codex" | "opencode") {
                    log.push(btn(
                        "login",
                        self.tr("在终端登录", "Sign in via terminal"),
                        false,
                    ));
                }
            }
        }
        if task.elsewhere {
            controls.push(label(self.tr(
                "另一窗口正在使用，只读",
                "Read only · open in another window",
            )));
        } else {
            controls.push(obj([
                ("type", s("input")),
                ("id", s("prompt")),
                ("value", s(&t.draft)),
                ("multiline", flag(true)),
                ("minLines", num(3.)),
                ("submit", s("enter")),
                ("images", flag(true)),
                (
                    "placeholder",
                    s(self.tr("描述任务，回车发送", "Describe a task and press Enter")),
                ),
            ]));
            if !t.images.is_empty() {
                controls.push(btn(
                    "clear",
                    &format!(
                        "{} × {}",
                        self.tr("移除图片", "Remove images"),
                        t.images.len()
                    ),
                    false,
                ));
            }
            let mut bottom = vec![];
            if let Some(session) = &task.session {
                for (i, o) in session.options.iter().enumerate() {
                    if o.values.is_empty() {
                        continue;
                    }
                    bottom.push(select(
                        &format!("config-{i}"),
                        o.values
                            .iter()
                            .map(|v| s(if v.name.is_empty() { &v.value } else { &v.name }))
                            .collect(),
                        o.values
                            .iter()
                            .position(|v| Some(&v.value) == o.current.as_ref()),
                    ));
                }
            }
            if !bottom.is_empty() {
                controls.push(row(bottom));
            }
            let mut bar = vec![select(
                "approval",
                vec![
                    s(self.tr("每次询问", "Ask each time")),
                    s(self.tr("本任务自动允许", "Auto-allow this task")),
                ],
                Some(usize::from(t.auto)),
            )];
            if let Some((used, size)) = task.usage {
                bar.push(label(&format!("{used}/{size}")));
            }
            if busy {
                if task.state == State::Starting {
                    bar.push(label(self.tr("正在启动…", "Starting…")));
                }
                bar.push(btn("stop", self.tr("停止", "Stop"), false));
            } else {
                bar.push(btn("send", self.tr("发送", "Send"), true));
            }
            controls.push(row(bar));
        }
        vec![
            obj([
                ("type", s("box")),
                ("id", s("header")),
                ("children", arr(header)),
            ]),
            obj([
                ("type", s("box")),
                ("id", s("log")),
                ("grow", flag(true)),
                ("anchor", s("end")),
                ("children", arr(log)),
            ]),
            obj([
                ("type", s("box")),
                ("id", s("composer")),
                ("drop", flag(true)),
                ("children", arr(controls)),
            ]),
        ]
    }
    fn entry(&self, log: &mut Vec<Json>, i: usize, e: &Entry) {
        match e {
            Entry::User { text, .. } => log.push(obj([
                ("type", s("box")),
                ("style", s("surface")),
                (
                    "children",
                    arr(if text.len() > 1900 {
                        code(text)
                    } else {
                        vec![label(text)]
                    }),
                ),
            ])),
            Entry::Agent { text } => log.push(obj([
                ("type", s("markdown")),
                (
                    "source",
                    s(&text[text.ceil_char_boundary(text.len().saturating_sub(250_000))..]),
                ),
                ("id", s(format!("reply-{i}"))),
            ])),
            Entry::Thought { text } => log.push(fold(
                &format!("thought-{i}"),
                self.tr("思考", "Thoughts"),
                code(text),
            )),
            Entry::Plan(plan) => {
                for p in plan {
                    log.push(label(&format!("{:?} · {}", p.status, p.content)));
                }
            }
            Entry::Tool { tool, .. } => {
                let mut children = Vec::new();
                for (j, c) in tool.content.iter().enumerate() {
                    match c {
                        Content::Text(v) => children.extend(code(v)),
                        Content::Diff { path, .. } => children.push(btn(
                            &format!("diff-{i}-{j}"),
                            &format!("{} · {path}", self.tr("差异", "Diff")),
                            false,
                        )),
                        Content::Other => {}
                    }
                }
                for (j, loc) in tool.locations.iter().enumerate() {
                    children.push(btn(&format!("file-{i}-{j}"), &loc.path, false));
                }
                log.push(fold(
                    &format!("tool-{i}"),
                    &format!(
                        "{} · {} · {}",
                        tool.kind.name(),
                        tool.status.name(),
                        tool.title
                    ),
                    children,
                ));
            }
            Entry::Ask(a) => {
                let mut card = vec![label(&format!("{} · {}", a.kind.name(), a.title))];
                card.extend(code(&a.input));
                for path in &a.paths {
                    card.extend(code(path));
                }
                match &a.outcome {
                    Some(Outcome::Chosen(o)) => card.push(label(&o.name)),
                    Some(Outcome::Cancelled) => card.push(label(self.tr("已取消", "Cancelled"))),
                    None => {
                        for (j, o) in a.options.iter().enumerate() {
                            card.push(btn(
                                &format!("answer-{}-{j}", a.token),
                                if o.name.is_empty() {
                                    o.kind.name()
                                } else {
                                    &o.name
                                },
                                o.kind == PermissionKind::AllowOnce,
                            ));
                        }
                        card.push(btn(
                            &format!("answer-{}-cancel", a.token),
                            self.tr("取消请求", "Cancel request"),
                            false,
                        ));
                    }
                }
                log.push(obj([
                    ("type", s("box")),
                    ("style", s("card")),
                    ("children", arr(card)),
                ]));
            }
            Entry::End(end) => {
                let reason = match &end.stop {
                    StopReason::EndTurn => self.tr("完成", "Done"),
                    StopReason::Cancelled => self.tr("已取消", "Cancelled"),
                    StopReason::Interrupted => self.tr("已中断", "Interrupted"),
                    other => other.name(),
                };
                log.push(obj([
                    ("type", s("text")),
                    (
                        "text",
                        s(format!(
                            "{reason} · {:.1} s",
                            end.ended.saturating_sub(end.started) as f64 / 1000.
                        )),
                    ),
                    ("muted", flag(true)),
                ]));
            }
            Entry::Note { note, detail } => {
                let name = match note {
                    Note::Agent => self.tr("智能体错误", "Agent error"),
                    Note::Interrupted => self.tr("已中断", "Interrupted"),
                    Note::Restarted => self.tr("无法恢复，已开启新会话", "Started a new session"),
                    Note::Oversized => self.tr("已跳过过长的消息", "Message too large"),
                };
                log.push(label(&format!("{name} {detail}")));
            }
        }
    }
}
