//! 页面事件只按已打开标签定位任务，权限选择还要匹配本次请求的令牌。
use super::*;
use crate::acp::{Content, PermissionKind};
impl Host {
    fn open_file(&mut self, path: PathBuf) {
        self.send("winc/openFile", obj([("path", s(path.to_string_lossy()))]));
    }
    pub(super) fn create(&mut self, draft: String) {
        let Some(r) = &mut self.runner else {
            self.notify(self.tr("请先打开本机文件夹", "Open a local folder first"));
            return;
        };
        let agent = catalog::find(&self.preferred).map_or("claude", |a| a.id);
        if let Some(task) = r.create(agent, &self.root) {
            let file = r.file(&task.id);
            if !draft.is_empty() {
                self.drafts.insert(task.id, draft);
            }
            self.open_file(file);
        } else {
            self.notify(self.tr("无法创建会话文件", "Could not create session file"));
        }
    }
    pub(super) fn allow_once(&mut self, id: &str) -> bool {
        let Some(r) = &mut self.runner else {
            return false;
        };
        let Some(task) = r.task(id) else {
            return false;
        };
        let choices: Vec<_> = task
            .timeline
            .entries()
            .iter()
            .filter_map(|entry| {
                let Entry::Ask(a) = entry else {
                    return None;
                };
                if a.outcome.is_some() {
                    return None;
                }
                Some((
                    a.token.clone(),
                    a.options
                        .iter()
                        .position(|o| o.kind == PermissionKind::AllowOnce)?,
                ))
            })
            .collect();
        let mut sent = false;
        for (key, i) in choices {
            sent |= r.answer(id, &key, Some(i));
        }
        sent
    }
    pub(super) fn handle(&mut self, method: &str, p: &Json) {
        let tab = count(p, "tab").unwrap_or_default();
        let id = text(p, "id").unwrap_or_default();
        let value = text(p, "value").unwrap_or_default();
        let page = text(p, "page").unwrap_or_default();
        if method == "winc/action" && text(p, "action") == Some("new") {
            self.create(String::new());
            return;
        }
        if method == "winc/action" && text(p, "action") == Some("selection") {
            self.read_selection(p);
            return;
        }
        if page == "agents" {
            match (method, id) {
                ("winc/pageOpened", _) => {
                    self.panel = Some(tab);
                    if let Some(r) = &mut self.runner {
                        r.load();
                    }
                    self.panel();
                }
                ("winc/pageClosed", _) => self.panel = None,
                ("winc/input", "search") => {
                    self.search = value.into();
                    self.panel();
                }
                ("winc/click", "new") => self.create(String::new()),
                ("winc/click", "settings") => self.notify(self.tr(
                    "在设置 → 插件 → 智能体中修改默认智能体和 ACP 命令。",
                    "Edit the default agent and ACP commands under Settings → Plugins → Agents.",
                )),
                ("winc/click", "tasks") => {
                    if let Some(r) = &self.runner
                        && let Some(key) = text(p, "item")
                        && r.task(key).is_some()
                    {
                        self.open_file(r.file(key));
                    }
                }
                _ => {}
            }
            return;
        }
        if method == "winc/activeEditorChanged" {
            // 记下当前标签是不是本插件的任务页：是的话，需要留意的事用户正看着，不再另行提醒。
            // 标签号照记，`winc/pageOpened` 可能还在路上。
            self.active = (page == "task" && text(p, "plugin") == Some(PLUGIN)).then_some(tab);
            return;
        }
        if page != "task" {
            return;
        }
        if method == "winc/pageOpened" {
            if let Some(r) = &mut self.runner
                && let Some(path) = text(p, "path").map(PathBuf::from)
                && let Some(key) = path.file_stem().and_then(|k| k.to_str())
                && paths::same(&path, &r.file(key))
                && r.open(key)
            {
                self.tabs.insert(
                    tab,
                    Tab {
                        task: key.into(),
                        draft: self.drafts.remove(key).unwrap_or_default(),
                        width: count(p, "width").unwrap_or(520),
                        ..Tab::default()
                    },
                );
                self.render(tab);
            } else {
                let msg = self.tr(
                    "请在原项目中打开此会话。",
                    "Open this task in its original project.",
                );
                self.draw(tab, "task", vec![pages::label(msg)]);
            }
            return;
        }
        if method == "winc/click"
            && let Some(i) = number(id, "user-copy-")
            && let Some(text) = self
                .runner
                .as_ref()
                .and_then(|runner| runner.task(&self.tabs.get(&tab)?.task))
                .and_then(|task| task.timeline.entries().get(i))
                .and_then(|entry| match entry {
                    Entry::User { text, .. } => Some(text.as_str()),
                    _ => None,
                })
        {
            self.send("winc/setClipboard", obj([("text", s(text))]));
            return;
        }
        let (Some(t), Some(r)) = (self.tabs.get_mut(&tab), &mut self.runner) else {
            return;
        };
        let key = t.task.clone();
        if matches!(method, "winc/pageResized" | "winc/pageMoved") {
            if let Some(width) = count(p, "width")
                && t.width != width
            {
                t.width = width;
                self.render(tab);
            }
            return;
        }
        if method == "winc/pageClosed" {
            self.tabs.remove(&tab);
            if self.active == Some(tab) {
                self.active = None;
            }
            if !self.tabs.values().any(|t| t.task == key) {
                r.close(&key);
            }
            return;
        }
        let Some(task) = r.task(&key).filter(|t| !t.elsewhere) else {
            return;
        };
        let index = count(p, "value").map(|n| n as usize);
        match (method, id) {
            ("winc/input", "prompt") => {
                t.draft = value.into();
                let hits = context::candidates(&task.cwd, value);
                if hits != t.mentions {
                    t.mentions = hits;
                    self.render(tab);
                }
                return;
            }
            ("winc/click", _) if id.starts_with("mention-") || id.starts_with("browse-") => {
                let browse = id.starts_with("browse-");
                let Some(path) = number(id, if browse { "browse-" } else { "mention-" })
                    .and_then(|i| t.mentions.get(i))
                else {
                    return;
                };
                let Some(new) = context::insert(&t.draft, path, browse) else {
                    return;
                };
                let old = std::mem::replace(&mut t.draft, new.clone());
                t.mentions = context::candidates(&task.cwd, &new);
                self.replace_prompt(tab, old, new);
                self.render(tab);
                return;
            }
            ("winc/drop", "composer") => {
                t.mentions.clear();
                let old = t.draft.clone();
                for path in list(p, "paths").iter().filter_map(Json::as_str) {
                    if !t.draft.is_empty() {
                        t.draft.push(' ');
                    }
                    t.draft.push_str(path);
                }
                let new = t.draft.clone();
                self.replace_prompt(tab, old, new);
                return;
            }
            ("winc/click", "options") => t.options_open = !t.options_open,
            ("winc/paste", "prompt") => {
                if let (Some(mime), Some(data)) = (text(p, "mime"), text(p, "data"))
                    && mime.starts_with("image/")
                {
                    t.images.push(obj([
                        ("type", s("image")),
                        ("mimeType", s(mime)),
                        ("data", s(data)),
                    ]));
                }
            }
            ("winc/click", "clear") => t.images.clear(),
            ("winc/submit", "prompt") | ("winc/click", "send") => {
                if method == "winc/submit" {
                    t.draft = value.into();
                }
                if !matches!(task.state, State::Ready | State::Failed { .. }) {
                    return;
                }
                if self.reviews.get(&key).is_some_and(review::Review::pending) {
                    self.notify(self.tr("请等待撤销完成", "Wait for the undo to finish"));
                    return;
                }
                let mut prompt = t.draft.clone();
                if !t.images.is_empty() {
                    prompt.push_str(&format!(" [📎 × {}]", t.images.len()));
                }
                if prompt.trim().is_empty() {
                    return;
                }
                let baseline = review::Baseline::capture(task);
                if !t.images.is_empty() {
                    r.attach(&key, std::mem::take(&mut t.images));
                }
                if r.prompt(&key, &prompt).is_ok() {
                    self.reviews.entry(key.clone()).or_default().begin(baseline);
                    t.mentions.clear();
                    t.options_open = false;
                    let old = std::mem::take(&mut t.draft);
                    self.replace_prompt(tab, old, String::new());
                }
                return;
            }
            ("winc/click", "usage") => {
                if let Some((used, size)) = task.usage
                    && size > 0
                {
                    let message = self.usage_tip(used, size);
                    self.notify(&message);
                }
                return;
            }
            ("winc/click", "stop") => r.cancel(&key),
            ("winc/change", "approval") => {
                t.auto = index == Some(1);
            }
            ("winc/change", "agent") => {
                if let Some(a) = index.and_then(|i| self.available.get(i)) {
                    let cwd = task.cwd.clone();
                    r.prepare(&key, a.id, &cwd);
                }
            }
            ("winc/change", "place") => {
                if let Some(place) = index.and_then(|i| self.places.get(i)) {
                    let agent = task.agent.clone();
                    if r.prepare(&key, &agent, &place.path) {
                        t.mentions = context::candidates(&place.path, &t.draft);
                    }
                }
            }
            ("winc/change", _) => {
                if let Some(i) = number(id, "config-")
                    && let Some(o) = task.session.as_ref().and_then(|ses| ses.options.get(i))
                    && let Some(v) = index.and_then(|at| o.values.get(at))
                {
                    let (name, val) = (o.id.clone(), v.value.clone());
                    r.choose(&key, &name, &val);
                } else {
                    return;
                }
            }
            ("winc/click", _) if id.starts_with("taskfile-") => {
                if matches!(task.state, State::Ready | State::Failed { .. }) {
                    self.review_action(&key, id);
                }
                return;
            }
            ("winc/click", "review") => r.reviewed(&key),
            ("winc/click", "login") => {
                if let Some(a) = catalog::find(&task.agent)
                    && !a.login.is_empty()
                {
                    self.request(
                        "winc/openTerminal",
                        obj([
                            ("argv", arr(a.login.iter().map(|word| s(*word)).collect())),
                            ("show", flag(true)),
                        ]),
                    );
                }
                return;
            }
            ("winc/click", _) => {
                if let Some(i) = number(id, "user-edit-") {
                    if let Some(text) = r.edit(&key, i) {
                        let old = t.draft.clone();
                        t.draft = text.clone();
                        self.replace_prompt(tab, old, text);
                    }
                    return;
                } else if let Some(i) = number(id, "user-rollback-") {
                    r.rollback(&key, i);
                    return;
                } else if number(id, "user-rerun-").is_some() || number(id, "regenerate-").is_some()
                {
                    let i = number(id, "user-rerun-").or_else(|| number(id, "regenerate-"));
                    if let Some(i) = i {
                        r.rerun(&key, i);
                    }
                    return;
                } else if let Some((token, choice)) =
                    id.strip_prefix("answer-").and_then(|a| a.rsplit_once('-'))
                {
                    r.answer(&key, token, choice.parse().ok());
                } else if let Some(i) = number(id, "review-")
                    && let Some(file) = task.changes.as_ref().and_then(|c| c.files.get(i))
                {
                    if let Some((old, new)) = git::versions(&task.cwd, &file.path) {
                        let title = file.path.clone();
                        r.reviewed(&key);
                        self.diff(&title, &old, &new);
                    } else {
                        self.notify(self.tr(
                            "无法读取此文件的文本差异",
                            "Cannot read a text diff for this file",
                        ));
                    }
                    return;
                } else if let Some((op, i, j)) = indices(id) {
                    // `file-`：工具调用或权限请求里列出的第 `j` 个文件；`askfile-`：并进工具行的权限请求
                    // 里的第 `j` 个文件；`diff-`：工具给出的第 `j` 份差异。
                    let entry = task.timeline.entries().get(i);
                    if op == "file" || op == "askfile" {
                        let file = match entry {
                            Some(Entry::Tool { tool, .. }) => tool
                                .locations
                                .get(j)
                                .map(|place| task.cwd.join(&place.path)),
                            Some(Entry::Ask(a)) => a.paths.get(j).map(|path| task.cwd.join(path)),
                            _ => None,
                        };
                        if let Some(file) = file {
                            self.open_file(file);
                        }
                    } else if op == "diff"
                        && let Some(Entry::Tool { tool, .. }) = entry
                        && let Some(Content::Diff { path, old, new }) = tool.content.get(j).cloned()
                    {
                        self.diff(&path, old.as_deref().unwrap_or_default(), &new);
                    }
                    return;
                }
            }
            _ => return,
        }
        self.render(tab);
    }
    fn replace_prompt(&mut self, tab: u64, old: String, new: String) {
        self.send(
            "winc/setInput",
            obj([
                ("page", s("task")),
                ("tab", num(tab as f64)),
                ("id", s("prompt")),
                ("ifValue", s(old)),
                ("value", s(new)),
            ]),
        );
    }
    pub(super) fn diff(&mut self, path: &str, old: &str, new: &str) {
        let side = |title: &str, body: &str| obj([("title", s(title)), ("text", s(body))]);
        self.request(
            "winc/showDiff",
            obj([
                ("title", s(path)),
                ("left", side(self.tr("修改前", "Before"), old)),
                ("right", side(self.tr("修改后", "After"), new)),
            ]),
        );
    }
}
fn number(id: &str, prefix: &str) -> Option<usize> {
    id.strip_prefix(prefix)?.parse().ok()
}
fn indices(id: &str) -> Option<(&str, usize, usize)> {
    let mut it = id.split('-');
    Some((
        it.next()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ))
}
