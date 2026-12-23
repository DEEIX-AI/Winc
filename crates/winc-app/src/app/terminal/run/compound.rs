//! 组合任务的确认和调度。所有子命令均复用普通运行配置的终端、工作目录和环境。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use winc_config::RunTask;

use super::{App, NoticeKind, RunConfig, RunConfigs, RunEntry, ShellKind, command_line, t};

/// 同一文件的配置共用一份快照。用户确认后不再从磁盘取依赖的命令。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Compound {
    root: String,
    tasks: Arc<HashMap<String, RunTask>>,
}

pub(super) fn entries(tasks: Vec<RunTask>, mut add: impl FnMut(RunConfig, Option<Compound>)) {
    let graph = tasks.iter().any(|t| !t.depends_on.is_empty()).then(|| {
        Arc::new(
            tasks
                .iter()
                .map(|t| (t.config.name.clone(), t.clone()))
                .collect::<HashMap<_, _>>(),
        )
    });
    for task in tasks {
        let compound = graph
            .as_ref()
            .filter(|_| !task.depends_on.is_empty())
            .map(|tasks| Compound {
                root: task.config.name.clone(),
                tasks: tasks.clone(),
            });
        add(task.config, compound);
    }
}

fn describe(detail: &mut String, config: &RunConfig) {
    let command = command_line(config, ShellKind::Posix);
    detail.push_str("\n\n");
    detail.push_str(&t!("terminal-run-confirm-command", command = command));
    if let Some(cwd) = config.cwd.as_deref().filter(|cwd| *cwd != ".") {
        detail.push('\n');
        detail.push_str(&t!("terminal-run-confirm-cwd", cwd = cwd));
    }
    for (key, value) in &config.env {
        detail.push('\n');
        let variable = format!("{key}={value}");
        detail.push_str(&t!("terminal-run-confirm-env", variable = variable));
    }
}

impl Compound {
    /// 按依赖在前的顺序列出本次涉及的配置。多个分支引用同一配置时只执行一次。
    fn ordered(&self) -> Vec<&RunTask> {
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![(&self.root, false)];
        while let Some((name, visited)) = stack.pop() {
            let task = &self.tasks[name];
            if visited {
                order.push(task);
            } else if seen.insert(name) {
                stack.push((name, true));
                stack.extend(task.depends_on.iter().rev().map(|name| (name, false)));
            }
        }
        order
    }
}

impl RunEntry {
    pub(super) fn root_name(&self) -> &str {
        self.compound
            .as_ref()
            .map_or(&self.config.name, |c| &c.root)
    }

    /// 纯组合项没有自己的命令行，菜单副标题列出要运行的配置名。
    pub(in crate::app) fn command_label(&self) -> String {
        if self.config.command.is_empty()
            && let Some(group) = &self.compound
        {
            return group.tasks[&group.root].depends_on.join(", ");
        }
        self.config.command.clone()
    }

    /// 确认针对实际运行的所有命令和依赖顺序。无关配置的变化不影响确认。
    pub(super) fn approval(&self) -> String {
        let Some(group) = &self.compound else {
            return self.config.approval();
        };
        let mut approval = String::from("compound");
        for task in group.ordered() {
            let name = &task.config.name;
            let command = task.config.approval();
            approval.push_str(&format!(
                " {}:{name} {}:{command} {} {}",
                name.len(),
                command.len(),
                task.sequence,
                task.depends_on.len()
            ));
            for dep in &task.depends_on {
                approval.push_str(&format!(" {}:{dep}", dep.len()));
            }
        }
        approval
    }

    pub(super) fn describe_commands(&self, detail: &mut String) {
        let Some(group) = &self.compound else {
            return describe(detail, &self.config);
        };
        for task in group.ordered() {
            detail.push_str("\n\n");
            detail.push_str(&task.config.name);
            if !task.depends_on.is_empty() {
                let names = task.depends_on.join(", ");
                let order = if task.sequence {
                    t!("terminal-run-sequence", names = names)
                } else {
                    t!("terminal-run-parallel", names = names)
                };
                detail.push('\n');
                detail.push_str(&order);
            }
            if !task.config.command.is_empty() {
                describe(detail, &task.config);
            }
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum State {
    Pending,
    Queued,
    Running(u16),
    Done,
}

pub(super) struct Batch {
    pub(super) root: RunEntry,
    states: HashMap<String, State>,
}

impl Batch {
    fn task(&self, name: &str) -> RunEntry {
        let group = self.root.compound.as_ref().unwrap();
        RunEntry {
            config: group.tasks[name].config.clone(),
            ..self.root.clone()
        }
    }

    /// 从根向下找可以启动的命令。串行节点只访问第一个尚未成功的依赖，包括它的子依赖。
    fn ready(&mut self) -> Vec<RunEntry> {
        let group = self.root.compound.as_ref().unwrap();
        for task in group.ordered() {
            if task.config.command.is_empty()
                && task
                    .depends_on
                    .iter()
                    .all(|dep| self.states[dep] == State::Done)
            {
                self.states.insert(task.config.name.clone(), State::Done);
            }
        }
        let mut ready = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![&group.root];
        while let Some(name) = stack.pop() {
            if self.states[name] != State::Pending || !seen.insert(name) {
                continue;
            }
            let task = &group.tasks[name];
            let mut waiting = task
                .depends_on
                .iter()
                .filter(|dep| self.states[*dep] != State::Done);
            if let Some(first) = waiting.next() {
                if !task.sequence {
                    stack.extend(waiting.rev());
                }
                stack.push(first);
            } else {
                self.states.insert(name.clone(), State::Queued);
                ready.push(self.task(name));
            }
        }
        ready
    }
}

impl RunConfigs {
    /// 记录任务所在的标签，重新运行时先记录等待退出的旧标签，随后替换为新编号。
    pub(in crate::app::terminal) fn task_started(&mut self, entry: &RunEntry, id: u16) {
        if let Some(group) = &entry.compound
            && let Some(batch) = self
                .active
                .iter_mut()
                .find(|b| b.root.same(&entry.folder, &group.root))
        {
            batch
                .states
                .insert(entry.config.name.clone(), State::Running(id));
        }
    }
}

impl App {
    /// 同一配置只占一个标签，重新运行时撤销上一轮等待中的后续命令。
    pub(in crate::app::terminal) fn start_project_run(&mut self, mut entry: RunEntry) {
        if let Some(group) = &entry.compound {
            entry.config = group.tasks[&group.root].config.clone();
        }
        let states: HashMap<_, _> = entry
            .compound
            .as_ref()
            .map(|group| {
                group
                    .ordered()
                    .into_iter()
                    .map(|task| (task.config.name.clone(), State::Pending))
                    .collect()
            })
            .unwrap_or_default();
        // 同一任务只有一个标签，不因另一个组合引用了它而停止正在运行的组合。
        for batch in &self.run.active {
            if batch.root.folder == entry.folder
                && !batch.root.matches(&entry)
                && (batch.states.contains_key(&entry.config.name)
                    || states.keys().any(|name| batch.states.contains_key(name)))
            {
                let name = self.run.label(&batch.root);
                self.notify(
                    NoticeKind::Warning,
                    t!("terminal-run-shared-task", name = name),
                );
                return;
            }
        }
        if let Some(index) = self
            .run
            .active
            .iter()
            .position(|batch| batch.root.matches(&entry))
        {
            self.cancel_batch(index);
        }
        if entry.compound.is_none() {
            self.start_run(entry);
            return;
        }
        let index = self.run.active.len();
        self.run.active.push(Batch {
            root: entry,
            states,
        });
        self.advance_batch(index);
    }

    fn advance_batch(&mut self, index: usize) {
        let batch = &mut self.run.active[index];
        let ready = batch.ready();
        if batch.states[&batch.root.config.name] == State::Done {
            self.run.active.remove(index);
            return;
        }
        for entry in ready {
            self.start_run(entry);
            if self.terminal.error.is_some() && self.terminal.client.is_none() {
                self.cancel_batch(index);
                return;
            }
        }
    }

    pub(in crate::app::terminal) fn task_finished(&mut self, id: u16, success: bool) {
        let Some((index, state)) = self
            .run
            .active
            .iter_mut()
            .enumerate()
            .find_map(|(i, batch)| {
                batch
                    .states
                    .values_mut()
                    .find(|s| **s == State::Running(id))
                    .map(|state| (i, state))
            })
        else {
            return;
        };
        *state = State::Done;
        if success {
            self.advance_batch(index);
        } else {
            self.cancel_batch(index);
        }
    }

    pub(super) fn stop_project_run(&mut self, entry: &RunEntry) {
        if let Some(index) = self
            .run
            .active
            .iter()
            .position(|batch| batch.root.matches(entry))
        {
            self.cancel_batch(index);
        } else {
            self.stop_config(entry);
        }
    }

    pub(in crate::app::terminal) fn cancel_compounds(&mut self) {
        while !self.run.active.is_empty() {
            self.cancel_batch(self.run.active.len() - 1);
        }
    }

    fn cancel_batch(&mut self, index: usize) {
        let batch = self.run.active.remove(index);
        self.terminal.run_queue.retain(|start| {
            start.entry.compound.is_none()
                || !batch
                    .root
                    .same(&start.entry.folder, start.entry.root_name())
        });
        for state in batch.states.values() {
            if let State::Running(id) = *state {
                self.stop_run_id(id);
            }
        }
    }
}
