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
fn fold(id: &str, title: &str, children: Vec<Json>) -> Json {
    obj([
        ("type", s("tabs")),
        ("id", s(id)),
        ("kind", s("disclosure")),
        ("titles", arr(vec![s(title)])),
        ("children", arr(vec![clipped(id, children)])),
    ])
}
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
fn clock(ms: u64) -> String {
    let seconds = (ms / 1000).min(i64::MAX as u64) as i64;
    let (hour, minute) = local_clock(seconds);
    format!("{hour:02}:{minute:02}")
}
#[cfg(unix)]
#[allow(unsafe_code)]
fn local_clock(seconds: i64) -> (i32, i32) {
    let time = seconds as libc::time_t;
    let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: localtime_r writes only to the initialized output buffer.
    if unsafe { libc::localtime_r(&time, tm.as_mut_ptr()).is_null() } {
        return (0, 0);
    }
    // SAFETY: localtime_r succeeded and initialized the output buffer.
    let tm = unsafe { tm.assume_init() };
    (tm.tm_hour, tm.tm_min)
}
#[cfg(windows)]
#[allow(unsafe_code)]
fn local_clock(seconds: i64) -> (i32, i32) {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let Some(ticks) = seconds
        .checked_add(11_644_473_600)
        .and_then(|s| u64::try_from(s).ok())
        .and_then(|s| s.checked_mul(10_000_000))
    else {
        return (0, 0);
    };
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (
        std::mem::MaybeUninit::<SYSTEMTIME>::zeroed(),
        std::mem::MaybeUninit::<SYSTEMTIME>::zeroed(),
    );
    let ok = unsafe {
        FileTimeToSystemTime(&file, utc.as_mut_ptr()) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), utc.as_ptr(), local.as_mut_ptr())
                != 0
    };
    if !ok {
        return (0, 0);
    }
    let local = unsafe { local.assume_init() };
    (i32::from(local.wHour), i32::from(local.wMinute))
}
#[cfg(not(any(unix, windows)))]
fn local_clock(seconds: i64) -> (i32, i32) {
    (((seconds / 3600) % 24) as i32, ((seconds / 60) % 60) as i32)
}
fn duration(started: u64, ended: u64) -> String {
    let seconds = ended.saturating_sub(started) as f64 / 1000.0;
    if seconds < 60.0 {
        format!("{seconds:.1} s")
    } else {
        format!("{}m {:.0}s", seconds as u64 / 60, seconds % 60.0)
    }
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
fn message_meta(t: &str) -> Json {
    obj([("type", s("text")), ("text", s(t)), ("muted", flag(true))])
}
fn spacer() -> Json {
    obj([("type", s("box"))])
}
fn icon(id: &str, t: &str, icon: &str, primary: bool) -> Json {
    obj([
        ("type", s("button")),
        ("id", s(id)),
        ("text", s(t)),
        ("icon", s(icon)),
        ("primary", flag(primary)),
        ("compact", flag(true)),
        ("subtle", flag(!primary)),
    ])
}
fn disabled_icon(id: &str, t: &str, icon: &str) -> Json {
    obj([
        ("type", s("button")),
        ("id", s(id)),
        ("text", s(t)),
        ("icon", s(icon)),
        ("compact", flag(true)),
        ("disabled", flag(true)),
        ("subtle", flag(true)),
    ])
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
        let agent = catalog::find(&task.agent).map_or(task.agent.as_str(), |a| a.name);
        let project = task
            .cwd
            .file_name()
            .unwrap_or(task.cwd.as_os_str())
            .to_string_lossy();
        let place = self.places.iter().position(|p| p.path == task.cwd);
        let branch = place.and_then(|i| self.places[i].branch.as_deref());
        if !task.elsewhere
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
            return vec![obj([
                ("type", s("box")),
                ("id", s("welcome")),
                ("grow", flag(true)),
                ("align", s("center")),
                ("gap", num(10.)),
                (
                    "children",
                    arr(vec![heading, self.composer(task, t, true), footer]),
                ),
            ])];
        }
        let mut log = Vec::new();
        let entries = task.timeline.entries();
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
        let hidden: Vec<bool> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| match e {
                // 还在等批准的工具调用由它的权限卡片代表。
                Entry::Tool { tool, .. } => {
                    tool.status == Status::Pending
                        && entries.iter().any(
                            |e| matches!(e, Entry::Ask(a) if a.outcome.is_none() && a.title == tool.title),
                        )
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
            let choice = merged
                .iter()
                .position(|tool| *tool == Some(i))
                .and_then(|at| match &entries[at] {
                    Entry::Ask(a) => Some((at, a)),
                    _ => None,
                });
            self.entry(&mut group, i, e, entries, agent, &task.cwd, choice);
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
        log.extend(pending.into_iter().rev().flatten());
        if let Some(review) = self.reviews.get(&task.id)
            && !task.elsewhere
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
            log.push(fold("changes", &title, files));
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
        if task.state == State::Starting {
            log.push(muted(self.tr("正在启动…", "Starting…")));
        }
        let context = match branch {
            Some(branch) => format!("{agent}   ·   {project}  /  {branch}"),
            None => format!("{agent}   ·   {project}"),
        };
        vec![
            obj([
                ("type", s("box")),
                ("id", s("header")),
                ("maxWidth", num(900.)),
                ("children", arr(vec![muted(&context)])),
            ]),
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
    fn composer(&self, task: &Task, t: &Tab, fresh: bool) -> Json {
        let mut controls = vec![];
        let busy = matches!(
            task.state,
            State::Running | State::Starting | State::Cancelling
        );
        if task.elsewhere {
            controls.push(muted(self.tr(
                "另一窗口正在使用，只读",
                "Read only · open in another window",
            )));
        } else {
            controls.push(obj([
                ("type", s("input")),
                ("id", s("prompt")),
                ("value", s(&t.draft)),
                ("multiline", flag(true)),
                ("minLines", num(if fresh { 3. } else { 2. })),
                ("submit", s("enter")),
                ("images", flag(true)),
                (
                    "placeholder",
                    s(if fresh {
                        self.tr(
                            "描述任务，输入 @ 引用文件或目录…",
                            "Describe a task or type @ to reference a path…",
                        )
                    } else {
                        self.tr(
                            "回复智能体，输入 @ 引用路径…",
                            "Reply or type @ to reference a path…",
                        )
                    }),
                ),
            ]));
            for (i, path) in t.mentions.iter().enumerate() {
                let mut line = vec![chip(
                    &format!("mention-{i}"),
                    path,
                    self.tr("引用路径", "Reference path"),
                )];
                if path.ends_with('/') {
                    line.push(chip(
                        &format!("browse-{i}"),
                        self.tr("进入", "Browse"),
                        path,
                    ));
                }
                controls.push(row(line));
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
            let mut bar = vec![];
            let mut extra = vec![];
            if fresh {
                bar.push(select(
                    "agent",
                    self.available.iter().map(|a| s(a.name)).collect(),
                    self.available.iter().position(|a| a.id == task.agent),
                    self.tr("智能体", "Agent"),
                    "winc:generate",
                ));
            }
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
                        "thought_level" => t.width >= 620,
                        _ => false,
                    };
                    if visible && current.is_some() && bar.len() < 2 {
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
            if t.width < 340 && !t.auto {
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
                    controls.extend(extra);
                }
            }
            bar.push(spacer());
            if let Some((used, size)) = task.usage
                && size > 0
                && t.width >= 380
            {
                // 旧版宿主将普通文本和空白等分剩余宽度。用按内容定宽的标签紧邻发送按钮。
                let percent = format!("{:.0}%", used as f64 * 100.0 / size as f64);
                bar.push(chip("usage", &percent, &self.usage_tip(used, size)));
            }
            if busy {
                bar.push(icon("stop", self.tr("停止", "Stop"), "winc:stop", true));
            } else {
                bar.push(icon("send", self.tr("发送", "Send"), "winc:send", true));
            }
            controls.push(toolbar(bar));
        }
        obj([
            ("type", s("box")),
            ("id", s("composer")),
            ("drop", flag(true)),
            ("style", s("card")),
            ("maxWidth", num(if fresh { 680. } else { 900. })),
            ("gap", num(4.)),
            ("children", arr(controls)),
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
    /// 文件的按钮：显示相对工作目录的写法，前面可带「差异」这样的 `prefix`，悬停提示给出完整路径。
    fn file_button(&self, id: &str, prefix: &str, path: &str, cwd: &Path) -> Json {
        chip(id, &format!("{prefix}{}", paths::relative(path, cwd)), path)
    }
    /// `choice` 是并进这一行的权限请求（它的下标和内容），只在 `e` 是工具调用时有。
    #[allow(clippy::too_many_arguments)]
    fn entry(
        &self,
        log: &mut Vec<Json>,
        i: usize,
        e: &Entry,
        entries: &[Entry],
        agent: &str,
        cwd: &Path,
        choice: Option<(usize, &Ask)>,
    ) {
        match e {
            Entry::User { text, at } => {
                let mut body = vec![obj([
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
                ])];
                body.insert(
                    0,
                    message_meta(&format!("{} · {}", clock(*at), self.tr("你", "You"))),
                );
                body.push(obj([
                    ("type", s("box")),
                    ("direction", s("row")),
                    ("reveal", s("hover")),
                    (
                        "children",
                        arr(vec![
                            icon(
                                &format!("user-copy-{i}"),
                                self.tr("复制", "Copy"),
                                "winc:copy",
                                false,
                            ),
                            icon(
                                &format!("user-edit-{i}"),
                                self.tr("编辑", "Edit"),
                                "winc:format",
                                false,
                            ),
                            icon(
                                &format!("user-rollback-{i}"),
                                self.tr("回滚到这里", "Roll back here"),
                                "winc:history",
                                false,
                            ),
                            icon(
                                &format!("user-rerun-{i}"),
                                self.tr("从此处重新运行", "Run again from here"),
                                "winc:restart",
                                false,
                            ),
                        ]),
                    ),
                ]));
                log.push(obj([
                    ("type", s("box")),
                    ("align", s("end")),
                    ("maxWidth", num(660.)),
                    ("gap", num(2.)),
                    ("children", arr(body)),
                ]));
            }
            Entry::Agent { text } => {
                let source = &text[text.ceil_char_boundary(text.len().saturating_sub(250_000))..];
                log.push(obj([
                    ("type", s("box")),
                    ("gap", num(4.)),
                    (
                        "children",
                        arr(vec![
                            row(vec![disabled_icon(
                                &format!("agent-meta-{i}"),
                                agent,
                                "winc:generate",
                            )]),
                            obj([
                                ("type", s("markdown")),
                                ("source", s(source)),
                                ("id", s(format!("reply-{i}"))),
                            ]),
                        ]),
                    ),
                ]));
            }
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
                log.push(fold(&format!("thought-{i}"), &title, lines))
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
                log.push(fold(&format!("tool-{i}"), &title, children));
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
                let reason = match &end.stop {
                    StopReason::EndTurn => self.tr("完成", "Done"),
                    StopReason::Cancelled => self.tr("已取消", "Cancelled"),
                    StopReason::Interrupted => self.tr("已中断", "Interrupted"),
                    other => other.name(),
                };
                let user = entries[..i]
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(at, entry)| matches!(entry, Entry::User { .. }).then_some(at));
                let mut footer = vec![message_meta(&format!(
                    "{reason} · {} · {}",
                    clock(end.ended),
                    duration(end.started, end.ended)
                ))];
                if let Some(user) = user {
                    footer.push(icon(
                        &format!("regenerate-{user}"),
                        self.tr("重新生成回复", "Regenerate reply"),
                        "winc:restart",
                        false,
                    ));
                }
                log.push(row(footer));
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
