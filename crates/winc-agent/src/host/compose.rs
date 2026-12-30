//! 草稿、路径与排队消息按任务保存。只有本次进程里明确提交的队列才能自动推进。
use super::*;
use crate::{acp::StopReason, engine::Change};
use std::time::Instant;

impl Tab {
    pub(super) fn can_rewind(&self, task: &Task) -> bool {
        !task.archived
            && !task.elsewhere
            && task.turn.is_none()
            && matches!(task.state, State::Ready | State::Failed { .. })
            && self.queue.is_empty()
            && self.edit.is_none()
    }

    pub(super) fn load(task: &Task, data: Option<Json>, width: u64) -> Self {
        let mut t = Self {
            task: task.id.clone(),
            width,
            ..Self::default()
        };
        if let Some(data) = data {
            t.draft = text(&data, "text").unwrap_or_default().into();
            // 旧草稿将路径单独保存在 paths 数组里。
            for path in list(&data, "paths")
                .iter()
                .filter_map(Json::as_str)
                .take(32)
            {
                t.append_path(path);
            }
            t.queue = list(&data, "queue")
                .iter()
                .filter_map(Json::as_str)
                .take(10)
                .map(|v| (crate::store::fresh_id(), v.to_owned()))
                .collect();
            t.paused = !t.queue.is_empty();
        }
        t
    }

    fn persist(&self, r: &Runner) -> bool {
        if self.draft.is_empty() && self.queue.is_empty() {
            return r.persist_draft(&self.task, None);
        }
        let data = obj([
            ("text", s(&self.draft)),
            ("queue", arr(self.queue.iter().map(|(_, v)| s(v)).collect())),
        ]);
        r.persist_draft(&self.task, Some(&data))
    }

    pub(super) fn changed(&mut self) {
        self.save_at.get_or_insert_with(Instant::now);
    }

    pub(super) fn search(&mut self, root: &Path) -> bool {
        let was = self.lookup.cursor.is_some() || self.command_cursor.is_some();
        self.command_cursor = self
            .draft
            .strip_prefix('/')
            .filter(|q| !q.contains(['/', '@']) && !q.contains(char::is_whitespace))
            .map(|_| 0);
        self.mentions.clear();
        self.lookup
            .update(root, &self.draft[..self.draft.len() - self.suffix]);
        self.changed();
        if self.lookup.busy || self.command_cursor.is_some() {
            self.usage_open = false;
        }
        was || self.lookup.busy || self.command_cursor.is_some()
    }

    /// 只取草稿开头的指令，参数和正文里的斜杠仍是普通文字。
    pub(super) fn command_token(draft: &str) -> Option<&str> {
        draft.strip_prefix('/')?;
        draft.split(char::is_whitespace).next()
    }

    pub(super) fn command_chip(&self, task: &Task) -> Option<&str> {
        let token = Self::command_token(&self.draft)?;
        task.commands
            .iter()
            .any(|cmd| cmd.name == token[1..])
            .then_some(token)
    }

    pub(super) fn commands<'a>(&self, task: &'a Task) -> Vec<&'a crate::acp::SlashCommand> {
        let Some(query) = self
            .draft
            .strip_prefix('/')
            .filter(|_| self.command_cursor.is_some())
        else {
            return Vec::new();
        };
        let query = query.to_lowercase();
        task.commands
            .iter()
            .filter(|cmd| cmd.name.to_lowercase().starts_with(&query))
            .take(search::PAGE)
            .collect()
    }

    pub(super) fn append_path(&mut self, path: &str) {
        let token = format!("@\"{path}\"");
        if path.is_empty()
            || path.contains(char::is_control)
            || path.contains('"')
            || self.draft.contains(&token)
            || winc_config::plugin::path_chips(&self.draft).count() >= 32
            || self.draft.chars().count() + token.chars().count() + 1 > 10_000
        {
            return;
        }
        if !self.draft.is_empty() && !self.draft.ends_with(char::is_whitespace) {
            self.draft.push(' ');
        }
        self.draft.push_str(&token);
    }

    fn prompt(&self) -> String {
        let mut body = String::new();
        let mut start = 0;
        for span in winc_config::plugin::path_chips(&self.draft) {
            body.push_str(&self.draft[start..span.start]);
            // 引用紧接后文时保留引号，避免把后面的文字并入路径。
            if span.end < self.draft.len()
                && !self.draft[span.end..].starts_with(char::is_whitespace)
            {
                body.push_str(&self.draft[span.clone()]);
            } else {
                body.push_str(&context::reference(
                    &self.draft[span.start + 2..span.end - 1],
                ));
            }
            start = span.end;
        }
        body.push_str(&self.draft[start..]);
        if !self.images.is_empty() {
            body.push_str(&format!(" [📎 × {}]", self.images.len()));
        }
        body
    }
}

impl Host {
    pub(super) fn search_results(&mut self) {
        let mut redraw = Vec::new();
        for (&tab, t) in &mut self.tabs {
            if let Some(hits) = t.lookup.poll() {
                t.mentions = hits;
                redraw.push(tab);
            }
        }
        for tab in redraw {
            self.render_composer(tab);
        }
    }

    pub(super) fn flush_drafts(&mut self, force: bool) {
        let Some(r) = &self.runner else {
            return;
        };
        let mut failed = false;
        for t in self.tabs.values_mut() {
            if t.save_at
                .is_some_and(|at| force || at.elapsed() >= Duration::from_millis(250))
            {
                failed |= !t.persist(r);
                t.save_at = None;
            }
        }
        if failed {
            self.notify(self.tr(
                "草稿保存失败，请检查缓存目录",
                "Could not save draft. Check the cache folder.",
            ));
        }
    }

    // 所有发送都走同一条路径，每轮独立获取安全撤销基线。
    pub(super) fn deliver(&mut self, tab: u64, body: &str, with_images: bool) -> bool {
        let Some(t) = self.tabs.get_mut(&tab) else {
            return false;
        };
        let Some(r) = &mut self.runner else {
            return false;
        };
        let Some(task) = r.task(&t.task) else {
            return false;
        };
        if task.archived
            || task.elsewhere
            || task.turn.is_some()
            || body.trim().is_empty()
            || self
                .reviews
                .get(&t.task)
                .is_some_and(review::Review::pending)
        {
            return false;
        }
        let baseline = review::Baseline::capture(task);
        if with_images && !t.images.is_empty() {
            r.attach(&t.task, t.images.clone());
        }
        if r.prompt(&t.task, body).is_err()
            || r.task(&t.task)
                .is_some_and(|task| matches!(task.state, State::Failed { .. }))
        {
            return false;
        }
        self.reviews
            .entry(t.task.clone())
            .or_default()
            .begin(baseline);
        true
    }

    pub(super) fn submit(&mut self, tab: u64, edit: bool) {
        let Some(t) = self.tabs.get(&tab) else {
            return;
        };
        let Some(task) = self.runner.as_ref().and_then(|r| r.task(&t.task)) else {
            return;
        };
        if task.archived || task.elsewhere || task.state == State::Cancelling {
            return;
        }
        let body = if edit {
            let Some((_, v)) = &t.edit else {
                return;
            };
            v.clone()
        } else {
            t.prompt()
        };
        if body.trim().is_empty() {
            return;
        }
        let queue = task.turn.is_some() || !t.queue.is_empty();
        if queue {
            if t.queue.len() >= 10 || (!edit && !t.images.is_empty()) {
                self.notify(self.tr(
                    "最多排队 10 条文字消息，图片请在空闲时发送",
                    "Queue up to 10 text messages. Send images when idle.",
                ));
                return;
            }
        } else if !self.deliver(tab, &body, !edit) {
            self.notify(self.tr(
                "暂时无法发送，已保留输入",
                "Cannot send yet. Your input is preserved.",
            ));
            return;
        }
        let t = self.tabs.get_mut(&tab).unwrap();
        t.confirm_delete = false;
        if queue {
            t.queue.push_back((crate::store::fresh_id(), body));
        }
        t.changed();
        if edit {
            t.edit = None;
            t.refocus = true;
        } else {
            t.options_open = false;
            t.images.clear();
            t.suffix = 0;
            t.command_cursor = None;
            t.mentions.clear();
            t.lookup = Default::default();
            let old = std::mem::take(&mut t.draft);
            t.submitted = Some(old.clone());
            self.replace_prompt(tab, old, String::new());
        }
        self.flush_drafts(true);
        self.render(tab);
    }

    pub(super) fn advance(&mut self, tab: u64, manual: bool) {
        let Some(t) = self.tabs.get(&tab) else {
            return;
        };
        let Some((_, body)) = t.queue.front() else {
            return;
        };
        let Some(task) = self.runner.as_ref().and_then(|r| r.task(&t.task)) else {
            return;
        };
        if task.turn.is_some() || (!manual && t.paused) {
            return;
        }
        let success = task.state == State::Ready
            && matches!(task.timeline.entries().last(),Some(Entry::End(end)) if end.stop==StopReason::EndTurn);
        let body = body.clone();
        let sent = (manual || success) && self.deliver(tab, &body, false);
        let t = self.tabs.get_mut(&tab).unwrap();
        t.paused = !sent;
        if sent {
            t.queue.pop_front();
            t.changed();
            self.flush_drafts(true);
        }
    }

    /// 结束改名。`save` 为假时放弃修改；为真时保存，名称无效时 `force` 为假就留在改名状态让
    /// 用户接着改（回车），为真则保留原来的名称（失焦）。
    pub(super) fn finish_rename(&mut self, tab: u64, save: bool, force: bool) {
        let zh = self.zh;
        let outcome = 'save: {
            let (Some(t), Some(r)) = (self.tabs.get_mut(&tab), self.runner.as_mut()) else {
                break 'save Renamed::Done;
            };
            let Some(typed) = t.rename.take() else {
                break 'save Renamed::Done;
            };
            if !save {
                break 'save Renamed::Done;
            }
            let key = t.task.clone();
            let Some(task) = r.task(&key) else {
                break 'save Renamed::Done;
            };
            let name = typed.trim();
            // 没有改动时不写文件，也不提示：新任务本来就没有名称。
            if name == task.title().unwrap_or_default() {
                break 'save Renamed::Done;
            }
            let problem = if name.is_empty() {
                Some(wording(
                    zh,
                    "名称不能为空，没有保存",
                    "The name can't be empty, so it wasn't saved",
                ))
            } else if name.chars().count() > 120 {
                Some(wording(
                    zh,
                    "名称最多 120 个字符，没有保存",
                    "Names can be at most 120 characters, so it wasn't saved",
                ))
            } else {
                None
            };
            if let Some(problem) = problem {
                // 回车时留在改名状态，输入框和它的焦点都不动。
                t.rename = (!force).then_some(typed);
                break 'save Renamed::Invalid(problem);
            }
            match r.manage(&key, Change::Rename(name.to_owned())) {
                Ok(()) => Renamed::Done,
                Err(_) => Renamed::Failed,
            }
        };
        match outcome {
            Renamed::Invalid(message) => self.notify(message),
            Renamed::Failed => self.notify(self.tr(
                "无法更新任务，请检查标题、占用状态和缓存目录",
                "Cannot update task. Check the title, ownership and cache.",
            )),
            Renamed::Done => {}
        }
        // 名称无效而用户还在改时不重画：输入框留在页面上，焦点和光标不动。
        if force || !matches!(outcome, Renamed::Invalid(_)) {
            self.render(tab);
            self.panel();
        }
    }

    /// 标题旁的操作：点名称开始改名，归档（已归档时恢复）和删除。删除要点两次。
    pub(super) fn manage_task(&mut self, tab: u64, id: &str) {
        let Some(t) = self.tabs.get_mut(&tab) else {
            return;
        };
        let key = t.task.clone();
        let Some(r) = &mut self.runner else {
            return;
        };
        let Some(task) = r.task(&key) else {
            return;
        };
        // 尚未发送第一条消息的任务还没有初始化会话，不提供标题、归档或删除操作。
        if !task.archived
            && task.timeline.entries().is_empty()
            && matches!(task.state, State::Ready)
        {
            return;
        }
        if task.elsewhere
            || task.turn.is_some()
            || self.reviews.get(&key).is_some_and(review::Review::pending)
        {
            return;
        }
        let archived = task.archived;
        // 点名称进入改名：输入框里放着现在的名称，没有起过名时是空的。
        if id == "rename" {
            t.rename
                .get_or_insert_with(|| task.title().unwrap_or_default().to_owned());
            t.confirm_delete = false;
            self.render(tab);
            return;
        }
        let change = match id {
            // 还有待发消息时先处理队列。
            "archive" if t.queue.is_empty() => Change::Archive(!archived),
            "delete" | "delete-cancel" if t.queue.is_empty() => {
                t.confirm_delete = id == "delete";
                self.render(tab);
                return;
            }
            "delete-confirm" if t.confirm_delete && t.queue.is_empty() => Change::Delete,
            _ => return,
        };
        let delete = id == "delete-confirm";
        let result = r.manage(&key, change);
        if delete && r.task(&key).is_none() {
            self.reviews.remove(&key);
            self.tabs.remove(&tab);
            self.draw(
                tab,
                "task",
                vec![pages::label(self.tr(
                    "任务记录已删除，可关闭此标签。",
                    "Task deleted. You can close this tab.",
                ))],
            );
        } else if result.is_ok() {
            t.confirm_delete = false;
            self.render(tab);
        }
        if result.is_err() {
            self.notify(self.tr(
                "无法更新任务，请检查标题、占用状态和缓存目录",
                "Cannot update task. Check the title, ownership and cache.",
            ));
        }
        self.panel();
    }
}

/// 一次改名保存的结果。
enum Renamed {
    /// 没有改动，或已经写入。
    Done,
    /// 名称无效：空或超过 120 个字符，附说明。
    Invalid(&'static str),
    /// 任务此刻不能修改（占用、正在运行或正在撤销），或写入失败。
    Failed,
}

/// 按界面语言取一句话；`zh` 为真时用中文。
fn wording<'a>(zh: bool, zh_text: &'a str, en: &'a str) -> &'a str {
    if zh { zh_text } else { en }
}
