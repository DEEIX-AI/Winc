//! Agent event dispatch and session-specific event handlers.

mod connection;
mod session;

use super::*;

impl Panel {
    pub(super) fn ingest_event(&mut self, event: Event, smooth: bool) {
        match event {
            Event::Ready { login_required } => {
                self.connection = if login_required {
                    Connection::Login
                } else {
                    Connection::Ready
                };
                if login_required {
                    self.error = None;
                    self.opening = None;
                    self.catalog_reset_pending();
                } else {
                    if let Some(selected) = self.selected.clone() {
                        self.choose(selected);
                    } else {
                        self.new_conversation(false);
                    }
                    self.discover();
                    if self.backend == Backend::Codex {
                        self.rate_limits_request = self.submit(Command::RateLimits);
                        self.rate_limits_refresh = Some(Instant::now() + Duration::from_secs(60));
                    }
                }
            }
            Event::ImageInput(supported) => self.accepts_images = supported,
            Event::Capabilities(capabilities) => self.capabilities = capabilities,
            Event::SessionArchived(id) => self.session_archived(&id),
            Event::RateLimits(limits) => {
                self.rate_limits = limits;
                self.rate_limits_request = None;
            }
            Event::Disconnected(error) => {
                self.rate_limits.clear();
                self.account_tier = None;
                self.rate_limits_request = None;
                self.rate_limits_refresh = None;
                self.provider = None;
                self.connection = Connection::Unavailable;
                self.error = Some(failure(self.backend, error));
                self.opening = None;
                self.approvals.clear();
                self.elicitations.clear();
                for session in self.conversations.values_mut() {
                    session.flush_stream();
                    if let Some(sent) = session.send_request.as_ref().filter(|sent| sent.queued) {
                        session.queue.push_front(QueuedMessage {
                            text: sent.text.clone(),
                            attachments: sent.attachments.clone(),
                            images: sent.images.clone(),
                        });
                    }
                    session.loaded = false;
                    session.older_request = None;
                    session.compact_request = None;
                    if session.running.take().is_some() || session.send_request.take().is_some() {
                        session.status = Some(TurnStatus::Failed);
                    }
                    session.finish_timing();
                    session.send_request = None;
                    session.stop_request = None;
                }
            }
            event @ Event::RequestFailed(..) => self.handle_request_failed(event),
            event @ Event::SessionOpened(..) => self.handle_session_opened(event),
            Event::Older(id, session, history, next) => {
                if let Some(session) = self.conversations.get_mut(&session)
                    && session.older_request == Some(id)
                {
                    session.older_request = None;
                    let has_room = session.transcript.prepend(history);
                    session.older_cursor = next
                        .filter(|cursor| has_room && Some(cursor) != session.older_cursor.as_ref());
                }
            }
            Event::TurnStarted(request, turn) => {
                if let Some(request) = request {
                    self.acknowledge_submission(&turn.session, request, false);
                }
                if let Some(session) = self.conversations.get_mut(&turn.session) {
                    if session.finished.as_ref() == Some(&turn) {
                        return;
                    }
                    if session.change_turn.as_ref() != Some(&turn) {
                        session.change_turn = Some(turn.clone());
                        session.changes.clear();
                    }
                    if session.running.as_ref() != Some(&turn)
                        || !matches!(session.timing, Some(TurnTiming::Running(_)))
                    {
                        session.timing = Some(TurnTiming::Running(Instant::now()));
                    }
                    session.running = Some(turn);
                    session.status = Some(TurnStatus::Running);
                }
            }
            Event::TurnEnded(turn, status) => {
                if let Some(session) = self.conversations.get_mut(&turn.session)
                    && session
                        .running
                        .as_ref()
                        .is_none_or(|running| running == &turn)
                {
                    if session.running.as_ref() == Some(&turn) {
                        session.finish_timing();
                    }
                    let elapsed = match session.timing {
                        Some(TurnTiming::Finished(elapsed)) => Some(elapsed),
                        _ => None,
                    };
                    session.running = None;
                    let terminal = match status {
                        TurnStatus::Completed => "completed",
                        TurnStatus::Failed => "failed",
                        TurnStatus::Interrupted => "interrupted",
                        TurnStatus::Running => "",
                    };
                    for card in session
                        .transcript
                        .cards
                        .iter_mut()
                        .rev()
                        .take_while(|card| card.turn == turn)
                    {
                        if !card.turn_finished {
                            card.process_expanded = None;
                            card.turn_finished = true;
                            card.turn_elapsed = elapsed;
                        }
                        if !card.done {
                            card.done = true;
                            card.item.status = terminal.into();
                        }
                    }
                    session.stop_request = None;
                    session.status = Some(status);
                    session.finished = Some(turn.clone());
                    session.transcript.flush_stream_matching(
                        |entry| entry.turn == turn && entry.kind == DeltaKind::Commentary,
                        session.finished.as_ref(),
                    );
                }
            }
            Event::Item(turn, mut item, done) => {
                if item.kind == ItemKind::User {
                    self.seed_title(&turn.session, &item.text);
                }
                if item.kind == ItemKind::Compaction
                    && done
                    && let Some(session) = self.conversations.get_mut(&turn.session)
                {
                    session.compact_request = None;
                }
                let files = self
                    .root
                    .as_deref()
                    .filter(|_| {
                        done && item.kind == ItemKind::FileChange && item.status == "completed"
                    })
                    .map(|root| editor::reported_changes(root, &item))
                    .unwrap_or_default();
                let smooth_session =
                    smooth && self.selected.as_deref() == Some(turn.session.as_str());
                if let Some(session) = self.conversations.get_mut(&turn.session) {
                    let buffered = session.transcript.reconcile_buffered_item(&turn, &mut item);
                    let turn_finished = session.finished.as_ref() == Some(&turn);
                    let first_completion = session
                        .transcript
                        .indices
                        .get(&(turn.clone(), item.id.clone()))
                        .and_then(|ordinal| {
                            session
                                .transcript
                                .cards
                                .get(ordinal - session.transcript.first)
                        })
                        .is_none_or(|card| !card.done);
                    if first_completion
                        && session
                            .change_turn
                            .as_ref()
                            .is_none_or(|active| active == &turn)
                    {
                        for (file, stat) in files {
                            session.note_change(&turn, file, true, stat);
                        }
                    }
                    session
                        .transcript
                        .update(turn, item.id.clone(), item.kind, |card| {
                            let mut item = item;
                            if item.output.is_empty() {
                                item.output = std::mem::take(&mut card.item.output);
                            }
                            let text_changed = !item.text.is_empty() && card.item.text != item.text;
                            if item.text.is_empty() {
                                item.text = std::mem::take(&mut card.item.text);
                            }
                            if item.files.is_empty() {
                                item.files = std::mem::take(&mut card.item.files);
                            }
                            card.dirty |= card.item.kind != item.kind
                                || text_changed
                                || card.expanded && card.item.output != item.output;
                            card.item = item;
                            card.done |= done;
                            card.turn_finished |= turn_finished;
                        });
                    if smooth_session && !buffered {
                        session.transcript.arm_smooth_follow();
                    }
                }
            }
            Event::Delta(turn, id, kind, text) => {
                let smooth_session =
                    smooth && self.selected.as_deref() == Some(turn.session.as_str());
                if let Some(session) = self.conversations.get_mut(&turn.session) {
                    let bufferable = matches!(
                        kind,
                        DeltaKind::Message | DeltaKind::Commentary | DeltaKind::Plan
                    );
                    if smooth_session && bufferable && session.transcript.anchor.is_none() {
                        session.transcript.enqueue_delta(turn, id, kind, text);
                        session.transcript.arm_smooth_follow();
                    } else {
                        let is_finished = session.finished.as_ref() == Some(&turn);
                        session
                            .transcript
                            .apply_delta(turn, id, kind, &text, is_finished);
                        if smooth_session {
                            session.transcript.arm_smooth_follow();
                        }
                    }
                }
            }
            Event::Files(turn, id, files, patch) => {
                if let Some(session) = self.conversations.get_mut(&turn.session) {
                    session
                        .transcript
                        .update(turn, id, ItemKind::FileChange, |card| {
                            card.item.files = files;
                            card.item.output = patch;
                            card.dirty |= card.expanded;
                        });
                }
            }
            Event::Approval(approval) => {
                if let Some(known) = self
                    .approvals
                    .iter_mut()
                    .find(|known| known.id == approval.id)
                {
                    *known = approval;
                    return;
                }
                if self.selected.as_ref() == Some(&approval.turn.session) {
                    self.show_tab(Tab::Chat);
                }
                if self.approvals.is_empty() {
                    self.scroll = 0.0;
                }
                self.approvals.push(approval);
            }
            Event::ApprovalResolved(id) => self.approvals.retain(|approval| approval.id != id),
            Event::ApprovalExpired(id) => {
                if self.approval().is_some_and(|approval| approval.id == id) {
                    self.error = Some(t!("agent-approval-expired").into());
                }
                self.approvals.retain(|approval| approval.id != id);
            }
            Event::SessionTitle(id, title) => self.title_received(&id, title),
            Event::Steered(id, session) => self.acknowledge_submission(&session, id, true),
            Event::Tokens(turn, total, last, window) => {
                if let Some(session) = self.conversations.get_mut(&turn.session) {
                    session.tokens = (total, last, window);
                }
            }
            Event::History(id, sessions, next) => self.history_received(id, sessions, next),
            Event::Models(id, models, next) => self.models_received(id, models, next),
            Event::Skills(id, skills) => self.skills_received(id, skills),
            Event::AccountTier(tier) => self.account_tier = tier,
            Event::SessionCost(session, amount, currency) => {
                if let Some(conv) = self.conversations.get_mut(&session) {
                    conv.cost = Some((amount, currency));
                }
            }
            Event::SessionModes(session, modes, current) => {
                let mut apply_mode = None;
                let mut trigger_deferred_send = false;
                let is_selected = self.selected.as_deref() == Some(session.as_str());
                if let Some(conv) = self.conversations.get_mut(&session) {
                    conv.modes = modes;
                    conv.mode = current;
                    if let Some(target) = conv.pending_restore.mode.take() {
                        if conv.modes.iter().any(|mode| mode.id == target) {
                            if conv.mode.as_deref() != Some(target.as_str()) {
                                conv.mode = Some(target.clone());
                                conv.pending_restore.awaiting_mode = Some(target.clone());
                                apply_mode = Some(target);
                            }
                        } else if conv.modes.is_empty() {
                            conv.pending_restore.mode = Some(target);
                        }
                    }
                    if apply_mode.is_none()
                        && let Some(expected) = conv.pending_restore.awaiting_mode.clone()
                    {
                        if conv.mode.as_deref() == Some(expected.as_str()) {
                            conv.pending_restore.awaiting_mode = None;
                            conv.pending_restore.mode_request = None;
                        } else {
                            conv.mode = Some(expected);
                        }
                    }
                    if is_selected
                        && conv.pending_restore.send_after_restore
                        && !conv.pending_restore.has_pending_work()
                    {
                        conv.pending_restore.send_after_restore = false;
                        trigger_deferred_send = true;
                    }
                }
                if is_selected {
                    self.remember_active_preferences();
                }
                if let Some(mode) = apply_mode {
                    if let Some(req_id) = self.submit(Command::SetMode {
                        session: session.clone(),
                        mode,
                    }) {
                        if let Some(conv) = self.conversations.get_mut(&session) {
                            conv.pending_restore.mode_request = Some(req_id);
                        }
                    } else if let Some(conv) = self.conversations.get_mut(&session) {
                        conv.pending_restore.awaiting_mode = None;
                    }
                }
                if trigger_deferred_send {
                    self.send();
                }
            }
            Event::SessionCommands(session, commands) => {
                if let Some(conv) = self.conversations.get_mut(&session) {
                    conv.commands = commands;
                }
            }
            event @ Event::SessionModels { .. } => self.handle_session_models(event),
            Event::Elicitation(elicit) => {
                if let Some(known) = self
                    .elicitations
                    .iter_mut()
                    .find(|known| known.request.id == elicit.id)
                {
                    *known = ElicitationDraft::new(elicit);
                    return;
                }
                if self.selected.as_ref() == Some(&elicit.session) {
                    self.show_tab(Tab::Chat);
                }
                if self.elicitations.is_empty() {
                    self.scroll = 0.0;
                }
                self.elicitations.push(ElicitationDraft::new(elicit));
            }
            Event::ElicitationResolved(id) => {
                self.elicitations.retain(|draft| draft.request.id != id);
            }
            Event::ElicitationExpired(id) => {
                if self
                    .elicitation()
                    .is_some_and(|draft| draft.request.id == id)
                {
                    self.error = Some(t!("agent-question-expired").into());
                }
                self.elicitations.retain(|draft| draft.request.id != id);
            }
            Event::Acknowledged(id) => {
                for session in self.conversations.values_mut() {
                    if session.pending_restore.mode_request == Some(id) {
                        session.pending_restore.mode_request = None;
                    }
                    if session.pending_restore.model_request == Some(id) {
                        session.pending_restore.model_request = None;
                    }
                    if session.compact_request == Some(id) {
                        session.compact_request = None;
                    }
                    if session.pending_restore.effort_request == Some(id) {
                        session.pending_restore.effort_request = None;
                    }
                }
            }
        }
    }
}
