//! 页面事件只按已打开标签定位任务，权限选择还要匹配本次请求的令牌。
use super::*;
use crate::acp::{Content, PermissionKind};
impl Host {
    fn toggle_archive_from_panel(&mut self, key: &str) {
        let blocked = self
            .tabs
            .values()
            .find(|tab| tab.task == key)
            .is_some_and(|tab| !tab.queue.is_empty());
        let Some(r) = &mut self.runner else {
            return;
        };
        let Some(task) = r.task(key) else {
            return;
        };
        if blocked || task.elsewhere || task.turn.is_some() {
            return;
        }
        if r.manage(key, Change::Archive(!task.archived)).is_ok() {
            self.panel();
        }
    }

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
            if !draft.is_empty() && !r.persist_draft(&task.id, Some(&obj([("text", s(draft))]))) {
                self.notify(self.tr("无法保存选区草稿", "Could not save the selection draft"));
            }
            self.open_file(file);
        } else {
            self.notify(self.tr("无法创建会话文件", "Could not create session file"));
        }
    }
    /// 复制消息 `id` 指向的文字（自己的消息或一轮结束时的助手回复）到系统剪贴板。
    fn copy(&mut self, tab: u64, id: &str) {
        let text = (|| {
            let task = self.runner.as_ref()?.task(&self.tabs.get(&tab)?.task)?;
            let entries = task.timeline.entries();
            if let Some(i) = number(id, "copy-user-") {
                return match entries.get(i) {
                    Some(Entry::User { text, .. }) => Some(text.clone()),
                    _ => None,
                };
            }
            let i = number(id, "copy-reply-")?;
            matches!(entries.get(i), Some(Entry::End(_)))
                .then(|| pages::reply_copy_text(entries, i))
                .flatten()
        })();
        if let Some(text) = text {
            self.send("winc/setClipboard", obj([("text", s(&text))]));
            self.copied(tab, id);
        }
    }
    /// 复制之后按钮换成对勾，提示改为「已复制」，过 [`pages::COPIED`] 再换回来。同一时间只标出
    /// 最后复制的那一个；对勾还显示着时再点一次只延长停留的时间。
    fn copied(&mut self, tab: u64, id: &str) {
        let Some(t) = self.tabs.get_mut(&tab) else {
            return;
        };
        let (tip, shown) = match &t.copied {
            Some(shown) if shown.id == id => (shown.tip.clone(), true),
            _ => {
                let Some(node) = t.previous.iter().find_map(|node| pages::find(node, id)) else {
                    return;
                };
                (text(node, "text").unwrap_or_default().to_owned(), false)
            }
        };
        let previous = t.copied.take().filter(|shown| shown.id != id);
        t.copied = Some(Copied {
            id: id.to_owned(),
            tip: tip.clone(),
            until: std::time::Instant::now() + pages::COPIED,
        });
        if let Some(shown) = previous {
            let node = self.copy_button(&shown.id, &shown.tip, false);
            self.replace(tab, &shown.id, node);
        }
        if !shown {
            let node = self.copy_button(id, &tip, true);
            self.replace(tab, id, node);
        }
    }
    /// 对勾显示够了时间，换回复制图标。
    pub(super) fn restore_copies(&mut self) {
        let now = std::time::Instant::now();
        let due: Vec<(u64, String, String)> = self
            .tabs
            .iter_mut()
            .filter_map(|(tab, t)| {
                if !t.copied.as_ref().is_some_and(|shown| now >= shown.until) {
                    return None;
                }
                t.copied.take().map(|shown| (*tab, shown.id, shown.tip))
            })
            .collect();
        for (tab, id, tip) in due {
            let node = self.copy_button(&id, &tip, false);
            self.replace(tab, &id, node);
        }
    }
    /// 只换掉页面上的一个节点，同步本地渲染快照，使下一次完整刷新仍可比较。
    fn replace(&mut self, tab: u64, id: &str, node: Json) {
        let Some(slot) = self
            .tabs
            .get_mut(&tab)
            .and_then(|t| t.previous.iter_mut().find_map(|n| pages::find_mut(n, id)))
        else {
            return;
        };
        *slot = node.clone();
        self.update(tab, "task", id, node);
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
        self.dispatch(method, p);
        // 点到别处时确认弹层跟着收起。有的处理直接返回、不重画页面，这里补画一次，弹层不留下来。
        if let Some(tab) = self.dismissed.take()
            && self.tabs.contains_key(&tab)
        {
            self.render(tab);
        }
    }
    fn dispatch(&mut self, method: &str, p: &Json) {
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
        if method == "winc/activeEditorChanged" {
            let next = (page == "task" && text(p, "plugin") == Some(PLUGIN)).then_some(tab);
            if self.active != next {
                // 离开任务时立即写入，不能依赖下一次定时保存。
                self.flush_drafts(true);
                self.active = next;
            }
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
                ("winc/click", id) if id.starts_with("archive:") => {
                    self.toggle_archive_from_panel(&id["archive:".len()..]);
                }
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
        if page != "task" {
            return;
        }
        if method == "winc/click" && (id.starts_with("copy-user-") || id.starts_with("copy-reply-"))
        {
            self.copy(tab, id);
            return;
        }
        if method == "winc/pageOpened" {
            if let Some(r) = &mut self.runner
                && let Some(path) = text(p, "path").map(PathBuf::from)
                && let Some(key) = path.file_stem().and_then(|k| k.to_str())
                && paths::same(&path, &r.file(key))
                && r.open(key)
            {
                if self.tabs.values().any(|t| t.task == key) {
                    if self.tabs.get(&tab).is_some_and(|t| t.task == key) {
                        return;
                    }
                    self.draw(
                        tab,
                        "task",
                        vec![pages::label(self.tr(
                            "任务已在其他标签打开。",
                            "Task already open in another tab.",
                        ))],
                    );
                    return;
                }
                let mut t = Tab::load(
                    r.task(key).unwrap(),
                    r.draft(key),
                    count(p, "width").unwrap_or(520),
                );
                t.height = count(p, "height");
                self.tabs.insert(tab, t);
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
        if method == "winc/pageClosed" {
            self.flush_drafts(true);
        }
        if self.renaming(tab, method, id, p) {
            return;
        }
        let (Some(t), Some(r)) = (self.tabs.get_mut(&tab), &mut self.runner) else {
            return;
        };
        let key = t.task.clone();
        if matches!(method, "winc/pageResized" | "winc/pageMoved") {
            let height = count(p, "height").or(t.height);
            let resize_popup =
                height != t.height && (t.lookup.cursor.is_some() || t.command_cursor.is_some());
            t.height = height;
            let width = count(p, "width").unwrap_or(t.width);
            if width != t.width || resize_popup {
                t.width = width;
                if width < 380 {
                    t.usage_open = false;
                }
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
        if matches!(method, "winc/click" | "winc/submit")
            && id != "history-confirm"
            && t.history.take().is_some()
        {
            // 页面上还画着确认弹层：处理完这次事件后重画，把它撤掉。
            self.dismissed = Some(tab);
        }
        // 名称、归档和删除的图标在标题旁；已归档的任务也能改名或恢复。
        if method == "winc/click"
            && matches!(
                id,
                "rename" | "archive" | "delete" | "delete-cancel" | "delete-confirm"
            )
        {
            self.manage_task(tab, id);
            return;
        }
        if task.archived
            && !id.starts_with("diff-")
            && !id.starts_with("review-")
            && !id.starts_with("file-")
        {
            return;
        }
        let index = count(p, "value").map(|n| n as usize);
        match (method, id) {
            ("winc/input", "prompt") => {
                t.submitted = None;
                // 粘贴带参数的指令或修改已有指令时，补全弹窗可能一直关闭。
                let command_changed = Tab::command_token(&t.draft) != Tab::command_token(value);
                t.draft = value.into();
                t.suffix = count(p, "caretByte")
                    .map(|n| n as usize)
                    .filter(|&i| value.is_char_boundary(i))
                    .map_or(0, |i| value.len() - i);
                if t.search(&task.cwd) || command_changed {
                    self.render_composer(tab);
                }
                return;
            }
            ("winc/key", "prompt") if t.command_cursor.is_some() => {
                self.command_action(tab, text(p, "key").unwrap_or_default());
                return;
            }
            ("winc/click", _) if id.starts_with("command-") => {
                self.command_action(tab, id);
                return;
            }
            ("winc/focused", _)
                if t.command_cursor.is_some() && id != "prompt" && !id.starts_with("command-") =>
            {
                self.command_action(tab, "escape");
                return;
            }
            ("winc/key", "prompt") => {
                self.path_action(tab, text(p, "key").unwrap_or_default());
                return;
            }
            ("winc/click", _)
                if id.starts_with("mention-")
                    || id.starts_with("browse-")
                    || id.starts_with("paths-") =>
            {
                self.path_action(tab, id);
                return;
            }
            ("winc/focused", _)
                if t.lookup.cursor.is_some()
                    && id != "prompt"
                    && !id.starts_with("browse-")
                    && !id.starts_with("paths-") =>
            {
                self.path_action(tab, "escape");
                return;
            }
            ("winc/drop", "composer") if t.edit.is_none() => {
                let old = t.draft.clone();
                for path in list(p, "paths").iter().filter_map(Json::as_str) {
                    t.append_path(&paths::relative(path, &task.cwd));
                }
                if t.draft != old {
                    t.suffix = 0;
                    t.command_cursor = None;
                    t.search(&task.cwd);
                    let new = t.draft.clone();
                    self.replace_prompt(tab, old, new);
                    self.render_composer(tab);
                }
                return;
            }
            ("winc/click", "history-cancel") => {}
            ("winc/click", "history-confirm") => {
                let Some(History { at: i, resend, .. }) = t.history.take() else {
                    return;
                };
                if !t.can_rewind(task)
                    || self.reviews.get(&key).is_some_and(review::Review::pending)
                {
                    self.render(tab);
                    return;
                }
                let Some(Entry::User { text, .. }) = task.timeline.entries().get(i) else {
                    return;
                };
                let body = text.clone();
                if !r.rewind(&key, i, resend) {
                    self.notify(self.tr(
                        "无法保存，已保留原对话",
                        "Could not save. Conversation unchanged.",
                    ));
                } else {
                    t.copied = None;
                    t.submitted = None;
                    if resend && !self.deliver(tab, &body, false) {
                        self.notify(self.tr(
                            "重发失败，请检查智能体状态",
                            "Could not resend. Check the agent status.",
                        ));
                    }
                }
            }
            ("winc/click", _)
                if id.starts_with("user-rollback-")
                    || id.starts_with("user-rerun-")
                    || id.starts_with("regenerate-") =>
            {
                // 「重新生成回复」在每一轮的结束行上，标识后面是那一行的位置，重跑的是它前面最近的
                // 一条消息。同一轮可能不止一行结束（取消之后停止的通知才到），按行编号，各行的
                // 按钮标识才不相同，确认弹层也才知道贴着哪一行。
                let reply = number(id, "regenerate-").and_then(|end| {
                    task.timeline
                        .entries()
                        .get(..end)?
                        .iter()
                        .rposition(|entry| matches!(entry, Entry::User { .. }))
                });
                let Some(i) = number(id, "user-rollback-")
                    .or_else(|| number(id, "user-rerun-"))
                    .or(reply)
                else {
                    return;
                };
                if t.can_rewind(task)
                    && t.previous
                        .iter()
                        .any(|node| pages::find(node, id).is_some())
                {
                    t.confirm_delete = false;
                    t.history = Some(History {
                        at: i,
                        resend: !id.starts_with("user-rollback-"),
                        button: id.to_owned(),
                    });
                }
            }
            ("winc/click", _) if id.starts_with("edit-user-") => {
                if let Some(i) = number(id, "edit-user-")
                    && let Some(Entry::User { text, .. }) = task.timeline.entries().get(i)
                {
                    if text.chars().count() > 10_000 {
                        self.notify(self.tr("消息过长，无法编辑", "Message too long to edit"));
                        return;
                    }
                    // 已有编辑中的消息时不动它：焦点还停在编辑图标上时按回车会再次点到这里。
                    if t.edit.is_none() {
                        t.edit = Some((i, text.clone()));
                    }
                }
            }
            ("winc/click", _) if id.starts_with("fork-reply-") => {
                let Some(i) = number(id, "fork-reply-") else {
                    return;
                };
                match r.fork(&key, i) {
                    Ok(task) => {
                        let file = r.file(&task.id);
                        self.open_file(file);
                    }
                    Err(error) => {
                        let message =
                            match error {
                                ForkError::Unsupported => self.tr(
                                    "该智能体不支持分叉会话",
                                    "This agent does not support forking",
                                ),
                                ForkError::Busy => self
                                    .tr("任务正忙，暂时不能分叉", "Task is busy; cannot fork now"),
                                ForkError::Stale => self
                                    .tr("只能从最新一轮分叉", "Only the latest turn can be forked"),
                                _ => self.tr("无法分叉任务", "Could not fork task"),
                            };
                        self.notify(message);
                    }
                }
                return;
            }
            ("winc/input", "revision") => {
                if let Some((_, v)) = &mut t.edit {
                    *v = value.into();
                }
                return;
            }
            ("winc/click", "discard-edit") => {
                t.edit = None;
                t.refocus = true;
            }
            ("winc/submit", "revision") => {
                if let Some((_, v)) = &mut t.edit {
                    *v = value.into();
                }
                self.submit(tab, true);
                return;
            }
            ("winc/click", "resume-queue") => {
                self.advance(tab, true);
                self.render(tab);
                return;
            }
            ("winc/click", _) if id.starts_with("dequeue-") => {
                t.queue
                    .retain(|(token, _)| token != &id["dequeue-".len()..]);
                if t.queue.is_empty() {
                    t.paused = false;
                }
                t.changed();
                self.flush_drafts(true);
            }
            ("winc/click", "options") => t.options_open = !t.options_open,
            ("winc/click", "options-close") => t.options_open = false,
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
            ("winc/click", "send" | "enqueue") => {
                // 编辑消息时，发送按钮发出的是修改后的那条消息。
                let edit = t.edit.is_some();
                self.submit(tab, edit);
                return;
            }
            ("winc/submit", "prompt") => {
                if t.draft == value
                    && t.command_cursor.is_some()
                    && (value == "/" || !t.commands(task).is_empty())
                {
                    self.command_action(tab, "enter");
                    return;
                }
                // 紧跟在 @ 后的回车可能在宿主收到 keys 前就已发出。
                if t.lookup.cursor.is_some() && t.draft == value {
                    self.path_action(tab, "enter");
                    return;
                }
                // 输入框收到 setInput 前连续按回车，只有第一次提交生效。
                if t.submitted.as_deref() == Some(value) && t.images.is_empty() {
                    return;
                }
                t.draft = value.into();
                t.suffix = 0;
                t.changed();
                self.submit(tab, false);
                return;
            }
            ("winc/click", "usage") => {
                if task.usage.is_some_and(|(_, size)| size > 0) && t.width >= 380 {
                    t.lookup.close();
                    t.mentions.clear();
                    t.command_cursor = None;
                    t.usage_open = !t.usage_open;
                    self.render_composer(tab);
                }
                return;
            }
            ("winc/click", "usage-close") => {
                t.usage_open = false;
                self.render_composer(tab);
                return;
            }
            ("winc/click", "stop") => {
                t.paused = !t.queue.is_empty();
                r.cancel(&key);
            }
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
                        let old = t.draft.clone();
                        for span in winc_config::plugin::path_chips(&old)
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                        {
                            t.draft.replace_range(span, "");
                        }
                        t.suffix = 0;
                        t.lookup = Default::default();
                        t.search(&place.path);
                        let new = t.draft.clone();
                        if old != new {
                            self.replace_prompt(tab, old, new);
                        }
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
                if let Some((token, choice)) =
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

    /// 改名中的输入框收到的事件：回车保存，`Esc` 放弃；输入框失去焦点时也保存，即焦点通知里
    /// 换成了别的控件、标签关了，或别的节点收到了点击、提交、按键和改动。返回真表示事件已处理
    /// 完；返回假表示名称已保存，事件留给调用方照常处理。只改文字、粘贴、拖放和页面自身的移动
    /// 缩放不动焦点。
    fn renaming(&mut self, tab: u64, method: &str, id: &str, p: &Json) -> bool {
        if !self.tabs.get(&tab).is_some_and(|t| t.rename.is_some()) {
            return false;
        }
        if id == "rename" {
            // 回车带着输入框里的文字。
            if let Some(value) = text(p, "value")
                && let Some(t) = self.tabs.get_mut(&tab)
            {
                t.rename = Some(value.to_owned());
            }
            match method {
                "winc/input" => return true,
                "winc/submit" => {
                    self.finish_rename(tab, true, false);
                    return true;
                }
                "winc/key" => {
                    self.finish_rename(tab, text(p, "key") != Some("escape"), true);
                    return true;
                }
                _ => {}
            }
        }
        match method {
            "winc/input" | "winc/paste" | "winc/drop" | "winc/pageResized" | "winc/pageMoved" => {
                false
            }
            "winc/focused" => {
                if id != "rename" {
                    self.finish_rename(tab, true, true);
                }
                true
            }
            _ => {
                self.finish_rename(tab, true, true);
                false
            }
        }
    }

    fn command_action(&mut self, tab: u64, action: &str) {
        let Some(t) = self.tabs.get_mut(&tab) else {
            return;
        };
        let Some(cursor) = t.command_cursor else {
            return;
        };
        let Some(task) = self.runner.as_ref().and_then(|r| r.task(&t.task)) else {
            return;
        };
        let commands = t.commands(task);
        let count = commands.len();
        match action {
            "escape" | "command-close" => t.command_cursor = None,
            "up" | "down" if count > 0 => {
                let next = if action == "up" {
                    (cursor + count - 1) % count
                } else {
                    (cursor + 1) % count
                };
                t.command_cursor = Some(next);
                self.render_composer(tab);
                self.request(
                    "winc/reveal",
                    obj([
                        ("page", s("task")),
                        ("tab", num(tab as f64)),
                        ("id", s(format!("command-{next}"))),
                    ]),
                );
                return;
            }
            _ => {
                let index = match action {
                    "enter" | "tab" => cursor.min(count.saturating_sub(1)),
                    _ => number(action, "command-").unwrap_or(count),
                };
                let Some(cmd) = commands.get(index) else {
                    return;
                };
                let new = format!("/{} ", cmd.name);
                let old = std::mem::replace(&mut t.draft, new.clone());
                t.command_cursor = None;
                t.suffix = 0;
                t.changed();
                self.replace_prompt(tab, old, new);
            }
        }
        self.render_composer(tab);
        if action.starts_with("command-") {
            self.focus_prompt(tab);
        }
    }

    /// 鼠标和键盘共用同一份候选，只有确认引用才把路径放进附件。
    fn path_action(&mut self, tab: u64, action: &str) {
        let Some(t) = self.tabs.get_mut(&tab) else {
            return;
        };
        let Some(cursor) = t.lookup.cursor else {
            return;
        };
        let Some(task) = self.runner.as_ref().and_then(|r| r.task(&t.task)) else {
            return;
        };
        let end = t.draft.len() - t.suffix;
        let Some((at, query)) = context::query(&t.draft[..end]) else {
            return;
        };
        let count = t.mentions.len();
        match action {
            "escape" | "paths-close" => {
                t.lookup.close();
                t.mentions.clear();
                self.render_composer(tab);
                if action == "paths-close" {
                    self.focus_prompt(tab);
                }
                return;
            }
            "up" | "down" | "paths-prev" | "paths-next" if count > 0 => {
                let page = cursor / search::PAGE;
                let pages = count.div_ceil(search::PAGE);
                let next = match action {
                    "up" => (cursor + count - 1) % count,
                    "down" => (cursor + 1) % count,
                    "paths-prev" => (page + pages - 1) % pages * search::PAGE,
                    _ => (page + 1) % pages * search::PAGE,
                };
                t.lookup.cursor = Some(next);
                if page != next / search::PAGE {
                    self.render_composer(tab);
                } else {
                    // 方向键只更新高亮变化的两行。
                    for i in [cursor, next] {
                        let id = format!("mention-{i}");
                        let Some(Json::Object(row)) = self
                            .tabs
                            .get_mut(&tab)
                            .and_then(|t| t.previous.last_mut())
                            .and_then(|node| pages::find_mut(node, &id))
                        else {
                            continue;
                        };
                        row.insert("selected".into(), flag(i == next));
                        let node = Json::Object(row.clone());
                        self.update(tab, "task", &id, node);
                    }
                }
                if action.starts_with("paths-") {
                    self.focus_prompt(tab);
                }
                self.request(
                    "winc/reveal",
                    obj([
                        ("page", s("task")),
                        ("tab", num(tab as f64)),
                        ("id", s(format!("mention-{next}"))),
                    ]),
                );
                return;
            }
            _ => {}
        }
        let mut new = t.draft[..at].to_owned();
        if matches!(action, "shift+tab" | "paths-parent") {
            let Some((dir, _)) = query.rsplit_once('/') else {
                return;
            };
            let parent = dir.rfind('/').map_or("", |end| &dir[..=end]);
            new.push_str(context::reference(parent).trim_end_matches('"'));
        } else {
            let (i, browse) = match action {
                "enter" => (cursor, false),
                "tab" => (cursor, true),
                _ if let Some(i) = number(action, "mention-") => (i, false),
                _ if let Some(i) = number(action, "browse-") => (i, true),
                _ => return,
            };
            let Some(path) = t.mentions.get(i) else {
                return;
            };
            if browse {
                if !path.ends_with('/') {
                    return;
                }
                new.push_str(context::reference(path).trim_end_matches('"'));
                if new.chars().count() > 10_000 {
                    return;
                }
            } else {
                if winc_config::plugin::path_chips(&t.draft).count() >= 32 {
                    self.notify(self.tr("最多引用 32 个路径", "Up to 32 references"));
                    return;
                }
                new.push_str(&format!("@\"{path}\""));
            }
        }
        new.push_str(&t.draft[end..]);
        if new.chars().count() > 10_000 {
            self.notify(self.tr("输入内容过长", "Message too long"));
            return;
        }
        let old = std::mem::replace(&mut t.draft, new.clone());
        t.search(&task.cwd);
        self.replace_prompt(tab, old, new);
        self.render_composer(tab);
        if !matches!(action, "enter" | "tab" | "shift+tab") {
            self.focus_prompt(tab);
        }
    }

    // 点击浮层按钮会移走键盘焦点，已存在的输入框要显式请求恢复焦点。
    fn focus_prompt(&mut self, tab: u64) {
        self.request(
            "winc/focus",
            obj([
                ("page", s("task")),
                ("tab", num(tab as f64)),
                ("id", s("prompt")),
                ("at", s("keep")),
            ]),
        );
    }

    pub(super) fn replace_prompt(&mut self, tab: u64, old: String, new: String) {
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
