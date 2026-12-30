//! 智能体插件的事件循环。输入线程只拆帧，全部任务和标签状态由主循环维护。
mod clock;
mod compose;
mod context;
mod events;
mod pages;
mod review;
mod search;
#[cfg(test)]
mod tests;
mod wire;
use crate::{
    catalog,
    engine::{Attention, Change, ForkError, Process, Runner, Signal, Timing},
    git,
    json::{count, list, string as s, text, words},
    paths,
    store::Store,
    task::{State, Task},
    timeline::Entry,
};
use Json::{Array as arr, Bool as flag, Number as num};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
use winc_config::Json;
/// 清单里的插件标识。
pub(super) const PLUGIN: &str = "winc.agents";
fn obj<const N: usize>(fields: [(&str, Json); N]) -> Json {
    Json::object(fields)
}
fn event(method: &str, params: Json) -> Json {
    obj([
        ("jsonrpc", s("2.0")),
        ("method", s(method)),
        ("params", params),
    ])
}
#[derive(Default)]
struct Tab {
    task: String,
    width: u64,
    height: Option<u64>,
    options_open: bool,
    usage_open: bool,
    draft: String,
    submitted: Option<String>,
    mentions: Vec<String>,
    lookup: search::Search,
    /// 光标后保留的正文字节数。
    suffix: usize,
    command_cursor: Option<usize>,
    queue: std::collections::VecDeque<(String, String)>,
    paused: bool,
    edit: Option<(usize, String)>,
    /// 编辑结束后让回到页面的草稿输入框取得焦点，画过一次就作废。
    refocus: bool,
    /// 正在改名时输入框里的文字。
    rename: Option<String>,
    /// 删除图标点过一次，等用户确认。
    confirm_delete: bool,
    /// 等用户确认的回滚或重跑。
    history: Option<History>,
    /// 刚复制过的消息按钮，正显示着对勾。
    copied: Option<Copied>,
    save_at: Option<std::time::Instant>,
    images: Vec<Json>,
    auto: bool,
    previous: Vec<Json>,
    title: String,
}
/// 等用户确认的回滚或重跑。
struct History {
    /// 要回到的消息在对话记录里的位置。
    at: usize,
    /// 确认后是否立即重发这条消息。
    resend: bool,
    /// 点的是哪个按钮：「重新生成回复」「从此处重新运行」或「回滚到这里」之一的标识。确认弹层
    /// 贴着它显示，所以记下的是按钮本身，而不只是它所在的消息。
    button: String,
}
/// 刚复制过的按钮：标识、原来的悬停提示和换回原图标的时刻。
struct Copied {
    id: String,
    tip: String,
    until: std::time::Instant,
}
#[derive(Default)]
struct Host {
    zh: bool,
    root: PathBuf,
    runner: Option<Runner>,
    panel: Option<u64>,
    tabs: BTreeMap<u64, Tab>,
    /// 当前标签是本插件的任务页时，它的标签号。
    active: Option<u64>,
    search: String,
    places: Vec<git::Worktree>,
    preferred: String,
    available: Vec<&'static catalog::Agent>,
    next: u64,
    editor_request: Option<(u64, Option<String>)>,
    reviews: BTreeMap<String, review::Review>,
    /// 这次事件把等待中的确认收掉了（页面上的确认弹层要撤掉）的任务页标签号，处理完事件后重画。
    dismissed: Option<u64>,
    out: Vec<Json>,
}
impl Host {
    fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.zh { zh } else { en }
    }
    fn send(&mut self, method: &str, params: Json) {
        self.out.push(event(method, params));
    }
    fn request(&mut self, method: &str, params: Json) {
        self.next += 1;
        let mut msg = event(method, params);
        if let Json::Object(fields) = &mut msg {
            fields.insert("id".into(), num(self.next as f64));
        }
        self.out.push(msg);
    }
    fn notify(&mut self, message: &str) {
        self.send("winc/notify", obj([("message", s(message))]));
    }
    fn setup(&mut self, p: &Json) {
        let settings = p.get("settings").unwrap_or(&Json::Null);
        self.preferred = text(settings, "defaultAgent")
            .unwrap_or("claude")
            .to_owned();
        let overrides = catalog::builtin()
            .iter()
            .filter_map(|a| Some((a.id.to_owned(), words(text(settings, a.id)?))))
            .collect();
        let starts = catalog::starts(&overrides);
        self.available = starts
            .iter()
            .filter(|a| {
                matches!(a.agent.id, "claude" | "codex" | "opencode")
                    || crate::locate::program(&a.command[0]).is_some()
            })
            .map(|a| a.agent)
            .collect();
        if let Some(r) = &mut self.runner {
            r.set_starts(starts);
        }
    }
    fn workspace(&mut self, p: &Json) {
        self.flush_drafts(true);
        if let Some(mut r) = self.runner.take() {
            r.shutdown();
        }
        self.tabs.clear();
        self.editor_request = None;
        self.reviews.clear();
        self.active = None;
        self.places.clear();
        self.search.clear();
        if text(p, "remote").is_some()
            || p.get("remote")
                .is_some_and(|r| !matches!(r, Json::Null | Json::Bool(false)))
        {
            return;
        }
        let Some(path) = text(p, "path")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
        else {
            return;
        };
        let Ok(store) = Store::open(winc_config::files::cache_dir(), &path) else {
            self.notify(self.tr("无法打开会话目录", "Cannot open session folder"));
            return;
        };
        let mut r = Runner::new(
            store,
            Box::new(Process),
            Timing::default(),
            ("winc", env!("CARGO_PKG_VERSION")),
        );
        r.load();
        self.root = path.clone();
        self.places = places(&path, git::worktrees(&path));
        self.runner = Some(r);
    }
    fn refresh(&mut self) {
        self.restore_copies();
        self.flush_drafts(false);
        self.search_results();
        let Some(r) = &mut self.runner else {
            return;
        };
        let changes = r.poll();
        if !changes.is_empty() {
            let mut redraw = false;
            for change in changes {
                match change {
                    Signal::List => redraw = true,
                    Signal::Reply(id, at) => {
                        if let Some((&tab, _)) = self.tabs.iter().find(|(_, t)| t.task == id)
                            && !self.stream_reply(tab, at)
                        {
                            self.render(tab);
                        }
                    }
                    Signal::Task(id) => {
                        if let Some(review) = self.reviews.get_mut(&id)
                            && let Some(task) = self.runner.as_ref().and_then(|r| r.task(&id))
                        {
                            review.finish(task);
                        }
                        let tabs: Vec<_> = self
                            .tabs
                            .iter()
                            .filter(|(_, t)| t.task == id)
                            .map(|(k, _)| *k)
                            .collect();
                        for tab in tabs {
                            self.advance(tab, false);
                            self.render(tab);
                        }
                    }
                    Signal::Attention(id, why) => {
                        redraw = true;
                        if why == Attention::Permission
                            && self.tabs.values().any(|t| t.task == id && t.auto)
                            && self.allow_once(&id)
                        {
                            continue;
                        }
                        if why == Attention::Finished
                            && self
                                .tabs
                                .values()
                                .any(|t| t.task == id && !t.paused && !t.queue.is_empty())
                        {
                            continue;
                        }
                        // 任务页正开着时，等待确认、失败和完成都显示在页面里，不再另外提醒。
                        if self
                            .active
                            .and_then(|tab| self.tabs.get(&tab))
                            .is_some_and(|t| t.task == id)
                        {
                            continue;
                        }
                        let label = match why {
                            Attention::Permission => self.tr("等待确认", "Needs approval"),
                            Attention::Failed => self.tr("任务失败", "Task failed"),
                            Attention::Finished => self.tr("任务完成", "Task finished"),
                        };
                        let name = self
                            .runner
                            .as_ref()
                            .and_then(|r| r.task(&id))
                            .and_then(Task::title)
                            .unwrap_or("");
                        self.notify(&format!("{label} · {name}"));
                    }
                }
            }
            if redraw {
                self.panel();
            }
        }
        self.tick();
    }
}
/// 当前时间（Unix 毫秒）。
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}
/// 任务可以选的工作目录：Winc 打开的那一个排第一，带上它的分支；其余是同一仓库里还在磁盘上的
/// 别的工作树。
fn places(root: &Path, trees: impl IntoIterator<Item = git::Worktree>) -> Vec<git::Worktree> {
    let mut out = vec![git::Worktree {
        path: root.to_path_buf(),
        branch: None,
    }];
    for tree in trees {
        if paths::same(&tree.path, root) {
            // 路径沿用 Winc 报来的写法，任务的工作目录与它一致；`git` 报来的可能解开了符号链接。
            out[0].branch = tree.branch;
        } else if tree.path.is_dir() {
            out.push(tree);
        }
    }
    out
}
/// 在标准输入输出上运行，退出或管道断开时收尾所有会话。
///
/// # Errors
///
/// 无法写入 Winc 时返回管道错误。
pub fn run() -> io::Result<()> {
    let (tx, rx) = mpsc::sync_channel(32);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Some(msg) = wire::read(&mut input) {
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
    let mut host = Host::default();
    let mut output = io::stdout().lock();
    let mut settings = Json::Null;
    let result = 'main: loop {
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(msg) => {
                let method = text(&msg, "method").unwrap_or_default();
                let p = msg.get("params").unwrap_or(&Json::Null);
                match method {
                    "winc/exit" => break Ok(()),
                    "winc/initialize" | "winc/workspaceChanged" | "winc/settingsChanged" => {
                        if method == "winc/initialize" {
                            host.zh = text(p, "locale").is_some_and(|l| l.starts_with("zh"));
                        }
                        if method != "winc/workspaceChanged" {
                            settings = p.clone();
                        }
                        if method != "winc/settingsChanged" {
                            host.workspace(p.get("workspace").unwrap_or(p));
                        }
                        host.setup(&settings);
                        host.panel();
                    }
                    "" => host.reply(&msg),
                    _ => host.handle(method, p),
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        host.refresh();
        for msg in host.out.drain(..) {
            if let Err(e) = wire::write(&mut output, &msg) {
                break 'main Err(e);
            }
        }
    };
    host.flush_drafts(true);
    if let Some(r) = &mut host.runner {
        r.shutdown();
    }
    result
}
