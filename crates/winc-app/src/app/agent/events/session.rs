//! Session restoration and model-state event handling.

use super::*;

impl Panel {
    pub(super) fn handle_session_opened(&mut self, event: Event) {
        match event {
            Event::SessionOpened(id, mut session, history, older_cursor) => {
                let Some(opening) = self.opening.filter(|opening| opening.request == id) else {
                    return;
                };
                self.opening = None;
                let send = opening.send;
                let is_new = opening.is_new;
                let key = session.id.clone();
                if session.title.trim().is_empty() {
                    session.title = self
                        .conversations
                        .get(&key)
                        .map(|known| known.session.title.as_str())
                        .filter(|title| !title.trim().is_empty())
                        .map(str::to_owned)
                        .or_else(|| {
                            self.catalog
                                .history
                                .iter()
                                .find(|entry| entry.id == key && !entry.title.trim().is_empty())
                                .map(|entry| entry.title.clone())
                        })
                        .or_else(|| {
                            history
                                .iter()
                                .flat_map(|turn| &turn.items)
                                .filter(|item| item.kind == ItemKind::User)
                                .find_map(|item| sessions::prompt_title(&item.text))
                        })
                        .unwrap_or_default();
                }
                self.remember_session(&session);
                let conversation = self
                    .conversations
                    .entry(key.clone())
                    .or_insert_with(|| Conversation::new(session.clone()));
                conversation.loaded = true;
                conversation.older_cursor = older_cursor;
                conversation.session = session;
                if is_new && self.capabilities.plan_mode {
                    conversation.plan_mode = self.default_plan_mode;
                }
                let mut defer_send = false;
                if is_new {
                    if self.backend == Backend::Codex {
                        let seed_model = self
                            .saved_preferences
                            .model
                            .as_deref()
                            .or(self.default_model.as_deref());
                        let seed_effort = self
                            .saved_preferences
                            .effort
                            .as_deref()
                            .or(self.default_effort.as_deref());
                        if !self.catalog.models.is_empty() && self.catalog.model_cursor.is_none() {
                            conversation.model =
                                sessions::resolve_model(&self.catalog.models, seed_model, None)
                                    .map(|model| model.id.clone());
                            conversation.effort = sessions::resolve_effort(
                                &self.catalog.models,
                                seed_model,
                                seed_effort,
                                None,
                                None,
                            )
                            .map(str::to_owned);
                        } else {
                            conversation.model = seed_model.map(str::to_owned);
                            conversation.effort = seed_effort.map(str::to_owned);
                        }
                    } else {
                        conversation.mode.clone_from(&self.saved_preferences.mode);
                        conversation.model.clone_from(&self.saved_preferences.model);
                        conversation
                            .effort
                            .clone_from(&self.saved_preferences.effort);
                        defer_send = send && !self.saved_preferences.is_empty();
                        conversation.pending_restore = PendingRestore {
                            mode: self.saved_preferences.mode.clone(),
                            model: self.saved_preferences.model.clone(),
                            effort: self.saved_preferences.effort.clone(),
                            send_after_restore: defer_send,
                            ..PendingRestore::default()
                        };
                    }
                } else {
                    conversation.pending_restore = PendingRestore::default();
                    if conversation.model.is_none() && conversation.session.model.is_some() {
                        conversation.model = conversation.session.model.clone();
                        conversation.effort = conversation.session.effort.clone();
                    }
                }
                if !history.is_empty() && conversation.running.is_none() {
                    conversation.transcript.clear();
                    conversation.changes.clear();
                    conversation.change_turn = None;
                    conversation.turn_changes.clear();
                    conversation.turn_change_order.clear();
                    let root = self.root.as_deref();
                    let last_turn = history.last().map(|turn| turn.key.clone());
                    if last_turn != conversation.finished {
                        conversation.timing = None;
                    }
                    for turn in history {
                        for item in turn.items {
                            if item.kind == ItemKind::FileChange
                                && item.status == "completed"
                                && let Some(root) = root
                            {
                                for (path, stat) in editor::reported_changes(root, &item) {
                                    if Some(&turn.key) == last_turn.as_ref() {
                                        conversation.note_change(&turn.key, path, true, stat);
                                    } else {
                                        conversation.note_turn_change(&turn.key, path, true, stat);
                                    }
                                }
                            }
                            let mut card = Card::new(
                                turn.key.clone(),
                                item,
                                turn.status != TurnStatus::Running,
                            );
                            card.turn_finished = turn.status != TurnStatus::Running;
                            conversation.transcript.push(card);
                        }
                        conversation.status = Some(turn.status);
                        if turn.status == TurnStatus::Running {
                            conversation.running = Some(turn.key);
                        } else {
                            conversation.finished = Some(turn.key);
                        }
                    }
                }
                self.select(key);
                if send && !defer_send {
                    self.send();
                }
            }
            _ => unreachable!("session handler received another event"),
        }
    }

    pub(super) fn handle_session_models(&mut self, event: Event) {
        match event {
            Event::SessionModels {
                session,
                models,
                current_model,
                current_effort,
            } => {
                let is_selected_session = self.selected.as_deref() == Some(session.as_str());
                let update_catalog = is_selected_session || self.catalog.models.is_empty();
                if update_catalog {
                    self.catalog.models = models.clone();
                }
                let mut apply_model = None;
                let mut apply_effort = None;
                let mut trigger_deferred_send = false;
                let mut effective_model = current_model.clone();
                let mut effective_effort = current_effort.clone();
                if let Some(conv) = self.conversations.get_mut(&session) {
                    conv.model = current_model;
                    conv.effort = current_effort;

                    if let Some(target_model) = conv.pending_restore.model.take() {
                        if models.iter().any(|model| model.id == target_model) {
                            if conv.model.as_deref() != Some(target_model.as_str()) {
                                conv.model = Some(target_model.clone());
                                conv.pending_restore.awaiting_model = Some(target_model.clone());
                                apply_model = Some(target_model);
                            }
                        } else if models.is_empty() {
                            conv.pending_restore.model = Some(target_model);
                        } else {
                            conv.pending_restore.effort = None;
                        }
                    }

                    let waiting_for_model = if let Some(expected) =
                        conv.pending_restore.awaiting_model.clone()
                    {
                        if apply_model.is_none() && conv.model.as_deref() == Some(expected.as_str())
                        {
                            conv.pending_restore.awaiting_model = None;
                            conv.pending_restore.model_request = None;
                            false
                        } else {
                            conv.model = Some(expected);
                            if let Some(target_effort) = conv.pending_restore.effort.clone() {
                                conv.effort = Some(target_effort);
                            }
                            true
                        }
                    } else {
                        false
                    };

                    if apply_model.is_none()
                        && !waiting_for_model
                        && let Some(target_effort) = conv.pending_restore.effort.take()
                    {
                        let active_model = models
                            .iter()
                            .find(|model| Some(model.id.as_str()) == conv.model.as_deref());
                        if let Some(model) = active_model {
                            if model.efforts.iter().any(|effort| effort == &target_effort)
                                && conv.effort.as_deref() != Some(target_effort.as_str())
                            {
                                conv.effort = Some(target_effort.clone());
                                conv.pending_restore.awaiting_effort = Some(target_effort.clone());
                                apply_effort = Some(target_effort);
                            }
                        } else if models.is_empty() {
                            conv.pending_restore.effort = Some(target_effort);
                        }
                    }

                    if apply_effort.is_none()
                        && !waiting_for_model
                        && let Some(expected) = conv.pending_restore.awaiting_effort.clone()
                    {
                        if conv.effort.as_deref() == Some(expected.as_str()) {
                            conv.pending_restore.awaiting_effort = None;
                            conv.pending_restore.effort_request = None;
                        } else {
                            conv.effort = Some(expected);
                        }
                    }

                    effective_model.clone_from(&conv.model);
                    effective_effort.clone_from(&conv.effort);

                    if is_selected_session
                        && conv.pending_restore.send_after_restore
                        && !conv.pending_restore.has_pending_work()
                    {
                        conv.pending_restore.send_after_restore = false;
                        trigger_deferred_send = true;
                    }
                }
                if is_selected_session {
                    self.remember_active_preferences();
                } else if self.selected.is_none() && update_catalog {
                    self.default_model = effective_model;
                    self.default_effort = effective_effort;
                }
                if let Some(model) = apply_model {
                    if let Some(req_id) = self.submit(Command::SetModel {
                        session: session.clone(),
                        model,
                    }) {
                        if let Some(conv) = self.conversations.get_mut(&session) {
                            conv.pending_restore.model_request = Some(req_id);
                        }
                    } else if let Some(conv) = self.conversations.get_mut(&session) {
                        conv.pending_restore.awaiting_model = None;
                        conv.pending_restore.effort = None;
                        if is_selected_session
                            && conv.pending_restore.send_after_restore
                            && !conv.pending_restore.has_pending_work()
                        {
                            conv.pending_restore.send_after_restore = false;
                            trigger_deferred_send = true;
                        }
                    }
                }
                if let Some(effort) = apply_effort {
                    if let Some(req_id) = self.submit(Command::SetEffort {
                        session: session.clone(),
                        effort,
                    }) {
                        if let Some(conv) = self.conversations.get_mut(&session) {
                            conv.pending_restore.effort_request = Some(req_id);
                        }
                    } else if let Some(conv) = self.conversations.get_mut(&session) {
                        conv.pending_restore.awaiting_effort = None;
                    }
                }
                if trigger_deferred_send {
                    self.send();
                }
            }
            _ => unreachable!("session model handler received another event"),
        }
    }
}
