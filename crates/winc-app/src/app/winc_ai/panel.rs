//! Visibility, restoration and conversation selection for the Winc AI panel.

use super::*;
use crate::app::{App, AuxTab, Focus};

impl App {
    pub(crate) fn winc_ai_shown(&self) -> bool {
        self.winc_ai.in_panel
            && self.winc_ai.open
            && self
                .terminal
                .dock_visible(self.aux_tab_dock(AuxTab::WincAi))
    }

    fn ai_panel_state(&self) -> winc_config::AiPanelState {
        winc_config::AiPanelState {
            open: self.winc_ai.open,
            visible: self.winc_ai_shown(),
            right: self.winc_ai.right,
            thread: self.winc_ai.thread.as_ref().map(|t| t.summary.id.clone()),
        }
    }

    pub(in crate::app) fn remember_winc_ai(&mut self) {
        let state = self.ai_panel_state();
        if self.state.ai_panel.as_ref() != Some(&state) {
            self.update_state(move |saved| saved.ai_panel = Some(state));
        }
    }

    pub(crate) fn winc_ai_context(&self) -> Context {
        Context {
            state: self.ai_panel_state(),
            thread: self.winc_ai.thread.clone(),
        }
    }

    pub(crate) fn inherit_winc_ai(&mut self, context: Context) {
        self.cancel_winc_ai_request();
        self.winc_ai.after_open = None;
        if self.winc_ai.in_panel && !context.state.visible {
            let dock = self.aux_tab_dock(AuxTab::WincAi);
            self.winc_ai.open = false;
            self.winc_ai.in_panel = false;
            self.after_aux_tab_closed(dock);
        }
        self.winc_ai.right = context.state.right;
        self.winc_ai.thread = context.thread;
        self.winc_ai.open = context.state.open;
        self.winc_ai.error = None;
        self.winc_ai.composer.reset();
        if context.state.visible {
            self.show_winc_ai();
        }
        self.remember_winc_ai();
    }

    pub(in crate::app) fn restore_winc_ai(&mut self) {
        if self.frame.bench.silent() || self.is_settings_window() {
            return;
        }
        let Some(state) = self.state.ai_panel.clone() else {
            return;
        };
        self.winc_ai.right = state.right;
        self.winc_ai.open = state.open;
        if !state.open {
            return;
        }
        if state.visible {
            let dock = self.aux_tab_dock(AuxTab::WincAi);
            self.hide_aux_tab(dock);
            self.winc_ai.in_panel = true;
            self.reveal_aux_panel(dock);
            self.relayout();
        }
        if let Some(id) = state.thread.as_deref() {
            self.load_winc_ai_thread(id);
        }
    }

    pub(in crate::app) fn winc_ai_store(&mut self) -> Result<&winc_store::Store, String> {
        #[cfg(test)]
        if self.winc_ai.store.is_none() {
            let path = self
                .store
                .state_path
                .as_deref()
                .ok_or_else(|| "Local storage is unavailable".to_owned())?;
            let store = crate::secure_store::open(path).map_err(|e| e.to_string())?;
            self.winc_ai.store = Some(store);
        }
        self.winc_ai
            .store
            .as_ref()
            .ok_or_else(|| "Local storage is unavailable".to_owned())
    }

    /// System credential access can display an OS prompt. Keep it off the UI
    /// thread and resume the most recent action once storage is available.
    pub(super) fn ensure_winc_ai_store(&mut self, action: AfterStoreOpen) -> bool {
        if self.winc_ai.store.is_some() {
            return true;
        }
        let Some(path) = self.store.state_path.clone() else {
            self.winc_ai.error = Some("Local storage is unavailable".into());
            self.request_redraw();
            return false;
        };
        self.winc_ai.after_open = Some(action);
        if self.winc_ai.opening.is_none() {
            let result = Arc::new(Mutex::new(None));
            let output = Arc::clone(&result);
            self.winc_ai.opening = Some(result);
            self.spawn_blocking_then(crate::app::UserEvent::WincAiStoreReady, move || {
                let store = crate::secure_store::open(&path).map_err(|e| e.to_string());
                *output.lock().unwrap() = Some(store);
            });
        }
        false
    }

    pub(in crate::app) fn finish_winc_ai_store(&mut self) {
        let Some(opening) = self.winc_ai.opening.take() else {
            return;
        };
        let result = opening.lock().unwrap().take();
        let action = self.winc_ai.after_open.take();
        match result {
            Some(Ok(store)) => self.winc_ai.store = Some(store),
            Some(Err(error)) => {
                self.winc_ai.error = Some(error);
                self.request_redraw();
                return;
            }
            None => return,
        }
        match action {
            Some(AfterStoreOpen::Conversations) if self.winc_ai_shown() => {
                self.open_winc_ai_conversations()
            }
            Some(AfterStoreOpen::Load(id)) => self.load_winc_ai_thread(&id),
            Some(AfterStoreOpen::Send { text, thread })
                if self.winc_ai_shown()
                    && self.winc_ai.composer.textarea.field.text() == text
                    && self.winc_ai.thread.as_ref().map(|t| &t.summary.id) == thread.as_ref() =>
            {
                self.send_winc_ai()
            }
            _ => {}
        }
        self.request_redraw();
    }

    pub(in crate::app) fn open_winc_ai_conversations(&mut self) {
        if !self.ensure_winc_ai_store(AfterStoreOpen::Conversations) {
            return;
        }
        self.winc_ai.history.clear();
        self.refresh_winc_ai_history();
        let button = self.winc_ai_parts().new;
        self.open_context_menu(
            crate::app::input::context_menu::MenuTarget::WincAiConversations,
            (button.x, button.bottom()),
        );
    }

    pub(in crate::app) fn refresh_winc_ai_history(&mut self) -> bool {
        let result = self
            .winc_ai_store()
            .and_then(|store| Thread::list(store).map_err(|e| e.to_string()));
        match result {
            Ok(history) => {
                self.winc_ai.history = history;
                true
            }
            Err(error) => {
                self.winc_ai.error = Some(error);
                self.request_redraw();
                false
            }
        }
    }

    pub(in crate::app) fn load_winc_ai_thread(&mut self, id: &str) {
        if !self.ensure_winc_ai_store(AfterStoreOpen::Load(id.to_owned())) {
            return;
        }
        let result = self
            .winc_ai_store()
            .and_then(|store| Thread::load(store, id).map_err(|e| e.to_string()));
        match result {
            Ok(Some(thread)) => {
                self.cancel_winc_ai_request();
                self.winc_ai.thread = Some(thread);
                self.winc_ai.composer.reset();
                self.winc_ai.error = None;
                self.winc_ai.scroll = None;
                self.winc_ai.content_height = 0.0;
                self.remember_winc_ai();
            }
            Ok(None) => self.winc_ai.error = Some("Conversation not found".into()),
            Err(error) => self.winc_ai.error = Some(error),
        }
        self.request_redraw();
    }

    pub(in crate::app) fn show_winc_ai(&mut self) {
        let dock = self.aux_tab_dock(AuxTab::WincAi);
        self.hide_aux_tab(dock);
        self.winc_ai.open = true;
        self.winc_ai.in_panel = true;
        self.reveal_aux_panel(dock);
        self.set_focus(Focus::WincAi);
        self.relayout();
        self.remember_winc_ai();
        self.request_redraw();
    }

    pub(in crate::app) fn toggle_winc_ai(&mut self) {
        if self.winc_ai_shown() {
            self.close_winc_ai();
        } else {
            self.show_winc_ai();
        }
    }

    pub(in crate::app) fn close_winc_ai(&mut self) {
        self.winc_ai.after_open = None;
        let dock = self.aux_tab_dock(AuxTab::WincAi);
        self.winc_ai.open = false;
        self.winc_ai.in_panel = false;
        if self.focus == Focus::WincAi {
            self.set_focus(Focus::Editor);
        }
        self.after_aux_tab_closed(dock);
        self.remember_winc_ai();
    }

    fn cancel_winc_ai_request(&mut self) {
        self.winc_ai.resolving = None;
        if let Some((_, cancel)) = self.winc_ai.pending.take() {
            cancel.cancel();
        }
    }

    pub(in crate::app) fn new_winc_ai(&mut self) {
        self.cancel_winc_ai_request();
        self.winc_ai.after_open = None;
        self.winc_ai.thread = None;
        self.winc_ai.error = None;
        self.winc_ai.scroll = None;
        self.winc_ai.content_height = 0.0;
        self.winc_ai.composer.reset();
        self.set_focus(Focus::WincAi);
        self.remember_winc_ai();
        self.request_redraw();
    }
}
