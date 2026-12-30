//! 生成任务列表和任务页。保留每个标签最近一次绘制的节点，只替换有变化的部分。
use super::*;
use crate::{
    acp::{Content, PermissionKind, PlanStatus, Status, StopReason, Tool, ToolKind},
    paths,
    task::{Fail, Group},
    timeline::{Ask, Note, Outcome},
};
use std::path::Path;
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
/// 卡片，内容之间留 12 像素：文件标签和它下面的操作按钮挨得太近会连成一组。`selected` 为真时带
/// 强调色的边框，用来标出等用户处理的事。
fn card(children: Vec<Json>, selected: bool) -> Json {
    let mut fields = vec![("type", s("box")), ("style", s("card")), ("gap", num(12.))];
    if selected {
        fields.push(("selected", flag(true)));
    }
    fields.push(("children", arr(children)));
    Json::object(fields)
}
fn row(nodes: Vec<Json>) -> Json {
    obj([
        ("type", s("box")),
        ("direction", s("row")),
        ("children", arr(nodes)),
    ])
}
fn fold(id: &str, title: &str, icon: &str, children: Vec<Json>) -> Json {
    obj([
        ("type", s("tabs")),
        ("id", s(id)),
        ("kind", s("disclosure")),
        ("titles", arr(vec![s(title)])),
        ("icons", arr(vec![s(icon)])),
        ("children", arr(vec![clipped(id, children)])),
    ])
}
/// 工具调用标题前用的图标：MCP 调用用插头，其余按工具种类。
fn tool_icon(kind: ToolKind, mcp: bool) -> &'static str {
    if mcp {
        return "winc:mcp";
    }
    match kind {
        ToolKind::Read => "winc:document",
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => "winc:edit",
        ToolKind::Search => "winc:search",
        ToolKind::Execute => "winc:terminal",
        ToolKind::Think => "winc:think",
        ToolKind::Fetch => "winc:globe",
        ToolKind::SwitchMode => "winc:configure",
        ToolKind::Other => "winc:build",
    }
}
/// 一轮里助手写下的文字，按出现顺序合并成可复制的回复；没有文字时为 `None`。
pub(super) fn reply_copy_text(entries: &[Entry], end: usize) -> Option<String> {
    let start = entries[..end]
        .iter()
        .rposition(|entry| matches!(entry, Entry::User { .. }))
        .map_or(0, |at| at + 1);
    let parts: Vec<&str> = entries[start..end]
        .iter()
        .filter_map(|entry| match entry {
            Entry::Agent { text } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}
/// 等用户确认的回滚或重跑，以及要回到的那条消息。
#[derive(Clone, Copy)]
struct Confirm<'a> {
    history: &'a History,
    text: &'a str,
}
impl Confirm<'_> {
    /// 等待确认的是不是点 `kind` 加 `i` 标识的按钮来的，即第 `i` 条消息下面（`user-` 开头）或
    /// 第 `i` 行结束处（`regenerate-` 开头）的按钮。
    fn clicked(&self, kind: &str, i: usize) -> bool {
        self.history.button == format!("{kind}{i}")
    }
}
/// 任务页里每条记录要用到的上下文。
struct EntryView<'a> {
    entries: &'a [Entry],
    /// 是否允许编辑自己的消息（未归档且不在别的窗口里）。
    editable: bool,
    can_rewind: bool,
    /// 可以从哪一轮的结束处分叉；没有时为空。
    fork_at: Option<usize>,
    /// 刚复制过、正显示对勾的复制按钮。
    copied: Option<&'a str>,
    /// 等用户确认的回滚或重跑。确认弹层贴着点过的那个按钮，画在按钮所在的记录旁边。
    confirm: Option<Confirm<'a>>,
}
/// 复制之后按钮上的对勾停留的时间（取自调参）：够看清“已经复制”，又不会让人以为复制按钮
/// 没了。
pub(super) const COPIED: Duration = Duration::from_millis(1500);
/// 折叠起来的内容超过这个高度（逻辑像素）时在框内滚动：一段很长的输出不该把后面的对话挤出视野。
const CLIP: f64 = 320.;
/// 纵排的框；`children` 可能很长时限制高度，超出部分滚动查看。
fn clipped(owner: &str, children: Vec<Json>) -> Json {
    let mut box_ = vec![("type", s("box"))];
    if !children.is_empty() {
        // 流式回复会替换整个对话列表，匿名滚动框的偏移会在更新时丢失。
        box_.push(("id", s(format!("body-{owner}"))));
        box_.push(("maxHeight", num(CLIP)));
    }
    box_.push(("children", arr(children)));
    Json::object(box_)
}
/// 小号文字的按钮：文件名这类次要的入口。
fn chip(id: &str, t: &str, tip: &str) -> Json {
    obj([
        ("type", s("button")),
        ("style", s("chip")),
        ("text", s(t)),
        ("id", s(id)),
        ("tooltip", s(tip)),
    ])
}
fn muted(t: &str) -> Json {
    obj([("type", s("text")), ("text", s(t)), ("muted", flag(true))])
}
fn spacer() -> Json {
    obj([("type", s("box"))])
}
fn icon(id: &str, t: &str, icon: &str, primary: bool) -> Json {
    shaded(id, t, icon, primary, None)
}
/// 同 [`icon`]，`tone` 是图标和文字的色调。
fn shaded(id: &str, t: &str, icon: &str, primary: bool, tone: Option<&str>) -> Json {
    let mut fields = vec![
        ("type", s("button")),
        ("id", s(id)),
        ("text", s(t)),
        ("icon", s(icon)),
        ("primary", flag(primary)),
        ("compact", flag(true)),
        ("subtle", flag(!primary)),
    ];
    if let Some(tone) = tone {
        fields.push(("tone", s(tone)));
    }
    Json::object(fields)
}
fn toolbar(nodes: Vec<Json>) -> Json {
    obj([
        ("type", s("box")),
        ("direction", s("row")),
        ("style", s("toolbar")),
        ("gap", num(4.)),
        ("children", arr(nodes)),
    ])
}
/// 一条细提示条：左边是带图标的说明，右边是文字样的次要操作和一个带边框的按钮。上下只留
/// 4 像素，与按钮悬停时的留白一致。
fn banner(id: &str, note: Json, actions: Vec<Json>) -> Json {
    let mut nodes = vec![note, spacer()];
    nodes.extend(actions);
    obj([
        ("type", s("box")),
        ("id", s(id)),
        ("style", s("surface")),
        ("pad", num(4.)),
        ("children", arr(vec![toolbar(nodes)])),
    ])
}
/// 文字样的按钮：没有边框和底色，悬停时才显现。
fn plain_button(id: &str, text: &str) -> Json {
    obj([
        ("type", s("button")),
        ("id", s(id)),
        ("text", s(text)),
        ("subtle", flag(true)),
    ])
}
/// 编辑已发出的消息时，主输入区上方的提示条。`latest` 为真时编辑的是最后一条消息。
fn editing_banner(zh: bool, latest: bool) -> Json {
    let note = match (zh, latest) {
        (true, true) => "正在编辑上一条消息",
        (true, false) => "正在编辑之前的消息",
        (false, true) => "Editing your last message",
        (false, false) => "Editing an earlier message",
    };
    let note = obj([
        ("type", s("text")),
        ("id", s("edit-note")),
        ("text", s(note)),
        ("muted", flag(true)),
        ("icon", s("winc:edit")),
    ]);
    banner(
        "editing",
        note,
        vec![plain_button(
            "discard-edit",
            if zh { "取消" } else { "Cancel" },
        )],
    )
}
/// 点过删除图标后，标题下面的提示条：说明删掉的是什么，右边是「取消」和「删除」。
fn delete_banner(zh: bool) -> Json {
    let note = obj([
        ("type", s("text")),
        ("id", s("delete-note")),
        (
            "text",
            s(if zh {
                "删除这个任务？会话和草稿将永久删除，项目文件保留。"
            } else {
                "Delete this task? Its chat and drafts are removed for good. Project files are kept."
            }),
        ),
        ("muted", flag(true)),
        ("icon", s("winc:delete")),
    ]);
    banner(
        "deleting",
        note,
        vec![
            plain_button("delete-cancel", if zh { "取消" } else { "Cancel" }),
            btn("delete-confirm", if zh { "删除" } else { "Delete" }, false),
        ],
    )
}
fn select(id: &str, options: Vec<Json>, current: Option<usize>, tip: &str, icon: &str) -> Json {
    obj([
        ("type", s("select")),
        ("id", s(id)),
        ("tooltip", s(tip)),
        ("icon", s(icon)),
        ("compact", flag(true)),
        ("opens", s("up")),
        ("options", arr(options)),
        ("value", current.map_or(Json::Null, |i| num(i as f64))),
    ])
}
fn matches_search(task: &Task, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let summary = format!(
        "{} {} {}",
        task.agent,
        task.title().unwrap_or_default(),
        task.cwd.display()
    );
    summary.to_lowercase().contains(query)
        || task
            .timeline
            .entries()
            .iter()
            .any(|e| matches!(e, Entry::User{text,..} if text.to_lowercase().contains(query)))
}
fn reply(i: usize, text: &str) -> Json {
    obj([
        ("type", s("markdown")),
        (
            "source",
            s(&text[text.ceil_char_boundary(text.len().saturating_sub(250_000))..]),
        ),
        ("id", s(format!("reply-{i}"))),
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
/// 工具调用的原始输入：是 JSON 时分行缩进，读起来省力；其余的原样显示。
fn pretty(input: &str) -> String {
    Json::parse(input).map_or_else(|| input.to_owned(), |value| value.write(2))
}
/// `text` 的第一行，截到 `max` 个字符；思考过程的标题用。
fn preview(text: &str, max: usize) -> &str {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    match line.char_indices().nth(max) {
        Some((end, _)) => line[..end].trim_end(),
        None => line,
    }
}
/// 一段经过的时间折成整秒。
fn elapsed_secs(started: u64, ended: u64) -> u64 {
    ended.saturating_sub(started) / 1000
}
/// 工作状态行的文字：启动阶段说正在启动，之后说工作中。
fn working_label(zh: bool, starting: bool, secs: u64) -> String {
    match (zh, starting) {
        (true, true) => format!("正在启动 {secs} 秒"),
        (true, false) => format!("工作中 {secs} 秒"),
        (false, true) => format!("Starting {secs}s"),
        (false, false) => format!("Working {secs}s"),
    }
}
/// 工作状态行：转圈图标加已经过的秒数。每秒由 [`Host::tick`] 只替换这个节点。
fn working_node(zh: bool, starting: bool, secs: u64) -> Json {
    obj([
        ("type", s("box")),
        ("id", s("working")),
        ("direction", s("row")),
        ("gap", num(6.)),
        (
            "children",
            arr(vec![
                obj([("type", s("progress")), ("kind", s("spinner"))]),
                obj([
                    ("type", s("text")),
                    ("text", s(working_label(zh, starting, secs))),
                    ("muted", flag(true)),
                ]),
            ]),
        ),
    ])
}
/// 在节点树中按标识找到节点。
pub(super) fn find<'a>(node: &'a Json, id: &str) -> Option<&'a Json> {
    if node.get("id").and_then(Json::as_str) == Some(id) {
        return Some(node);
    }
    if let Json::Object(fields) = node
        && let Some(Json::Array(children)) = fields.get("children")
    {
        return children.iter().find_map(|child| find(child, id));
    }
    None
}
/// 在节点树中按标识找到节点，供原地替换。
pub(super) fn find_mut<'a>(node: &'a mut Json, id: &str) -> Option<&'a mut Json> {
    if node.get("id").and_then(Json::as_str) == Some(id) {
        return Some(node);
    }
    if let Json::Object(fields) = node
        && let Some(Json::Array(children)) = fields.get_mut("children")
    {
        for child in children {
            if let Some(found) = find_mut(child, id) {
                return Some(found);
            }
        }
    }
    None
}
impl Host {
    pub(super) fn draw(&mut self, tab: u64, page: &str, nodes: Vec<Json>) {
        self.send(
            "winc/render",
            obj([
                ("page", s(page)),
                ("tab", num(tab as f64)),
                ("width", s("wide")),
                ("nodes", arr(nodes)),
            ]),
        );
    }
    pub(super) fn update(&mut self, tab: u64, page: &str, id: &str, node: Json) {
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
        let now = now_ms() / 1000;
        let item = |t: &Task| {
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
                (
                    "actions",
                    arr(vec![obj([
                        ("id", s(format!("archive:{}", t.id))),
                        (
                            "icon",
                            s(if t.archived {
                                "winc:unarchive"
                            } else {
                                "winc:archive"
                            }),
                        ),
                        (
                            "tooltip",
                            s(if t.archived {
                                self.tr("取消归档", "Unarchive")
                            } else {
                                self.tr("归档", "Archive")
                            }),
                        ),
                    ])]),
                ),
            ])
        };
        let mut add_group = |id: &str, title: &str, mut tasks: Vec<&Task>| {
            tasks.sort_by_key(|t| std::cmp::Reverse(t.updated));
            if tasks.is_empty() {
                return;
            }
            let count = tasks.len();
            let items = tasks.iter().map(|t| item(t)).collect();
            groups.push(obj([
                ("id", s(id)),
                ("text", s(format!("{title} {count}"))),
                ("expanded", flag(true)),
                ("items", arr(items)),
            ]));
        };
        for group in Group::ALL {
            let title = match group {
                Group::Running => self.tr("运行中", "Running"),
                Group::Waiting => self.tr("等待确认", "Needs approval"),
                Group::Review => self.tr("待查看", "Review"),
                Group::Failed => self.tr("失败", "Failed"),
                Group::Earlier => self.tr("更早", "Earlier"),
            };
            let tasks: Vec<_> = r
                .tasks()
                .filter(|t| !t.archived && t.group() == group && matches_search(t, &query))
                .collect();
            add_group(group.name(), title, tasks);
        }
        let archived: Vec<_> = r
            .tasks()
            .filter(|t| t.archived && matches_search(t, &query))
            .collect();
        add_group("archived", self.tr("已归档", "Archived"), archived);
        let nodes = vec![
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
    // 只更新当前 Markdown 节点。同步本地渲染快照，使下一次完整刷新仍可比较。
    pub(super) fn stream_reply(&mut self, tab: u64, at: usize) -> bool {
        let Some(t) = self.tabs.get_mut(&tab) else {
            return false;
        };
        let Some(Entry::Agent { text: body }) = self
            .runner
            .as_ref()
            .and_then(|r| r.task(&t.task))
            .and_then(|task| task.timeline.entries().get(at))
        else {
            return false;
        };
        let id = format!("reply-{at}");
        let Some(Json::Object(log)) = t.previous.get_mut(1) else {
            return false;
        };
        let Some(Json::Array(children)) = log.get_mut("children") else {
            return false;
        };
        let Some(node) = children
            .iter_mut()
            .rev()
            .find(|n| text(n, "id") == Some(&id))
        else {
            return false;
        };
        *node = reply(at, body);
        let replacement = node.clone();
        self.update(tab, "task", &id, replacement);
        true
    }
    /// 进行中的轮次每过一秒只替换工作状态行，不重发整个对话。
    pub(super) fn tick(&mut self) {
        let Some(r) = &self.runner else {
            return;
        };
        let now = now_ms();
        let zh = self.zh;
        let mut updates = Vec::new();
        for (&tab, t) in &mut self.tabs {
            let Some(task) = r.task(&t.task) else {
                continue;
            };
            let Some(turn) = &task.turn else {
                continue;
            };
            let node = working_node(
                zh,
                task.state == State::Starting,
                elapsed_secs(turn.started, now),
            );
            let Some(slot) = t
                .previous
                .iter_mut()
                .find_map(|node| find_mut(node, "working"))
            else {
                continue;
            };
            if *slot != node {
                *slot = node.clone();
                updates.push((tab, node));
            }
        }
        for (tab, node) in updates {
            self.update(tab, "task", "working", node);
        }
    }
    pub(super) fn render_composer(&mut self, tab: u64) {
        let Some(t) = self.tabs.get(&tab) else {
            return;
        };
        if t.previous.last().and_then(|n| text(n, "id")) != Some("composer") {
            self.render(tab);
            return;
        }
        let Some(task) = self.runner.as_ref().and_then(|r| r.task(&t.task)) else {
            return;
        };
        let node = self.composer(task, t, false);
        if let Some(old) = self.tabs.get_mut(&tab).and_then(|t| t.previous.last_mut())
            && *old != node
        {
            *old = node.clone();
            self.update(tab, "task", "composer", node);
        }
        self.tabs.get_mut(&tab).unwrap().refocus = false;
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
        t.refocus = false;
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
        let agent = catalog::find(&task.agent).map_or(task.agent.as_str(), |a| a.name);
        let project = task
            .cwd
            .file_name()
            .unwrap_or(task.cwd.as_os_str())
            .to_string_lossy();
        let place = self.places.iter().position(|p| p.path == task.cwd);
        if !task.elsewhere
            && !task.archived
            && task.timeline.entries().is_empty()
            && matches!(task.state, State::Ready)
        {
            let mut context = vec![muted(&project)];
            // 有分支可显示、或有别的工作树可选时才给下拉菜单。
            if self
                .places
                .first()
                .is_some_and(|place| place.branch.is_some())
                || self.places.len() > 1
            {
                context.push(select(
                    "place",
                    self.places
                        .iter()
                        .map(|p| {
                            let name = p
                                .path
                                .file_name()
                                .unwrap_or(p.path.as_os_str())
                                .to_string_lossy();
                            s(p.branch.as_deref().unwrap_or(&name))
                        })
                        .collect(),
                    place,
                    &task.cwd.to_string_lossy(),
                    "winc:git-branch",
                ));
            }
            context.push(spacer());
            let footer = obj([
                ("type", s("box")),
                ("maxWidth", num(680.)),
                ("style", s("flush")),
                ("children", arr(vec![toolbar(context)])),
            ]);
            let heading = obj([
                ("type", s("heading")),
                (
                    "text",
                    s(self.tr("想让智能体做什么？", "What should the agent do?")),
                ),
            ]);
            // 点过删除图标时，名称那一行的下面多一条确认，和输入区一样宽。
            let confirm = t.confirm_delete.then(|| {
                obj([
                    ("type", s("box")),
                    ("maxWidth", num(680.)),
                    ("children", arr(vec![delete_banner(self.zh)])),
                ])
            });
            return vec![obj([
                ("type", s("box")),
                ("id", s("welcome")),
                ("grow", flag(true)),
                ("align", s("center")),
                ("gap", num(10.)),
                (
                    "children",
                    arr(vec![heading, self.composer(task, t, true), footer]
                        .into_iter()
                        .chain(confirm)
                        .collect()),
                ),
            ])];
        }
        let mut log = Vec::new();
        let entries = task.timeline.entries();
        let editable = !task.elsewhere && !task.archived;
        let last_end = entries
            .iter()
            .rposition(|entry| matches!(entry, Entry::End(_)));
        let fork_at = (editable
            && task.turn.is_none()
            && task.session.as_ref().is_some_and(|session| session.fork))
        .then_some(last_end)
        .flatten();
        let can_rewind = t.can_rewind(task)
            && !self
                .reviews
                .get(&t.task)
                .is_some_and(review::Review::pending);
        let view = EntryView {
            entries,
            editable,
            can_rewind,
            fork_at,
            copied: t.copied.as_ref().map(|shown| shown.id.as_str()),
            // 确认弹层贴着点过的按钮，所以只在这个按钮还在页面上（还能回滚）时才画。
            confirm: t
                .history
                .as_ref()
                .filter(|_| can_rewind)
                .and_then(|history| {
                    let Entry::User { text, .. } = entries.get(history.at)? else {
                        return None;
                    };
                    Some(Confirm { history, text })
                }),
        };
        // 权限请求和触发它的工具调用算一件事：等批准时工具行由卡片代表；有了结果就并进工具行，
        // 选择写在标题后面，同一件事不占两行。
        let is_tool = |title: &str, at: usize| matches!(entries.get(at), Some(Entry::Tool { tool, .. }) if tool.title == title);
        // 并进工具行的权限请求：下标是请求的，值是工具调用的下标。
        let mut merged: Vec<Option<usize>> = vec![None; entries.len()];
        for (i, e) in entries.iter().enumerate() {
            let Entry::Ask(a) = e else {
                continue;
            };
            if a.outcome.is_none() {
                continue;
            }
            let tool = (i > 0 && is_tool(&a.title, i - 1))
                .then_some(i - 1)
                .or_else(|| is_tool(&a.title, i + 1).then_some(i + 1));
            if let Some(tool) = tool {
                merged[i] = Some(tool);
            }
        }
        let mut choices = std::collections::BTreeMap::new();
        for (ask, tool) in merged.iter().enumerate() {
            if let Some(at) = tool {
                choices.entry(*at).or_insert(ask);
            }
        }
        let pending_titles: std::collections::HashSet<_> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Ask(a) if a.outcome.is_none() => Some(a.title.as_str()),
                _ => None,
            })
            .collect();
        let hidden: Vec<bool> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| match e {
                // 还在等批准的工具调用由它的权限卡片代表。
                Entry::Tool { tool, .. } => {
                    tool.status == Status::Pending && pending_titles.contains(tool.title.as_str())
                }
                Entry::Ask(_) => merged[i].is_some(),
                _ => false,
            })
            .collect();
        // 页面有文字总量和节点数限制，优先保留最新内容和未决的权限卡片。
        let mut history = Vec::new();
        let mut pending = Vec::new();
        let mut room = 600_000usize;
        let mut omitted = false;
        for (i, e) in entries.iter().enumerate().rev() {
            let ask = matches!(e, Entry::Ask(a) if a.outcome.is_none());
            if hidden[i] {
                continue;
            }
            if !ask && (room == 0 || history.len() >= 120) {
                omitted = true;
                continue;
            }
            let mut group = Vec::new();
            // 智能体的名字标在一轮里显示出来的第一个条目前面。
            let mut before = i;
            while before > 0 && hidden[before - 1] {
                before -= 1;
            }
            if before > 0
                && matches!(entries[before - 1], Entry::User { .. })
                && !matches!(e, Entry::User { .. } | Entry::End(_))
            {
                group.push(obj([
                    ("type", s("text")),
                    ("id", s(format!("agent-meta-{i}"))),
                    ("icon", s("winc:generate")),
                    ("text", s(agent)),
                    ("muted", flag(true)),
                ]));
            }
            let choice = choices.get(&i).copied().and_then(|at| match &entries[at] {
                Entry::Ask(a) => Some((at, a)),
                _ => None,
            });
            self.entry(&mut group, i, e, &task.cwd, choice, &view);
            if ask {
                pending.push(group);
                continue;
            }
            let size = group.iter().map(|n| n.compact().len()).sum::<usize>();
            if size > room {
                room = 0;
                omitted = true;
                continue;
            }
            room -= size;
            history.push(group);
        }
        if omitted {
            log.push(label(self.tr(
                "部分历史已省略，完整记录在会话文件中。",
                "Some history is hidden. The session file contains the full log.",
            )));
        }
        log.extend(history.into_iter().rev().flatten());
        if let Some(turn) = &task.turn {
            log.push(working_node(
                self.zh,
                task.state == State::Starting,
                elapsed_secs(turn.started, now_ms()),
            ));
        }
        log.extend(pending.into_iter().rev().flatten());
        if let Some(review) = self.reviews.get(&task.id)
            && !task.elsewhere
            && !task.archived
            && task.turn.is_none()
            && !review.files.is_empty()
        {
            let mut rows = vec![muted(self.tr(
                "接受仅保留改动，不会暂存文件。",
                "Accept keeps the change without staging it.",
            ))];
            for (path, file) in &review.files {
                let action = |name: &str| format!("taskfile-{name}-{}", file.token);
                let name = path.to_string_lossy();
                rows.push(chip(
                    &action("diff"),
                    &name,
                    self.tr("查看任务差异", "View task diff"),
                ));
                if review.pending() {
                    if review.writing.as_ref().is_some_and(|(_, p)| p == path) {
                        rows.push(muted(self.tr("正在撤销…", "Undoing…")));
                    }
                } else if review.confirm.as_ref() == Some(&file.token) {
                    rows.push(muted(self.tr(
                        "恢复到此任务修改前的内容？",
                        "Restore the text from before this task?",
                    )));
                    rows.push(row(vec![
                        btn(&action("cancel"), self.tr("取消", "Cancel"), false),
                        btn(
                            &action("confirm"),
                            self.tr("确认撤销", "Confirm undo"),
                            false,
                        ),
                    ]));
                } else {
                    let mut actions =
                        vec![btn(&action("accept"), self.tr("接受", "Accept"), false)];
                    if file.safe && task.cwd == self.root {
                        actions.push(btn(&action("undo"), self.tr("撤销", "Undo"), false));
                    } else {
                        actions.push(muted(self.tr("无法安全撤销", "Undo unavailable")));
                    }
                    rows.push(row(actions));
                }
            }
            log.push(fold(
                "task-changes",
                &format!(
                    "{} · {}",
                    self.tr("本任务改动", "Task changes"),
                    review.files.len()
                ),
                "winc:diff",
                rows,
            ));
        }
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
            log.push(fold("changes", &title, "winc:git-branch", files));
        }
        if let State::Failed { fail, detail } = &task.state {
            let (message, tone) = match fail {
                Fail::Auth => (self.tr("请先登录", "Sign in first"), "warning"),
                Fail::Program | Fail::Missing => (
                    self.tr(
                        "未找到程序，请安装或检查 ACP 命令",
                        "Install the agent or check its ACP command",
                    ),
                    "error",
                ),
                Fail::Timeout => (self.tr("启动超时", "Startup timed out"), "error"),
                Fail::Protocol => (self.tr("需要 ACP v1", "ACP v1 required"), "error"),
                _ => (self.tr("任务失败", "Task failed"), "error"),
            };
            let mut notice = vec![obj([
                ("type", s("text")),
                ("text", s(message)),
                ("tone", s(tone)),
            ])];
            notice.push(clipped("failure", code(detail)));
            let mut help = Vec::new();
            if let Some(a) = catalog::find(&task.agent) {
                // 登录只在可能解决问题时才提：没有登录，或者 agent 没按协议报告，只在标准错误的
                // 末尾说了要先登录。
                if !a.login.is_empty()
                    && matches!(a.id, "claude" | "codex" | "opencode")
                    && login_helps(*fail, detail)
                {
                    help.push(btn(
                        "login",
                        self.tr("在终端登录", "Sign in via terminal"),
                        *fail == Fail::Auth,
                    ));
                }
                if let Some(url) = a.url {
                    help.push(obj([
                        ("type", s("link")),
                        (
                            "text",
                            s(self
                                .tr("{name} 的主页", "{name} homepage")
                                .replace("{name}", a.name)),
                        ),
                        ("url", s(url)),
                    ]));
                }
            }
            if !help.is_empty() {
                notice.push(obj([
                    ("type", s("box")),
                    ("direction", s("row")),
                    ("gap", num(12.)),
                    ("children", arr(help)),
                ]));
            }
            log.push(card(notice, false));
        }
        if task.state == State::Starting && task.turn.is_none() {
            log.push(muted(self.tr("正在启动…", "Starting…")));
        }
        // 顶部一行：智能体的名字，然后是任务名称和它后面的归档、删除图标。
        let idle = !task.elsewhere && task.turn.is_none();
        let mut top = vec![muted(&format!("{agent}   ·"))];
        top.extend(self.title_controls(task, t, idle));
        // 点过删除图标时，这一行的下面多一条确认。
        let mut header_children = vec![toolbar(top)];
        header_children.extend(t.confirm_delete.then(|| delete_banner(self.zh)));
        let header = obj([
            ("type", s("box")),
            ("id", s("header")),
            ("direction", s("row")),
            ("maxWidth", num(900.)),
            ("gap", num(12.)),
            ("children", arr(header_children)),
        ]);
        vec![
            header,
            obj([
                ("type", s("box")),
                ("id", s("log")),
                ("maxWidth", num(900.)),
                ("grow", flag(true)),
                ("anchor", s("end")),
                ("gap", num(10.)),
                ("children", arr(log)),
            ]),
            self.composer(task, t, false),
        ]
    }
    /// 任务名称和它后面的操作：空闲时点名称改名，改名时名称换成一个输入框，再往后是归档（已
    /// 归档时是恢复）和删除两个图标。`idle` 为假（另一窗口占用或正在运行）时只显示名称。
    fn title_controls(&self, task: &Task, t: &Tab, idle: bool) -> Vec<Json> {
        let name = task.title().unwrap_or(self.tr("新任务", "New task"));
        if !idle {
            return vec![muted(name)];
        }
        let title = match &t.rename {
            Some(value) => obj([
                ("type", s("input")),
                ("id", s("rename")),
                ("value", s(value)),
                ("placeholder", s(self.tr("任务名称", "Task name"))),
                // 一出现就取得焦点，光标落在末尾；失去焦点时保存，Esc 放弃。
                ("focus", flag(true)),
                ("keys", arr(vec![s("escape")])),
                // 输入框和名称差不多宽，名称两边的图标不用挪位置。
                ("autoWidth", flag(true)),
            ]),
            None => obj([
                ("type", s("button")),
                ("id", s("rename")),
                ("text", s(name)),
                ("tooltip", s(self.tr("重命名", "Rename"))),
                ("subtle", flag(true)),
                // 名称很长时缩短它，后面的图标留在同一行。
                ("shrink", flag(true)),
            ]),
        };
        let mut nodes = vec![title];
        // 还有待发消息时不能归档或删除：先处理队列。
        if t.queue.is_empty() {
            nodes.push(icon(
                "archive",
                if task.archived {
                    self.tr("恢复任务", "Restore")
                } else {
                    self.tr("归档", "Archive")
                },
                if task.archived {
                    "winc:unarchive"
                } else {
                    "winc:archive"
                },
                false,
            ));
            nodes.push(icon(
                "delete",
                self.tr("删除", "Delete"),
                "winc:delete",
                false,
            ));
        }
        nodes
    }
    fn composer(&self, task: &Task, t: &Tab, fresh: bool) -> Json {
        let mut controls = vec![];
        let busy = matches!(
            task.state,
            State::Running | State::Starting | State::Cancelling
        );
        if task.archived {
            controls.push(muted(self.tr(
                "已归档 · 点名称旁的图标恢复后继续",
                "Archived · Restore with the icon next to the name",
            )));
        } else if task.elsewhere {
            controls.push(muted(self.tr(
                "另一窗口正在使用，只读",
                "Read only · open in another window",
            )));
        } else {
            if !t.queue.is_empty() {
                let mut queue = vec![];
                for (id, v) in &t.queue {
                    queue.push(row(vec![
                        muted(preview(v, 58)),
                        chip(
                            &format!("dequeue-{id}"),
                            self.tr("取消", "Cancel"),
                            self.tr("从队列移除", "Remove from queue"),
                        ),
                    ]));
                }
                let name = if t.paused {
                    self.tr("队列已暂停", "Queue paused")
                } else {
                    self.tr("待发送", "Queued")
                };
                controls.push(fold(
                    "queue",
                    &format!("{name} · {}", t.queue.len()),
                    "winc:clock",
                    queue,
                ));
                if !busy {
                    controls.push(btn(
                        "resume-queue",
                        self.tr("继续发送", "Resume queue"),
                        false,
                    ));
                }
            }
            if let Some((_, value)) = &t.edit {
                // 编辑期间主输入区显示这条消息，草稿连同它的引用和图片留在状态里，结束编辑后原样回来。
                controls.push(editing_banner(
                    self.zh,
                    task.timeline
                        .entries()
                        .iter()
                        .rposition(|entry| matches!(entry, Entry::User { .. }))
                        == t.edit.as_ref().map(|(at, _)| *at),
                ));
                // 输入框一出现就取得焦点：点完编辑图标可以直接修改，回车发送。
                controls.push(obj([
                    ("type", s("input")),
                    ("id", s("revision")),
                    ("multiline", flag(true)),
                    ("minLines", num(if fresh { 3. } else { 2. })),
                    ("submit", s("enter")),
                    ("focus", flag(true)),
                    (
                        "placeholder",
                        s(self.tr("输入修改后的消息…", "Type the edited message…")),
                    ),
                    ("value", s(value)),
                ]));
            }
            // 编辑消息时只有它的文字在主输入区：草稿的引用、路径提示和图片先收起，结束编辑后回来。
            if t.edit.is_none() {
                let commands = t.commands(task);
                controls.push(obj([
                    ("type", s("input")),
                    ("id", s("prompt")),
                    ("pathChips", flag(true)),
                    ("commandChip", t.command_chip(task).map_or(Json::Null, s)),
                    (
                        "keys",
                        if t.lookup.cursor.is_some() {
                            arr(["up", "down", "enter", "tab", "shift+tab", "escape"]
                                .map(s)
                                .into())
                        } else if !commands.is_empty() {
                            arr(["up", "down", "enter", "tab", "escape"].map(s).into())
                        } else if t.command_cursor.is_some() && t.draft == "/" {
                            arr(vec![s("enter"), s("escape")])
                        } else {
                            Json::Null
                        },
                    ),
                    ("value", s(&t.draft)),
                    ("multiline", flag(true)),
                    ("minLines", num(if fresh { 3. } else { 2. })),
                    ("submit", s("enter")),
                    ("images", flag(true)),
                    ("focus", flag(t.refocus)),
                    (
                        "placeholder",
                        s(if fresh {
                            self.tr(
                                "描述任务，输入 @ 引用文件或目录…",
                                "Describe a task or type @ to reference a path…",
                            )
                        } else if busy {
                            self.tr(
                                "输入下一条消息，回车排队…",
                                "Type your next message and press Enter to queue…",
                            )
                        } else {
                            self.tr(
                                "回复智能体，输入 @ 引用路径，/ 选择指令…",
                                "Reply, type @ for files or / for commands…",
                            )
                        }),
                    ),
                ]));
                if let Some(cursor) = t.lookup.cursor {
                    controls.push(self.path_popup(t, cursor, fresh));
                } else if let Some(cursor) = t.command_cursor
                    && (!commands.is_empty() || t.draft == "/")
                {
                    controls.push(self.command_popup(&commands, cursor, t, fresh));
                }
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
            }
            let mut bar = vec![];
            let mut extra = vec![];
            // Agent 选择器一直留在输入框工具栏里。已有对话切换后会在下一条消息发送时
            // 把本地时间线作为上下文交给新的 agent。
            bar.push(select(
                "agent",
                self.available.iter().map(|a| s(a.name)).collect(),
                self.available.iter().position(|a| a.id == task.agent),
                self.tr("切换智能体", "Switch agent"),
                "winc:generate",
            ));
            if let Some(session) = &task.session {
                for (i, o) in session.options.iter().enumerate() {
                    if o.values.is_empty() {
                        continue;
                    }
                    let current = o
                        .values
                        .iter()
                        .position(|v| Some(&v.value) == o.current.as_ref());
                    let name = if o.name.is_empty() { &o.id } else { &o.name };
                    let menu = select(
                        &format!("config-{i}"),
                        o.values
                            .iter()
                            .map(|v| s(if v.name.is_empty() { &v.value } else { &v.name }))
                            .collect(),
                        current,
                        name,
                        "",
                    );
                    let visible = match o.category.as_deref().unwrap_or(&o.id) {
                        "model" => t.width >= 300,
                        "thought_level" => t.width >= 680,
                        _ => false,
                    };
                    let visible_configs = bar
                        .iter()
                        .filter(|node| text(node, "id").is_some_and(|id| id.starts_with("config-")))
                        .count();
                    if visible && current.is_some() && visible_configs < 2 {
                        bar.push(menu);
                    } else {
                        extra.push(toolbar(vec![muted(name), spacer(), menu]));
                    }
                }
            }
            let approval = select(
                "approval",
                vec![
                    s(self.tr("每次询问", "Ask each time")),
                    s(self.tr("本任务自动允许", "Auto-allow this task")),
                ],
                Some(usize::from(t.auto)),
                self.tr("审批方式", "Approvals"),
                "winc:lock",
            );
            if t.width < 360 && !t.auto {
                extra.push(toolbar(vec![approval]));
            } else {
                bar.push(approval);
            }
            if !extra.is_empty() {
                let tip = if t.options_open {
                    self.tr("收起设置", "Hide settings")
                } else {
                    self.tr("更多设置", "More settings")
                };
                bar.push(icon("options", tip, "winc:settings", false));
                if t.options_open {
                    // 设置浮层锚在工具栏里的设置按钮上，避免把输入框继续向下撑开。
                    controls.push(self.options_popup(extra));
                }
            }
            bar.push(spacer());
            if busy && task.state != State::Cancelling && t.width >= 420 {
                bar.push(icon(
                    "enqueue",
                    self.tr("加入队列", "Queue message"),
                    "winc:send",
                    false,
                ));
            }
            if let Some((used, size)) = task.usage
                && size > 0
                && t.width >= 380
            {
                // 旧版宿主将普通文本和空白等分剩余宽度。用按内容定宽的标签紧邻发送按钮。
                let percent = format!("{:.0}%", used as f64 * 100.0 / size as f64);
                let mut usage = chip("usage", &percent, &self.usage_tip(used, size));
                if let Json::Object(fields) = &mut usage {
                    fields.insert("ring".into(), num((used as f64 / size as f64).min(1.)));
                }
                bar.push(usage);
            }
            if busy {
                bar.push(icon("stop", self.tr("停止", "Stop"), "winc:stop", true));
            } else {
                bar.push(icon(
                    "send",
                    if t.queue.is_empty() {
                        self.tr("发送", "Send")
                    } else {
                        self.tr("加入队列", "Queue message")
                    },
                    "winc:send",
                    true,
                ));
            }
            controls.push(toolbar(bar));
            if t.usage_open
                && t.width >= 380
                && let Some((used, size)) = task.usage
                && size > 0
            {
                // 放在工具栏之后，让悬浮层的锚点落在工具栏底部，贴着上下文按钮显示。
                controls.push(self.usage_popup(used, size));
            }
        }
        obj([
            ("type", s("box")),
            ("id", s("composer")),
            // 编辑消息时不接收拖入的路径：它们属于草稿，这时看不见。
            ("drop", flag(t.edit.is_none())),
            ("style", s("card")),
            ("maxWidth", num(if fresh { 680. } else { 900. })),
            ("gap", num(4.)),
            ("children", arr(controls)),
        ])
    }
    /// 输入区的附加设置浮层。设置项数量会随智能体能力变化，放进浮层后输入区高度保持稳定。
    fn options_popup(&self, extra: Vec<Json>) -> Json {
        let mut children = vec![toolbar(vec![
            label(self.tr("输入设置", "Composer settings")),
            spacer(),
            plain_button("options-close", "×"),
        ])];
        children.push(obj([("type", s("separator"))]));
        children.extend(extra);
        obj([
            ("type", s("box")),
            ("id", s("options-popup")),
            ("style", s("card")),
            ("float", s("auto")),
            ("floatAnchor", s("options")),
            ("floatAlign", s("end")),
            ("maxWidth", num(360.)),
            ("pad", num(12.)),
            ("gap", num(8.)),
            ("children", arr(children)),
        ])
    }
    fn command_popup(
        &self,
        commands: &[&crate::acp::SlashCommand],
        cursor: usize,
        t: &Tab,
        fresh: bool,
    ) -> Json {
        let mut children = vec![toolbar(vec![
            muted(self.tr("指令", "Commands")),
            spacer(),
            plain_button("command-close", "×"),
        ])];
        if commands.is_empty() {
            children.push(muted(self.tr(
                "当前智能体尚未提供指令",
                "No commands provided by this agent yet",
            )));
        } else {
            let rows = commands
                .iter()
                .enumerate()
                .map(|(i, cmd)| {
                    let mut line = vec![label(&format!("/{}", cmd.name))];
                    if !cmd.description.is_empty() {
                        line.push(muted(&cmd.description));
                    }
                    obj([
                        ("type", s("box")),
                        ("id", s(format!("command-{i}"))),
                        ("click", flag(true)),
                        ("selected", flag(i == cursor.min(commands.len() - 1))),
                        ("gap", num(1.)),
                        ("children", arr(line)),
                    ])
                })
                .collect();
            children.push(obj([
                ("type", s("box")),
                ("id", s("command-list")),
                ("maxHeight", num(t.list_height(fresh))),
                ("gap", num(0.)),
                ("children", arr(rows)),
            ]));
            children.push(obj([("type", s("separator"))]));
            let hint = &commands[cursor.min(commands.len() - 1)].hint;
            children.push(muted(if hint.is_empty() {
                self.tr(
                    "↑↓ 选择    ↵ / Tab 补全    Esc 关闭",
                    "↑↓ Select    ↵ / Tab Complete    Esc Close",
                )
            } else {
                hint
            }));
        }
        obj([
            ("type", s("box")),
            ("id", s("command-popup")),
            ("float", s("above")),
            ("floatAnchor", s("prompt")),
            ("gap", num(4.)),
            ("children", arr(children)),
        ])
    }

    fn path_popup(&self, t: &Tab, cursor: usize, fresh: bool) -> Json {
        let query = context::query(&t.draft[..t.draft.len() - t.suffix]).map_or("", |(_, q)| q);
        let dir = query.rsplit_once('/').map_or("", |(dir, _)| dir);
        let start = cursor / search::PAGE * search::PAGE;
        let mut head = if dir.is_empty() {
            vec![muted(self.tr("文件", "Files"))]
        } else {
            vec![
                plain_button("paths-parent", "↑ .."),
                muted(&format!("{dir}/")),
            ]
        };
        head.push(spacer());
        if t.mentions.len() > search::PAGE {
            head.push(plain_button("paths-prev", "‹"));
            head.push(muted(&format!(
                "{} / {}",
                start / search::PAGE + 1,
                t.mentions.len().div_ceil(search::PAGE)
            )));
            head.push(plain_button("paths-next", "›"));
        }
        head.push(plain_button("paths-close", "×"));
        let mut children = vec![toolbar(head)];
        if t.lookup.busy {
            children.push(muted(self.tr("正在搜索路径…", "Finding paths…")));
        } else if t.mentions.is_empty() {
            children.push(muted(
                self.tr("没有匹配的文件或文件夹", "No matching files or folders"),
            ));
        } else {
            let rows = t
                .mentions
                .iter()
                .enumerate()
                .skip(start)
                .take(search::PAGE)
                .map(|(i, path)| {
                    self.path_row(
                        i,
                        path.strip_prefix(query)
                            .filter(|_| query.ends_with('/'))
                            .unwrap_or(path),
                        i == cursor,
                    )
                })
                .collect();
            children.push(obj([
                ("type", s("box")),
                ("id", s("paths-list")),
                ("gap", num(0.)),
                ("maxHeight", num(t.list_height(fresh))),
                ("children", arr(rows)),
            ]));
        }
        children.push(obj([("type", s("separator"))]));
        let keys = if t.width < 420 {
            self.tr(
                "↑↓ 选择   ↵ 引用   Tab 进入   Esc 关闭",
                "↑↓ Move  ↵ Add  Tab Open  Esc Close",
            )
        } else {
            self.tr(
                "↑ ↓  导航     ↵  引用     Tab  进入文件夹     Esc  关闭",
                "↑ ↓  Navigate     ↵  Reference     Tab  Open folder     Esc  Close",
            )
        };
        children.push(muted(keys));
        obj([
            ("type", s("box")),
            ("id", s("paths-popup")),
            ("float", s("above")),
            ("floatAnchor", s("prompt")),
            ("gap", num(4.)),
            ("children", arr(children)),
        ])
    }

    fn path_row(&self, i: usize, name: &str, selected: bool) -> Json {
        let folder = name.ends_with('/');
        let icon = if folder {
            "winc:folder"
        } else if name.ends_with(".md") {
            "winc:markdown"
        } else {
            "winc:file"
        };
        let mut cells = vec![obj([
            ("type", s("text")),
            ("icon", s(icon)),
            ("text", s(name)),
        ])];
        if folder {
            cells.push(obj([
                ("type", s("button")),
                ("id", s(format!("browse-{i}"))),
                ("text", s("›")),
                (
                    "tooltip",
                    s(self.tr("进入文件夹 (Tab)", "Open folder (Tab)")),
                ),
                ("subtle", flag(true)),
            ]));
        }
        obj([
            ("type", s("box")),
            ("id", s(format!("mention-{i}"))),
            ("direction", s("row")),
            ("click", flag(true)),
            ("selected", flag(selected)),
            ("pad", num(if folder { 0. } else { 3. })),
            ("children", arr(cells)),
        ])
    }

    /// 输入区上方的悬浮用量详情。只使用 agent 实际报告的上下文用量。
    fn usage_popup(&self, used: u64, size: u64) -> Json {
        let ratio = used as f64 / size as f64;
        let percent = format!("{:.0}%", ratio * 100.0);
        obj([
            ("type", s("box")),
            ("id", s("usage-popup")),
            ("float", s("above")),
            ("floatAnchor", s("usage")),
            ("maxWidth", num(420.)),
            ("pad", num(14.)),
            ("gap", num(10.)),
            (
                "children",
                arr(vec![
                    toolbar(vec![
                        label(self.tr("上下文用量", "Context usage")),
                        spacer(),
                        plain_button("usage-close", self.tr("关闭", "Close")),
                    ]),
                    toolbar(vec![
                        label(&format!("{used} / {size} tokens")),
                        spacer(),
                        label(&percent),
                    ]),
                    obj([
                        ("type", s("progress")),
                        ("kind", s("bar")),
                        ("value", num(ratio.min(1.))),
                    ]),
                    toolbar(vec![
                        muted(self.tr("剩余", "Remaining")),
                        spacer(),
                        label(&format!("{} tokens", size.saturating_sub(used))),
                    ]),
                ]),
            ),
        ])
    }
    pub(super) fn usage_tip(&self, used: u64, size: u64) -> String {
        format!(
            "{} · {used} / {size} tokens",
            self.tr("上下文用量", "Context usage")
        )
    }
    /// 工具种类的名称。
    fn tool_kind(&self, kind: ToolKind) -> &'static str {
        match kind {
            ToolKind::Read => self.tr("读取", "Read"),
            ToolKind::Edit => self.tr("修改", "Edit"),
            ToolKind::Delete => self.tr("删除", "Delete"),
            ToolKind::Move => self.tr("移动", "Move"),
            ToolKind::Search => self.tr("搜索", "Search"),
            ToolKind::Execute => self.tr("运行", "Run"),
            ToolKind::Think => self.tr("思考", "Think"),
            ToolKind::Fetch => self.tr("获取", "Fetch"),
            ToolKind::SwitchMode => self.tr("切换模式", "Switch mode"),
            ToolKind::Other => self.tr("工具", "Tool"),
        }
    }
    /// 工具调用的名称：种类加标题。标题已经以种类开头时不再重复，免得出现「读取 · 读取 src/main.rs」；
    /// 没有标题时只有种类。
    fn named(&self, kind: ToolKind, title: &str) -> String {
        let name = self.tool_kind(kind);
        match title.is_empty() {
            true => name.to_owned(),
            false if title.starts_with(name) => title.to_owned(),
            false => format!("{name} · {title}"),
        }
    }
    /// 工具调用的折叠标题：名称，后面依次是并进来的权限请求的选择、没有顺利完成时的状态。
    fn tool_title(&self, tool: &Tool, choice: Option<&Ask>) -> String {
        let mut title = self.named(tool.kind, &tool.title);
        if let Some(result) = choice.and_then(|ask| ask.outcome.as_ref()) {
            title.push_str(&format!(" · {}", self.outcome(result)));
        }
        let status = match tool.status {
            Status::Pending => self.tr("等待", "Waiting"),
            Status::InProgress => self.tr("进行中", "Running"),
            Status::Completed => "",
            Status::Failed => self.tr("失败", "Failed"),
            Status::Cancelled => self.tr("已取消", "Cancelled"),
        };
        // 请求被取消、工具也记成取消时，两个「已取消」只留一个。
        if !status.is_empty() && !title.ends_with(status) {
            title.push_str(&format!(" · {status}"));
        }
        title
    }
    /// 权限请求的结局怎么说：用户选的那一项，或者已取消。
    fn outcome<'a>(&self, outcome: &'a Outcome) -> &'a str {
        match outcome {
            Outcome::Chosen(o) => self.permission(o.kind, &o.name),
            Outcome::Cancelled => self.tr("已取消", "Cancelled"),
        }
    }
    /// 权限选项的文字：agent 给了名称就用它，没有时按种类。
    fn permission<'a>(&self, kind: PermissionKind, name: &'a str) -> &'a str {
        match name.is_empty() {
            false => name,
            true => match kind {
                PermissionKind::AllowOnce => self.tr("允许一次", "Allow once"),
                PermissionKind::AllowAlways => self.tr("始终允许", "Allow always"),
                PermissionKind::RejectOnce => self.tr("拒绝", "Reject"),
                PermissionKind::RejectAlways => self.tr("始终拒绝", "Reject always"),
                PermissionKind::Other => self.tr("选择", "Choose"),
            },
        }
    }
    /// 复制按钮：`copied` 为真时刚复制过，换成绿色的对勾，提示改为「已复制」。
    pub(super) fn copy_button(&self, id: &str, tip: &str, copied: bool) -> Json {
        match copied {
            true => shaded(
                id,
                self.tr("已复制", "Copied"),
                "winc:check",
                false,
                Some("success"),
            ),
            false => icon(id, tip, "winc:copy", false),
        }
    }
    /// 回滚或重跑的确认：悬浮在点过的那个按钮上方，左沿与按钮对齐，跟着按钮在对话里的位置走；
    /// 上方放不下时改到按钮下方。
    fn confirm_popover(&self, confirm: &Confirm<'_>) -> Json {
        let action = if confirm.history.resend {
            self.tr("重新运行", "Run again")
        } else {
            self.tr("回滚", "Roll back")
        };
        obj([
            ("type", s("box")),
            ("id", s("history-popover")),
            ("float", s("auto")),
            ("floatAnchor", s(&confirm.history.button)),
            ("floatAlign", s("start")),
            ("maxWidth", num(300.)),
            ("pad", num(14.)),
            ("gap", num(10.)),
            (
                "children",
                arr(vec![
                    label(&format!("{} · {}", action, preview(confirm.text, 30))),
                    muted(self.tr(
                        "将删除这条消息之后的对话。项目文件保留。",
                        "Later messages will be removed. Project files are kept.",
                    )),
                    toolbar(vec![
                        plain_button("history-cancel", self.tr("取消", "Cancel")),
                        btn("history-confirm", action, false),
                    ]),
                ]),
            ),
        ])
    }
    /// 文件的按钮：显示相对工作目录的写法，前面可带「差异」这样的 `prefix`，悬停提示给出完整路径。
    fn file_button(&self, id: &str, prefix: &str, path: &str, cwd: &Path) -> Json {
        chip(id, &format!("{prefix}{}", paths::relative(path, cwd)), path)
    }
    /// `choice` 是并进这一行的权限请求（它的下标和内容），只在 `e` 是工具调用时有。
    fn entry(
        &self,
        log: &mut Vec<Json>,
        i: usize,
        e: &Entry,
        cwd: &Path,
        choice: Option<(usize, &Ask)>,
        view: &EntryView<'_>,
    ) {
        match e {
            Entry::User { text, at } => {
                // 确认弹层贴着这条消息下面的按钮。操作行平时只在悬停时显示，等确认期间一直
                // 显示：指针移到弹层上之后它也不收起，弹层才有稳定的锚点。
                let confirm = view
                    .confirm
                    .filter(|c| c.clicked("user-rerun-", i) || c.clicked("user-rollback-", i));
                let meta = toolbar(vec![
                    spacer(),
                    muted(&format!("{} · {}", clock::stamp(*at), self.tr("你", "You"))),
                ]);
                let bubble = obj([
                    ("type", s("box")),
                    ("style", s("surface")),
                    ("align", s("end")),
                    ("maxWidth", num(660.)),
                    ("hover", flag(true)),
                    (
                        "children",
                        arr(if text.len() > 1900 {
                            code(text)
                        } else {
                            vec![label(text)]
                        }),
                    ),
                ]);
                let copy = format!("copy-user-{i}");
                let mut actions = vec![
                    spacer(),
                    self.copy_button(&copy, self.tr("复制", "Copy"), view.copied == Some(&copy)),
                ];
                if view.editable {
                    actions.push(icon(
                        &format!("edit-user-{i}"),
                        self.tr("编辑重发", "Edit & resend"),
                        "winc:edit",
                        false,
                    ));
                }
                if view.can_rewind {
                    actions.push(icon(
                        &format!("user-rollback-{i}"),
                        self.tr("回滚到这里", "Roll back here"),
                        "winc:history",
                        false,
                    ));
                    actions.push(icon(
                        &format!("user-rerun-{i}"),
                        self.tr("从此处重新运行", "Run again from here"),
                        "winc:restart",
                        false,
                    ));
                }
                let mut row = vec![
                    ("type", s("box")),
                    ("direction", s("row")),
                    ("style", s("toolbar")),
                    ("gap", num(4.)),
                ];
                if confirm.is_none() {
                    row.push(("reveal", s("previous")));
                }
                row.push(("children", arr(actions)));
                let actions = Json::object(row);
                log.push(obj([
                    ("type", s("box")),
                    ("gap", num(4.)),
                    ("children", arr(vec![meta, bubble, actions])),
                ]));
                // 弹层排在操作行之后：前端按顺序登记锚点，悬浮层要排在它锚定的控件后面才找得到。
                if let Some(confirm) = confirm {
                    log.push(self.confirm_popover(&confirm));
                }
            }
            Entry::Agent { text } => log.push(reply(i, text)),
            // 思考是散文，按正文显示成次要颜色；标题带上第一句，不展开也能认出是哪一段。
            Entry::Thought { text } => {
                let first = preview(text, 40);
                let title = match first.is_empty() {
                    true => self.tr("思考", "Thoughts").to_owned(),
                    false => format!("{} · {first}", self.tr("思考", "Thoughts")),
                };
                let lines = text
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(muted)
                    .collect();
                log.push(fold(&format!("thought-{i}"), &title, "winc:think", lines))
            }
            // 计划的各项排成一个紧凑的清单，行距比对话的条目小。
            Entry::Plan(plan) if !plan.is_empty() => {
                let items = plan
                    .iter()
                    .map(|p| match p.status {
                        PlanStatus::Completed => muted(&format!("✓ {}", p.content)),
                        PlanStatus::InProgress => obj([
                            ("type", s("text")),
                            (
                                "spans",
                                arr(vec![
                                    obj([("text", s("● "))]),
                                    obj([("text", s(&p.content)), ("bold", flag(true))]),
                                ]),
                            ),
                        ]),
                        PlanStatus::Pending => label(&format!("○ {}", p.content)),
                    })
                    .collect();
                log.push(obj([
                    ("type", s("box")),
                    ("gap", num(2.)),
                    ("children", arr(items)),
                ]));
            }
            Entry::Plan(_) => {}
            Entry::Tool { tool, .. } => {
                let mut children = Vec::new();
                let mut files = Vec::new();
                // 并进来的权限请求：它问的内容放在最前面。
                if let Some((at, ask)) = &choice {
                    children = code(&pretty(&ask.input));
                    files.extend(ask.paths.iter().enumerate().map(|(j, path)| {
                        self.file_button(&format!("askfile-{at}-{j}"), "", path, cwd)
                    }));
                }
                for (j, c) in tool.content.iter().enumerate() {
                    match c {
                        Content::Text(v) => children.extend(code(v)),
                        Content::Diff { path, .. } => files.push(self.file_button(
                            &format!("diff-{i}-{j}"),
                            &format!("{} · ", self.tr("差异", "Diff")),
                            path,
                            cwd,
                        )),
                        Content::Other => {}
                    }
                }
                for (j, loc) in tool.locations.iter().enumerate() {
                    // 并进来的权限请求里已经列过的文件不再重复。
                    let listed = choice
                        .is_some_and(|(_, ask)| ask.paths.iter().any(|path| path == &loc.path));
                    if !listed {
                        files.push(self.file_button(&format!("file-{i}-{j}"), "", &loc.path, cwd));
                    }
                }
                // 文件单独占一行：接着放别的按钮会被排到同一行去。
                if !files.is_empty() {
                    children.push(row(files));
                }
                let title = self.tool_title(tool, choice.map(|(_, ask)| ask));
                log.push(fold(
                    &format!("tool-{i}"),
                    &title,
                    tool_icon(tool.kind, tool.mcp),
                    children,
                ));
            }
            Entry::Ask(a) => {
                let title = self.named(a.kind, &a.title);
                let files: Vec<Json> = a
                    .paths
                    .iter()
                    .enumerate()
                    .map(|(j, path)| self.file_button(&format!("file-{i}-{j}"), "", path, cwd))
                    .collect();
                match &a.outcome {
                    // 有了结果的请求收成一行，输入和涉及的文件展开再看。
                    Some(outcome) => {
                        let result = self.outcome(outcome);
                        let mut children = code(&pretty(&a.input));
                        if !a.paths.is_empty() {
                            children.push(row(files));
                        }
                        log.push(fold(
                            &format!("ask-{i}"),
                            &format!("{title} · {result}"),
                            tool_icon(a.kind, false),
                            children,
                        ));
                    }
                    None => {
                        let mut fields = vec![
                            label(&title),
                            clipped(&format!("permission-{i}"), code(&pretty(&a.input))),
                        ];
                        if !a.paths.is_empty() {
                            fields.push(row(files));
                        }
                        for (j, o) in a.options.iter().enumerate() {
                            fields.push(btn(
                                &format!("answer-{}-{j}", a.token),
                                self.permission(o.kind, &o.name),
                                o.kind == PermissionKind::AllowOnce,
                            ));
                        }
                        fields.push(btn(
                            &format!("answer-{}-cancel", a.token),
                            self.tr("取消请求", "Cancel request"),
                            false,
                        ));
                        log.push(card(fields, true));
                    }
                }
            }
            Entry::End(end) => {
                let time = clock::stamp(end.ended);
                let reason = match &end.stop {
                    StopReason::EndTurn => self.tr("完成", "Done"),
                    StopReason::Cancelled => self.tr("已取消", "Cancelled"),
                    StopReason::Interrupted => self.tr("已中断", "Interrupted"),
                    other => other.name(),
                };
                let ms = end.ended.saturating_sub(end.started);
                let duration = if ms < 60_000 {
                    format!("{:.1}s", ms as f64 / 1000.)
                } else {
                    format!("{}m {}s", ms / 60_000, ms / 1000 % 60)
                };
                let mut actions = Vec::new();
                if reply_copy_text(view.entries, i).is_some() {
                    let copy = format!("copy-reply-{i}");
                    actions.push(self.copy_button(
                        &copy,
                        self.tr("复制回复", "Copy reply"),
                        view.copied == Some(&copy),
                    ));
                }
                if view.fork_at == Some(i) {
                    actions.push(icon(
                        &format!("fork-reply-{i}"),
                        self.tr("分叉对话", "Fork conversation"),
                        "winc:fork",
                        false,
                    ));
                }
                // 按钮的标识跟着这一行的位置走：同一轮可能不止一行结束，各行的按钮要分得开，
                // 确认弹层也才知道贴着哪一行。
                if view.can_rewind
                    && view.entries[..i]
                        .iter()
                        .any(|entry| matches!(entry, Entry::User { .. }))
                {
                    actions.push(icon(
                        &format!("regenerate-{i}"),
                        self.tr("重新生成回复", "Regenerate reply"),
                        "winc:restart",
                        false,
                    ));
                }
                actions.push(muted(&format!("{reason} · {duration}")));
                actions.push(muted(&time));
                log.push(toolbar(actions));
                // 弹层排在它锚定的按钮之后：前端按顺序登记锚点，悬浮层要排在控件后面才找得到。
                if let Some(confirm) = view.confirm.filter(|c| c.clicked("regenerate-", i)) {
                    log.push(self.confirm_popover(&confirm));
                }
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

/// 登录是否可能解决这次失败。
pub(super) fn login_helps(fail: Fail, detail: &str) -> bool {
    match fail {
        Fail::Auth => true,
        Fail::Exited | Fail::Launch | Fail::Session | Fail::Timeout => {
            crate::acp::sign_in_words(detail)
        }
        Fail::Missing | Fail::Program | Fail::Protocol => false,
    }
}

impl Tab {
    fn list_height(&self, fresh: bool) -> f64 {
        // 新任务的输入区在页面正中，已有消息时在底部。
        let height = self.height.unwrap_or(640);
        let room = if fresh { height / 2 } else { height };
        let reserve = if fresh { 160 } else { 220 };
        room.saturating_sub(reserve).clamp(56, 280) as f64
    }
}
