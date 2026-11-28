//! Session management in the History tab: search filter, rename, archive, and fork (P0-4).

use super::*;

#[derive(Default)]
pub(crate) struct HistoryState {
    pub(crate) filter: TextField,
    pub(crate) filter_focused: bool,
    pub(crate) renaming: Option<(String, TextField)>,
}

impl Panel {
    /// Returns history sessions matching the current case-insensitive search query.
    pub(crate) fn filtered_history(&self) -> Vec<&Session> {
        let query = self.history_ui.filter.text().trim().to_ascii_lowercase();
        self.history()
            .iter()
            // Freshly created sessions without any prompt are not worth listing.
            .filter(|session| !session.title.trim().is_empty())
            .filter(|session| {
                query.is_empty()
                    || session.title.to_ascii_lowercase().contains(&query)
                    || session.id.to_ascii_lowercase().contains(&query)
            })
            .collect()
    }

    /// Returns whether a text input inside the History tab currently owns keyboard input.
    pub(crate) fn history_field_focused(&self) -> bool {
        self.tab == Tab::History
            && (self.history_ui.renaming.is_some() || self.history_ui.filter_focused)
    }

    pub(super) fn history_active_field_mut(&mut self) -> Option<&mut TextField> {
        if self.tab != Tab::History {
            return None;
        }
        if let Some((_, field)) = &mut self.history_ui.renaming {
            return Some(field);
        }
        if self.history_ui.filter_focused {
            return Some(&mut self.history_ui.filter);
        }
        None
    }

    pub(super) fn clear_history_focus(&mut self) {
        self.history_ui.filter_focused = false;
        self.history_ui.renaming = None;
    }

    pub(super) fn focus_history_filter(&mut self) {
        self.history_ui.renaming = None;
        self.history_ui.filter_focused = true;
    }

    pub(super) fn clear_history_filter(&mut self) {
        self.history_ui.filter.set_text("");
        self.scroll = 0.0;
        self.history_ui.renaming = None;
        self.history_ui.filter_focused = true;
    }

    /// Opens the first matching session when pressing Enter inside the History search input.
    pub(crate) fn open_first_filtered_history(&mut self) -> bool {
        if self.tab != Tab::History || self.history_ui.filter.text().trim().is_empty() {
            return false;
        }
        let Some(first) = self
            .filtered_history()
            .first()
            .map(|session| session.id.clone())
        else {
            return false;
        };
        self.clear_history_focus();
        self.choose(first);
        true
    }

    /// Starts inline renaming for one session row in the History tab.
    pub(super) fn start_rename_session(&mut self, id: String) {
        if !self.capabilities.rename {
            return;
        }
        let current_title = self
            .history()
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.title.clone())
            .or_else(|| self.conversations.get(&id).map(|c| c.session.title.clone()))
            .unwrap_or_default();
        let mut field = TextField::default();
        field.set_text(&current_title);
        field.select_all();
        self.history_ui.filter_focused = false;
        self.history_ui.renaming = Some((id, field));
    }

    /// Confirms an active inline rename and submits `Command::RenameSession`.
    pub(crate) fn commit_rename_session(&mut self) -> bool {
        let Some((session, field)) = self.history_ui.renaming.take() else {
            return false;
        };
        let title = field.text().trim().to_owned();
        if title.is_empty() {
            return true;
        }
        self.title_received(&session, Some(title.clone()));
        self.submit(Command::RenameSession { session, title });
        true
    }

    /// Cancels inline rename or unfocuses/clears the history search box on Escape.
    pub(crate) fn cancel_history_input(&mut self) -> bool {
        if self.tab != Tab::History {
            return false;
        }
        if self.history_ui.renaming.take().is_some() {
            return true;
        }
        if self.history_ui.filter_focused {
            if !self.history_ui.filter.text().is_empty() {
                self.history_ui.filter.set_text("");
                self.scroll = 0.0;
            } else {
                self.history_ui.filter_focused = false;
            }
            return true;
        }
        false
    }

    /// Returns whether the backend can fork a session.
    pub(crate) fn can_fork(&self) -> bool {
        self.connection == Connection::Ready && self.opening.is_none() && self.capabilities.fork
    }

    /// Forks a session by ID and switches to it once opened.
    pub(super) fn fork_session(&mut self, id: String) -> bool {
        if !self.can_fork() {
            return false;
        }
        let Some(request) = self.submit(Command::ForkSession(id)) else {
            return false;
        };
        self.opening = Some(Opening {
            request,
            send: false,
            is_new: false,
        });
        true
    }

    /// Forks the currently active conversation.
    pub(super) fn fork_current_session(&mut self) -> bool {
        let Some(id) = self.selected.clone() else {
            return false;
        };
        self.fork_session(id)
    }

    /// Archives a session and removes it from the local catalog.
    pub(super) fn archive_session(&mut self, id: String) {
        if !self.capabilities.archive || self.connection != Connection::Ready || self.pending(&id) {
            return;
        }
        if self.submit(Command::ArchiveSession(id.clone())).is_some() {
            self.session_archived(&id);
        }
    }

    /// Handles `Event::SessionArchived` (or local optimistic archive removal).
    pub(super) fn session_archived(&mut self, id: &str) {
        self.catalog.history.retain(|entry| entry.id != id);
        self.conversations.remove(id);
        self.approvals
            .retain(|approval| approval.turn.session != id);
        self.elicitations
            .retain(|draft| draft.request.session != id);
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
            self.field.set_text("");
            self.attachments.clear();
            self.images.clear();
            self.selection = None;
        }
        if self
            .history_ui
            .renaming
            .as_ref()
            .is_some_and(|(renaming_id, _)| renaming_id == id)
        {
            self.history_ui.renaming = None;
        }
    }
}
