//! Manage Winc's macOS window groups while preserving each editor's state.

use super::*;
use crate::app::window_tabs::WindowTab;

/// A sequence of window closes, each using the window's normal save prompts.
pub(super) struct WindowTabClosures {
    keep: WindowKey,
    remaining: Vec<WindowKey>,
    asking: Option<(WindowKey, bool)>,
}

impl Winc {
    pub(super) fn new_tab_group(&mut self) -> u64 {
        let group = self.next_tab_group;
        self.next_tab_group += 1;
        group
    }

    fn tab_group(&self, key: WindowKey) -> Option<u64> {
        self.windows
            .iter()
            .find(|s| s.key == key && !s.app.is_settings_window() && !s.app.window.hidden)
            .map(|s| s.tab_group)
    }

    fn group_tabs(&self, group: u64) -> Vec<WindowKey> {
        self.windows
            .iter()
            .filter(|s| s.tab_group == group && !s.app.is_settings_window() && !s.app.window.hidden)
            .map(|s| s.key)
            .collect()
    }

    /// Update the tab bars after titles or groups change.
    pub(super) fn refresh_window_tabs(&mut self) {
        if !crate::macos::window_tabs_enabled() {
            return;
        }
        let tabs: Vec<_> = self
            .windows
            .iter()
            .filter(|s| !s.app.is_settings_window() && !s.app.window.hidden)
            .map(|s| {
                (
                    s.tab_group,
                    WindowTab {
                        key: s.key,
                        title: s.app.window_tab_title(),
                        selected: s.tab_selected,
                    },
                )
            })
            .collect();
        for slot in &mut self.windows {
            if !slot.app.is_settings_window() {
                let group = slot.tab_group;
                slot.app.update_window_tabs(
                    tabs.iter()
                        .filter(|(g, _)| *g == group)
                        .map(|(_, tab)| tab.clone())
                        .collect(),
                );
            }
        }
    }

    /// Switch the visible window in a group, keeping its frame in place.
    pub(super) fn select_window_tab(&mut self, key: WindowKey) {
        let Some(group) = self.tab_group(key) else {
            return;
        };
        let source = self
            .windows
            .iter()
            .find(|s| {
                s.tab_group == group && s.tab_selected && !s.app.window.hidden && s.key != key
            })
            .and_then(|s| s.app.system_window().cloned());
        let target = self
            .by_key(key)
            .and_then(|app| app.system_window().cloned());
        if let (Some(source), Some(target)) = (&source, &target) {
            if let Ok(position) = source.outer_position() {
                target.set_outer_position(position);
            }
            let _ = target.request_inner_size(source.inner_size());
            target.set_maximized(source.is_maximized());
        }
        for slot in &mut self.windows {
            if slot.tab_group == group && !slot.app.is_settings_window() {
                slot.tab_selected = slot.key == key;
                if !slot.app.window.hidden
                    && let Some(window) = slot.app.system_window()
                {
                    window.set_visible(slot.tab_selected);
                }
            }
        }
        if let Some(app) = self.by_key(key) {
            app.raise();
        }
        self.activate(key);
        self.refresh_window_tabs();
    }

    pub(super) fn window_tab_command(
        &mut self,
        event_loop: &ActiveEventLoop,
        command: WindowTabCommand,
    ) {
        match command {
            WindowTabCommand::New(parent) => {
                let Some(group) = self.tab_group(parent) else {
                    return;
                };
                if self.by_key(parent).is_some_and(|app| app.is_fullscreen()) {
                    if let Some(app) = self
                        .new_window(event_loop, None, None, true)
                        .and_then(|key| self.by_key(key))
                    {
                        app.raise();
                    }
                    return;
                }
                let Some(key) =
                    self.new_window_with_fullscreen(event_loop, None, None, false, false)
                else {
                    return;
                };
                if let Some(slot) = self.windows.iter_mut().find(|s| s.key == key) {
                    slot.tab_group = group;
                }
                self.select_window_tab(key);
            }
            WindowTabCommand::Select(key) => self.select_window_tab(key),
            WindowTabCommand::Close(key) => {
                self.select_window_tab(key);
                if let Some(app) = self.by_key(key) {
                    app.request_close_window();
                }
            }
            WindowTabCommand::CloseOthers(key) => self.close_other_window_tabs(key),
            WindowTabCommand::Previous(key) | WindowTabCommand::Next(key) => {
                let Some(group) = self.tab_group(key) else {
                    return;
                };
                let tabs = self.group_tabs(group);
                let Some(at) = tabs.iter().position(|&k| k == key) else {
                    return;
                };
                let next = if matches!(command, WindowTabCommand::Previous(_)) {
                    (at + tabs.len() - 1) % tabs.len()
                } else {
                    (at + 1) % tabs.len()
                };
                self.select_window_tab(tabs[next]);
            }
            WindowTabCommand::MoveToWindow(key) => self.move_window_tab(key),
            WindowTabCommand::MergeAll => self.merge_window_tabs(),
        }
        self.refresh_window_tabs();
    }

    /// Detach a tab into a separate window without losing its editor state.
    fn move_window_tab(&mut self, key: WindowKey) {
        let Some(group) = self.tab_group(key) else {
            return;
        };
        let tabs = self.group_tabs(group);
        if tabs.len() < 2 {
            return;
        }
        let remaining = *tabs.iter().find(|&&k| k != key).unwrap();
        let fresh = self.new_tab_group();
        if let Some(slot) = self.windows.iter_mut().find(|s| s.key == key) {
            slot.tab_group = fresh;
            slot.tab_selected = true;
        }
        self.select_window_tab(remaining);
        if let Some(app) = self.by_key(key) {
            if let Some(window) = app.system_window()
                && let Ok(mut pos) = window.outer_position()
            {
                pos.x += 32;
                pos.y += 32;
                window.set_outer_position(pos);
            }
            app.raise();
        }
        self.activate(key);
    }

    /// Merge eligible windows into the active window's group.
    pub(super) fn merge_window_tabs(&mut self) {
        let active = self.active_key();
        let Some(key) = self
            .windows
            .iter()
            .filter(|s| {
                s.tab_selected
                    && !s.app.is_settings_window()
                    && !s.app.window.hidden
                    && !s.app.is_fullscreen()
            })
            .max_by_key(|s| (Some(s.key) == active, s.active_at))
            .map(|s| s.key)
        else {
            return;
        };
        let Some(group) = self.tab_group(key) else {
            return;
        };
        for slot in &mut self.windows {
            if !slot.app.is_settings_window()
                && !slot.app.window.hidden
                && !slot.app.is_fullscreen()
            {
                slot.tab_group = group;
                slot.tab_selected = slot.key == key;
                if let Some(window) = slot.app.system_window() {
                    window.set_visible(slot.tab_selected);
                }
            }
        }
        self.select_window_tab(key);
    }

    fn close_other_window_tabs(&mut self, keep: WindowKey) {
        if self.closing_window_tabs.is_some() || self.quitting.is_some() {
            return;
        }
        let Some(group) = self.tab_group(keep) else {
            return;
        };
        let remaining = self
            .group_tabs(group)
            .into_iter()
            .filter(|key| *key != keep)
            .collect();
        self.select_window_tab(keep);
        self.closing_window_tabs = Some(WindowTabClosures {
            keep,
            remaining,
            asking: None,
        });
        self.advance_window_tab_closures();
    }

    /// Wait for each close prompt. Canceling one stops the remaining closes.
    pub(super) fn advance_window_tab_closures(&mut self) {
        if self.quitting.is_some() || self.windows.iter().any(|s| s.app.quit_pending()) {
            self.closing_window_tabs = None;
            return;
        }
        let Some(mut closing) = self.closing_window_tabs.take() else {
            return;
        };
        loop {
            if let Some((key, deferred)) = closing.asking.take() {
                let Some(app) = self.by_key(key) else {
                    continue;
                };
                if !app.window.hidden {
                    if app.closing_pending() {
                        closing.asking = Some((key, deferred));
                        self.closing_window_tabs = Some(closing);
                        return;
                    }
                    if !deferred {
                        return;
                    }
                    app.request_close_window();
                    closing.asking = Some((key, false));
                    continue;
                }
            }
            let Some(key) = closing.remaining.pop() else {
                self.select_window_tab(closing.keep);
                return;
            };
            if self.tab_group(key).is_none() {
                continue;
            }
            self.select_window_tab(key);
            if let Some(app) = self.by_key(key) {
                let deferred = app.closing_pending();
                if !deferred {
                    app.request_close_window();
                }
                closing.asking = Some((key, deferred));
            }
        }
    }

    pub(super) fn window_tab_menu(&mut self, event_loop: &ActiveEventLoop, menu: WindowTabMenu) {
        if menu == WindowTabMenu::MergeAll {
            self.window_tab_command(event_loop, WindowTabCommand::MergeAll);
            return;
        }
        let Some(key) = self.recent_editor_key(true) else {
            return;
        };
        let command = match menu {
            WindowTabMenu::Previous => WindowTabCommand::Previous(key),
            WindowTabMenu::Next => WindowTabCommand::Next(key),
            WindowTabMenu::MoveToWindow => WindowTabCommand::MoveToWindow(key),
            WindowTabMenu::MergeAll => WindowTabCommand::MergeAll,
        };
        self.window_tab_command(event_loop, command);
    }

    /// Reveal a remaining tab when the selected window is closed.
    pub(super) fn restore_window_tab(&mut self) {
        if self.quitting.is_some() {
            return;
        }
        let closed = self
            .windows
            .iter()
            .find(|s| s.tab_selected && s.app.window.hidden)
            .map(|s| s.tab_group);
        if let Some(group) = closed
            && !self
                .windows
                .iter()
                .any(|s| s.tab_group == group && s.tab_selected && !s.app.window.hidden)
            && let Some(key) = self.group_tabs(group).first().copied()
        {
            self.select_window_tab(key);
        }
    }
}

#[cfg(test)]
mod tests;
