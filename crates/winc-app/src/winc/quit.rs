//! 退出流程：逐个询问各窗口、记下现场，在语言服务器完成关闭握手之前结束界面。

use std::path::PathBuf;

use winc_config::State;

use super::{Winc, WindowKey};

/// ⌘Q 退出全部窗口的进度：正在问的窗口，和还没问的。
#[derive(Debug, Default)]
pub(super) struct Quitting {
    asking: Option<Asking>,
    rest: Vec<WindowKey>,
    /// 已同意退出的各窗口同意时会丢失的修改（[`App::unsaved_on_quit`]）。
    ///
    /// 别的窗口还在询问时，已同意退出的窗口仍可编辑；全部同意后与当时比较，又有修改的窗口
    /// 重新询问。
    agreed: Vec<(WindowKey, Vec<(winc_editor::DocumentId, u64)>)>,
    active: Option<WindowKey>,
    rail_front: Option<WindowKey>,
    close_host: bool,
}

/// 正在请其退出的窗口。
#[derive(Debug, Clone, Copy)]
struct Asking {
    key: WindowKey,
    /// 请求该窗口退出时它正在进行另一项询问（例如关闭标签时的保存确认），退出请求被推迟：
    /// 该询问结束后再次请求，不视为用户取消了退出。
    deferred: bool,
}

impl Winc {
    pub(super) fn close_project_host(&mut self) {
        let Some(rail) = &self.rail else { return };
        if self.quitting.is_some() {
            return;
        }
        let front = rail.front;
        let active = self.active_key();
        let close_host = self.windows.iter().any(|s| !rail.contains(s.key))
            || (cfg!(target_os = "macos")
                && self
                    .windows
                    .iter()
                    .find(|s| s.key == front)
                    .is_some_and(|s| s.app.config.quit_on_last_window_close != Some(true)));
        let rest = self
            .windows
            .iter()
            .filter(|s| !close_host || rail.contains(s.key))
            .map(|s| s.key)
            .collect();
        self.quitting = Some(Quitting {
            active,
            rail_front: Some(front),
            close_host,
            rest,
            ..Quitting::default()
        });
    }

    /// 推进退出流程：有窗口请求退出（⌘Q，`Closing::quit_requested`）时逐个请求其他窗口退出，
    /// 由各窗口自行完成保存询问；全部窗口均已退出时返回 `true`，此时应结束事件循环。
    ///
    /// 任一窗口在询问期间选择「取消」时终止整个退出流程，已经同意退出的窗口保持打开。窗口正在
    /// 进行其他询问（关闭标签时的保存确认）时，等该询问结束后再请求它退出。
    pub(super) fn advance_quit(&mut self) -> bool {
        if self.left_screen {
            return !self.shared.lsp.borrow().running();
        }
        if self.quitting.is_none() {
            if !self
                .windows
                .iter()
                .any(|slot| slot.app.closing.quit_requested)
            {
                return false;
            }
            // 当前窗口最后退：下次启动打开的是它的目录（`State::last`）。从末尾往前问，当前窗口
            // 排在最前。
            let active = self.active_key();
            let mut rest: Vec<WindowKey> = (self.windows.iter())
                .filter(|slot| !slot.app.closing.quit_requested)
                .map(|slot| slot.key)
                .collect();
            rest.sort_by_key(|key| Some(*key) != active);
            let (asking, agreed) = (None, Vec::new());
            self.quitting = Some(Quitting {
                asking,
                rest,
                agreed,
                active,
                rail_front: self.rail.as_ref().map(|rail| rail.front),
                close_host: false,
            });
        }
        loop {
            let Some(quitting) = &mut self.quitting else {
                return false;
            };
            for slot in &self.windows {
                let known = quitting.agreed.iter().any(|(key, _)| *key == slot.key);
                if slot.app.closing.quit_requested && !known {
                    (quitting.agreed).push((slot.key, slot.app.unsaved_on_quit()));
                }
            }
            if let Some(asking) = quitting.asking {
                let Some(app) = self.windows.iter().find(|s| s.key == asking.key) else {
                    quitting.asking = None;
                    continue;
                };
                let app = &app.app;
                if app.closing.quit_requested {
                    quitting.asking = None;
                    continue;
                }
                if app.closing_pending() {
                    return false;
                }
                if !asking.deferred {
                    self.cancel_quit();
                    return false;
                }
                // 推迟退出请求的那次询问已经结束：再次请求退出。
                self.ask_to_quit(asking.key);
                continue;
            }
            let Some(key) = quitting.rest.pop() else {
                // 同意之后又有修改的窗口：撤回它的同意，重新询问。
                let edited = quitting.agreed.iter().position(|(key, unsaved)| {
                    let slot = self.windows.iter().find(|slot| slot.key == *key);
                    slot.is_some_and(|slot| slot.app.unsaved_on_quit() != *unsaved)
                });
                let Some(edited) = edited else {
                    let close_host = quitting.close_host;
                    self.restore_quit_selection();
                    if close_host {
                        self.finish_project_host_close();
                        return false;
                    }
                    if let Some(slot) = self.windows.first_mut() {
                        slot.app.stop_all_lsp();
                    }
                    let running = self.shared.lsp.borrow().running();
                    if running {
                        self.leave_screen();
                    }
                    return !running;
                };
                let (key, _) = quitting.agreed.remove(edited);
                if let Some(slot) = self.windows.iter_mut().find(|slot| slot.key == key) {
                    slot.app.closing.quit_requested = false;
                }
                self.ask_to_quit(key);
                continue;
            };
            if self.rail.as_ref().is_some_and(|rail| rail.contains(key)) && !self.show_project(key)
            {
                self.quitting.as_mut().unwrap().rest.push(key);
                return false;
            }
            self.ask_to_quit(key);
        }
    }

    /// 在语言服务器完成关闭握手之前结束界面：记下现场，隐藏各窗口，不再接收之后启动的 `winc`。
    ///
    /// 握手可能持续数秒。现场在释放应用锁之前写完，期间启动的 `winc` 作为新的应用读取到完整的
    /// 现场。
    fn leave_screen(&mut self) {
        self.record_exit();
        self.left_screen = true;
        for slot in &self.windows {
            if let Some(window) = slot.app.system_window() {
                window.set_visible(false);
            }
        }
        self.launches = None;
    }

    /// 记下各窗口退出时的现场并写入磁盘。
    pub(super) fn record_exit(&mut self) {
        // 当前窗口最后记现场：下次启动打开的是它的目录（`State::last`）。
        let active = self.active_key();
        self.windows.sort_by_key(|slot| Some(slot.key) == active);
        for slot in &mut self.windows {
            slot.app.prepare_exit();
        }
        // 各窗口提交的现场先写完：进程结束前文件里是全的，下面的写入也排在它们之后。
        winc_config::state_writer::flush();
        self.remember_windows();
    }

    /// 请窗口 `key` 退出，记为正在问的窗口。
    ///
    /// 该窗口正在进行其他询问（例如关闭标签时的保存确认）时，退出请求不会打断该询问，
    /// 记为推迟。
    fn ask_to_quit(&mut self, key: WindowKey) {
        if self.rail.as_ref().is_some_and(|rail| rail.contains(key)) && self.show_project(key) {
            self.active = Some(key);
            if let Some(app) = self.by_key(key).filter(|app| app.asks_before_quit()) {
                app.raise();
            }
        }
        let deferred = self.by_key(key).is_some_and(|app| {
            app.request_quit();
            !app.closing.quit_requested && app.closing_pending() && !app.quit_pending()
        });
        if let Some(quitting) = &mut self.quitting {
            quitting.asking = Some(Asking { key, deferred });
        }
    }

    /// 终止退出流程：已经同意退出的窗口保持打开，标签不关闭，备份继续写入。
    fn cancel_quit(&mut self) {
        self.restore_quit_selection();
        self.quitting = None;
        // 为重新启动、完成更新而发起的退出（`relaunch::request`、`updates::restart`）被取消后，
        // 之后的退出不再重新启动，也不再启动新版本。
        crate::relaunch::cancel();
        #[cfg(not(target_os = "macos"))]
        crate::updates::cancel_restart();
        for slot in &mut self.windows {
            slot.app.closing.quit_requested = false;
        }
    }

    fn restore_quit_selection(&mut self) {
        if let Some(quitting) = &self.quitting {
            let (front, active) = (quitting.rail_front, quitting.active);
            if let Some(front) = front {
                self.show_project(front);
                if let Some(active) = active {
                    self.activate(active);
                }
            }
        }
    }

    /// 退出时记下其他窗口开着的目录（`State::others`），下次启动时各开一个窗口；当前窗口打开了
    /// 目录时由它自己记入 `State::last`，没有打开目录时记下其中的标签（`State::standalone`）。
    ///
    /// 设置里关掉了「恢复上次的窗口」时不记。
    pub(super) fn remember_windows(&mut self) {
        let Some(path) = self.template.as_ref().and_then(|t| t.state_path.clone()) else {
            return;
        };
        let active = self.active_key();
        let current = self.windows.iter().find(|slot| Some(slot.key) == active);
        let reopen = current.is_none_or(|slot| slot.app.config.restore_folder != Some(false));
        let standalone = current
            .filter(|_| reopen)
            .and_then(|slot| slot.app.standalone_session());
        let mut others: Vec<PathBuf> = (self.windows.iter())
            .filter(|slot| reopen && Some(slot.key) != active)
            .filter_map(|slot| slot.app.session_key())
            .collect();
        let rail = self.rail.as_ref().map(|rail| rail.snapshot(reopen));
        if let Some(rail) = &rail {
            // 可以在下一次启动时切回每目录一个窗口。
            for entry in &rail.entries {
                if rail.active.as_ref() != Some(&entry.path) && !others.contains(&entry.path) {
                    others.push(entry.path.clone());
                }
            }
        }
        let (_, result) = State::update(&path, &State::default(), |state| {
            state.others = others;
            state.standalone = standalone;
            if let Some(rail) = rail {
                state.project_rail = rail;
            }
        });
        if let Err(e) = result {
            eprintln!("winc: 无法记下开着的窗口：{e}");
        }
    }
}
