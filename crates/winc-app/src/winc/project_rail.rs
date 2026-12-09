//! 主窗口的项目栏。每个打开的工作区有自己的 App 和事件编号。

use std::path::{Path, PathBuf};

use winc_config::{ProjectEntry, ProjectRail, State};

use super::{Winc, WindowKey};
use crate::cli::Target;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Select(usize),
    Step(bool),
    Move(usize, bool),
    Name(PathBuf, String),
    Label(PathBuf, String),
    Remove(usize),
    CloseWorkspace(WindowKey),
    Removed(WindowKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub entry: ProjectEntry,
    pub connected: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RailView {
    pub items: Vec<Item>,
    pub selected: Option<usize>,
    pub scroll: usize,
}

struct Entry {
    saved: ProjectEntry,
    /// 重启恢复的条目在首次选中时创建 App。
    key: Option<WindowKey>,
}

pub(super) struct Rail {
    entries: Vec<Entry>,
    pub(super) front: WindowKey,
    /// 已提交给状态文件的快照。
    saved: ProjectRail,
}

impl Rail {
    pub(super) fn contains(&self, key: WindowKey) -> bool {
        self.front == key || self.entries.iter().any(|entry| entry.key == Some(key))
    }

    fn find(&self, path: &Path) -> Option<usize> {
        self.entries.iter().position(|entry| {
            let known = entry.saved.path.as_path();
            known == path
                || (!winc_backend::is_remote(path)
                    && !winc_backend::is_remote(known)
                    && winc_editor::same_folder(path, known))
        })
    }

    fn selected(&self) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.key == Some(self.front))
    }

    pub(super) fn snapshot(&self, restore: bool) -> ProjectRail {
        if !restore {
            return ProjectRail::default();
        }
        ProjectRail {
            entries: self
                .entries
                .iter()
                .map(|entry| entry.saved.clone())
                .collect(),
            active: self
                .selected()
                .map(|index| self.entries[index].saved.path.clone()),
        }
    }
}

impl Winc {
    /// 设置只在启动时读取。返回仍需恢复为独立窗口的目录。
    pub(crate) fn start_project_rail(
        &mut self,
        key: WindowKey,
        others: &[PathBuf],
        pending: Option<PathBuf>,
        select: bool,
        targets: &[Target],
    ) -> Vec<PathBuf> {
        let Some(app) = self.by_key(key) else {
            return others.to_vec();
        };
        if app.config.single_window != Some(true) {
            return others.to_vec();
        }
        let restore = app.config.restore_folder != Some(false);
        let saved = app.state.project_rail.clone();
        let current = app.session_key().or(pending);
        app.project_rail = Some(RailView::default());
        let mut rail = Rail {
            entries: Vec::new(),
            front: key,
            saved,
        };
        let mut windows = Vec::new();
        if restore {
            for entry in rail.saved.entries.clone() {
                if rail.find(&entry.path).is_none() {
                    rail.entries.push(Entry {
                        saved: entry,
                        key: None,
                    });
                }
            }
            for folder in others {
                if rail.saved.entries.is_empty() {
                    if rail.find(folder).is_none() {
                        rail.entries.push(new_entry(folder.clone()));
                    }
                } else if rail.find(folder).is_none() {
                    windows.push(folder.clone());
                }
            }
        }
        for target in targets {
            let path = &target.path;
            if !winc_backend::is_remote(path)
                && (winc_backend::fs::is_dir(path)
                    || crate::app::workspace::project::is_project(path))
                && rail.find(path).is_none()
            {
                rail.entries.push(new_entry(winc_editor::given_path(path)));
            }
        }
        if let Some(path) = current {
            let index = rail.find(&path).unwrap_or_else(|| {
                rail.entries.push(new_entry(path));
                rail.entries.len() - 1
            });
            rail.entries[index].key = Some(key);
        } else if select && !rail.entries.is_empty() {
            let index = rail
                .saved
                .active
                .as_deref()
                .and_then(|path| rail.find(path))
                .unwrap_or(0);
            self.shared
                .request(super::Request::Project(Command::Select(index)));
        }
        self.rail = Some(rail);
        self.sync_project_rail();
        windows
    }

    /// 在显式打开时复用已有条目，或为该目录分配独立的工作区。
    pub(super) fn open_project(&mut self, path: &Path, token: Option<String>) -> Option<WindowKey> {
        let index = self.project_index(path)?;
        let key = self.select_project(index, true)?;
        if let Some(app) = self.by_key(key) {
            app.set_activation(token);
            app.raise();
        }
        Some(key)
    }

    pub(super) fn project_index(&mut self, path: &Path) -> Option<usize> {
        let front = self.rail.as_ref()?.front;
        if self.quitting.is_some() || self.by_key(front)?.project_window_busy() {
            return None;
        }
        let rail = self.rail.as_mut()?;
        let path = winc_editor::given_path(path);
        if let Some(index) = rail.find(&path) {
            return Some(index);
        }
        rail.entries.push(new_entry(path));
        Some(rail.entries.len() - 1)
    }

    /// 切到指定条目；上次未能打开时可以重试。
    pub(super) fn select_project(&mut self, index: usize, open: bool) -> Option<WindowKey> {
        let rail = self.rail.as_ref()?;
        let entry = rail.entries.get(index)?;
        let target = entry.key;
        let path = entry.saved.path.clone();
        let front = rail.front;
        let use_front = rail.selected().is_none();
        let key = match target {
            Some(key) => key,
            None if use_front => front,
            None => {
                if self.by_key(front)?.project_window_busy() {
                    return None;
                }
                self.new_project_app(front)?
            }
        };
        if !self.show_project(key) {
            return None;
        }
        self.rail.as_mut()?.entries[index].key = Some(key);
        self.activate(key);
        self.sync_project_rail();
        let app = self.by_key(key)?;
        if open {
            app.open_rail_target(&path);
        }
        Some(key)
    }

    fn new_project_app(&mut self, front: WindowKey) -> Option<WindowKey> {
        let template = self.template.clone()?;
        let app = self.by_key(front)?;
        let (config, fonts) = (app.config.clone(), app.fonts());
        let key = self.create_app(config, Some(fonts), template)?;
        let app = self.by_key(key)?;
        app.project_rail = Some(RailView::default());
        app.window.focused = false;
        Some(key)
    }

    /// 转交原生窗口和渲染器，保持两个 App 的事件收件地址不变。
    pub(super) fn show_project(&mut self, key: WindowKey) -> bool {
        let Some(rail) = self.rail.as_mut() else {
            return false;
        };
        let front = rail.front;
        if front == key {
            return true;
        }
        let Some(from) = self.windows.iter().position(|slot| slot.key == front) else {
            return false;
        };
        let Some(to) = self.windows.iter().position(|slot| slot.key == key) else {
            return false;
        };
        if self.windows[from].app.project_window_busy() {
            return false;
        }
        let (from, to) = if from < to {
            let (left, right) = self.windows.split_at_mut(to);
            (&mut left[from].app, &mut right[0].app)
        } else {
            let (left, right) = self.windows.split_at_mut(from);
            (&mut right[0].app, &mut left[to].app)
        };
        from.transfer_project_window(to);
        rail.front = key;
        true
    }

    pub(super) fn focus_project_if_needed(&mut self, key: WindowKey) -> bool {
        self.rail.as_ref().is_none_or(|rail| !rail.contains(key)) || self.show_project(key)
    }

    /// SSH 解析出的真实路径交给发起打开的工作区，即使它现在处于后台。
    pub(super) fn project_connected(&mut self, from: WindowKey, path: PathBuf, files: Vec<Target>) {
        let Some(rail) = &self.rail else { return };
        let Some(index) = rail
            .entries
            .iter()
            .position(|entry| entry.key == Some(from))
        else {
            if rail.front == from {
                self.open_connected_project(&path, files);
            }
            return;
        };
        if self
            .by_key(from)
            .is_some_and(|app| app.editor.root().is_some())
        {
            if self.rail.as_ref().is_some_and(|rail| rail.front == from) {
                self.open_connected_project(&path, files);
            }
            return;
        }
        let rail = self.rail.as_mut().unwrap();
        if let Some(other) = rail.find(&path).filter(|&other| other != index) {
            // 路径经远端解析后命中已有条目。例如同一主机上经符号链接打开的目录。
            let foreground = rail.front == from;
            let existing = rail.entries[other].key;
            if existing.is_none() {
                rail.entries[other].key = Some(from);
                rail.entries.remove(index);
            } else if let Some(existing) = existing {
                if foreground && !self.show_project(existing) {
                    return;
                }
                self.rail.as_mut().unwrap().entries.remove(index);
                self.windows.retain(|slot| slot.key != from);
                if foreground {
                    self.activate(existing);
                }
                if let Some(app) = self.by_key(existing) {
                    app.open_project_files(&files);
                }
                return;
            }
        } else {
            rail.entries[index].saved.path = path.clone();
        }
        if let Some(app) = self.by_key(from) {
            app.open_folder_now(&path);
            app.open_project_files(&files);
        }
    }

    fn open_connected_project(&mut self, path: &Path, files: Vec<Target>) {
        if let Some(key) = self.open_project(path, None)
            && let Some(app) = self.by_key(key)
        {
            app.open_project_files(&files);
        }
    }

    pub(super) fn project_command(&mut self, command: Command) {
        let Some(rail) = &self.rail else { return };
        if self.quitting.is_some() {
            return;
        }
        match command {
            Command::Select(index) => {
                self.select_project(index, true);
            }
            Command::Step(next) => {
                let len = rail.entries.len();
                if len > 0 {
                    let index = match rail.selected() {
                        Some(i) if next => (i + 1) % len,
                        Some(i) => (i + len - 1) % len,
                        None if next => 0,
                        None => len - 1,
                    };
                    self.select_project(index, true);
                }
            }
            Command::Move(index, down) => {
                let other = if down {
                    index.checked_add(1)
                } else {
                    index.checked_sub(1)
                };
                let entries = &mut self.rail.as_mut().unwrap().entries;
                if let Some(other) = other.filter(|&other| entries.len() > index.max(other)) {
                    entries.swap(index, other);
                }
            }
            Command::Name(ref path, ref value) | Command::Label(ref path, ref value) => {
                let name = matches!(command, Command::Name(..));
                if let Some(index) = rail.find(path) {
                    let entry = &mut self.rail.as_mut().unwrap().entries[index].saved;
                    let text = value.trim();
                    let into = if name {
                        &mut entry.name
                    } else {
                        &mut entry.label
                    };
                    *into = (!text.is_empty()).then(|| text.to_owned());
                }
            }
            Command::Remove(index) => {
                self.request_remove_project(index);
            }
            Command::CloseWorkspace(key) => {
                if let Some(index) = rail.entries.iter().position(|entry| entry.key == Some(key)) {
                    self.request_remove_project(index);
                }
            }
            Command::Removed(key) => self.remove_project(key),
        }
    }

    fn request_remove_project(&mut self, index: usize) {
        let Some(rail) = &mut self.rail else { return };
        let Some(entry) = rail.entries.get(index) else {
            return;
        };
        if entry.key.is_none() {
            rail.entries.remove(index);
        } else if let Some(key) = self.select_project(index, false)
            && let Some(app) = self.by_key(key)
        {
            app.request_remove_project();
        }
    }

    fn remove_project(&mut self, key: WindowKey) {
        let Some(rail) = &mut self.rail else { return };
        let Some(index) = rail.entries.iter().position(|entry| entry.key == Some(key)) else {
            return;
        };
        if rail.front == key {
            let neighbor = rail
                .entries
                .get(index + 1)
                .or_else(|| index.checked_sub(1).and_then(|i| rail.entries.get(i)));
            let new = match neighbor.and_then(|entry| entry.key) {
                Some(next) => Some(next),
                None => self.new_project_app(key),
            };
            if let Some(new) = new {
                self.show_project(new);
                self.activate(new);
            }
        }
        let rail = self.rail.as_mut().unwrap();
        rail.entries.remove(index);
        let front = rail.front;
        let selected = rail.selected();
        let has_next = !rail.entries.is_empty();
        if front != key {
            self.windows.retain(|slot| slot.key != key);
        }
        if selected.is_none() && has_next {
            self.select_project(
                index.min(self.rail.as_ref().unwrap().entries.len() - 1),
                true,
            );
        } else if selected.is_none()
            && let Some(app) = self.by_key(front)
        {
            app.show_startup_view();
        }
    }

    pub(super) fn finish_project_host_close(&mut self) {
        let Some(rail) = &self.rail else { return };
        let front = rail.front;
        for slot in &mut self.windows {
            if rail.contains(slot.key) && slot.key != front {
                slot.app.prepare_exit();
                slot.app.hide_project_host();
            }
        }
        self.windows
            .retain(|slot| slot.key == front || !rail.contains(slot.key));
        self.rail.as_mut().unwrap().entries.clear();
        self.quitting = None;
        if let Some(app) = self.by_key(front) {
            app.hide_project_host();
        }
        self.active = self
            .windows
            .iter()
            .find(|slot| slot.key != front)
            .map(|slot| slot.key)
            .or(Some(front));
    }

    pub(super) fn sync_project_rail(&mut self) {
        let Some(rail) = &self.rail else { return };
        let front = rail.front;
        let selected = rail.selected();
        let items: Vec<_> = rail
            .entries
            .iter()
            .map(|entry| Item {
                connected: winc_backend::locate(&entry.saved.path)
                    .map(|at| winc_backend::remote::is_connected(&at.target)),
                entry: entry.saved.clone(),
            })
            .collect();
        let Some(app) = self.by_key(front) else {
            return;
        };
        let restore = app.config.restore_folder != Some(false);
        let view = app.project_rail.get_or_insert_with(RailView::default);
        if view.selected != selected || view.items != items {
            view.selected = selected;
            view.items = items;
            app.reveal_active_project();
            app.request_redraw();
        }
        let rail = self.rail.as_mut().unwrap();
        let saved = rail.snapshot(restore);
        if rail.saved != saved && self.quitting.is_none() {
            rail.saved = saved.clone();
            if let Some(path) = self.template.as_ref().and_then(|t| t.state_path.clone()) {
                winc_config::state_writer::update(
                    path,
                    State::default(),
                    move |state| {
                        state.project_rail = saved;
                    },
                    |_, result| {
                        if let Err(e) = result {
                            eprintln!("winc: 无法记下项目栏：{e}");
                        }
                    },
                );
            }
        }
    }
}

fn new_entry(path: PathBuf) -> Entry {
    Entry {
        saved: ProjectEntry {
            path,
            name: None,
            label: None,
        },
        key: None,
    }
}
