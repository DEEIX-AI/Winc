//! Window-owned state and event handling for the native Codex panel.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

mod actions;
mod attachments;
mod composer;
mod editor;
mod events;
mod management;
mod revert;
mod scrollbar;
mod sessions;
mod stream;
pub(crate) use editor::Link;
pub(crate) use revert::TurnCheckpoint;
use sessions::Catalog;
pub(crate) use sessions::Tab;

use winc_agent::{
    AgentProvider, Approval, ApprovalDecision, Backend, Command, DeltaKind, Elicitation,
    ElicitationFieldKind, ElicitationResponse, ElicitationValue, Event, Failure, Item, ItemKind,
    LineChanges, ModeOption, PermissionMode, Session, SlashCommand, SubmitError, TurnKey,
    TurnStatus,
};
use winc_i18n::t;

use super::*;

const MIN_WIDTH: f32 = 240.0;
const MAX_CARDS: usize = 10_000;
const MAX_TRANSCRIPT_BYTES: usize = 8 * 1024 * 1024;
const ESTIMATED_HEIGHT: f32 = 52.0;
const MAX_BODY: usize = winc_agent::MAX_PROMPT;
const MAX_OUTPUT: usize = 24 * 1024;

pub(crate) const PROCESS_ROW: f32 = 28.0;
const PROCESS_COLLAPSE: Duration = Duration::from_millis(300);

mod panel;
mod panes;
mod transcript;

pub(crate) use panel::*;
pub(crate) use transcript::*;

impl App {
    pub(crate) fn agent_enabled(&self) -> bool {
        self.config.agent_enabled.unwrap_or(true)
    }

    /// 当前选中的 Agent 名称；面板尚未创建时使用默认 Agent。
    pub(crate) fn agent_name(&self) -> &'static str {
        self.agent
            .as_deref()
            .map_or_else(|| Backend::default().name(), |panel| panel.backend.name())
    }

    pub(crate) fn agent_writers(&self) -> Option<(&Path, usize)> {
        let panel = self.agent.as_ref()?;
        let root = panel.root.as_deref()?;
        Some((root, panel.writer_count()))
    }

    pub(crate) fn set_agent_parallel(&mut self, parallel: bool) {
        if let Some(panel) = &mut self.agent
            && panel.workspace_parallel != parallel
        {
            panel.workspace_parallel = parallel;
            if panel.shown {
                self.request_redraw();
            }
        }
    }

    pub(super) fn close_agent(&mut self) {
        self.agent.take();
        if self.focus == Focus::Agent {
            self.focus = Focus::Editor;
            self.ime.field_preedit.clear();
        }
    }

    pub(super) fn toggle_agent(&mut self) {
        if !self.agent_enabled() {
            self.flash(t!("agent-disabled"));
            return;
        }
        if let Some(panel) = &mut self.agent
            && panel.shown
        {
            panel.shown = false;
            panel.permissions_open = false;
            panel.worktree_open = false;
            panel.hide_scrollbar();
            panel.flush_all_streams();
            panel.hits.clear();
            if self.focus == Focus::Agent {
                self.focus = Focus::Editor;
                self.ime.field_preedit.clear();
            }
            if panel.any_active() {
                self.flash(t!("agent-continues"));
            } else if panel.backend == Backend::Codex {
                panel.provider = None;
            }
        } else {
            let panel = self.agent.get_or_insert_with(|| Box::new(Panel::new()));
            panel.shown = true;
            panel.permissions = self.state.agent_permissions;
            panel.apply_saved_preferences(&self.state);
            if panel.provider.is_none() {
                self.connect_agent();
            }
            self.focus = Focus::Agent;
            self.reset_blink();
        }
        self.relayout();
        self.request_redraw();
    }

    fn connect_agent(&mut self) {
        self.persist_agent_preferences();
        let workspace_root = self
            .editor
            .workspace
            .as_ref()
            .map(|workspace| workspace.root.clone());
        let standalone = workspace_root.is_none();
        let executable = self.config.agent_executable.as_deref().map(PathBuf::from);
        let known_git_root = self.git.root.clone();
        let known_worktrees = self.git.worktrees.clone();
        let mut refresh_repo = None;
        let Some(panel) = &mut self.agent else { return };
        let standalone_dir = match panel.backend {
            Backend::Codex => "codex-chat",
            Backend::Claude => "claude-chat",
            Backend::Antigravity => "antigravity-chat",
        };
        panel.permissions_open = false;
        panel.worktree_open = false;
        panel.provider = None;
        panel.accepts_images = panel.backend == Backend::Codex;
        panel.capabilities = winc_agent::Capabilities::default();
        panel.connection = Connection::Unavailable;
        if let Some(ws_root) = &workspace_root {
            if winc_backend::is_remote(ws_root) {
                panel.root = None;
                panel.workspace_root = None;
                panel.git_repo = None;
                panel.selected_worktree = None;
                panel.worktrees.clear();
                panel.error = Some(t!("agent-remote").into());
                return;
            }
            if panel.workspace_root.as_ref() != Some(ws_root) {
                panel.selected_worktree = None;
                panel.worktrees.clear();
                panel.worktree_creating = false;
            }
            let git_repo = winc_editor::git::find_root(ws_root);
            if panel.git_repo != git_repo {
                panel.worktrees.clear();
                if let Some(repo) = &git_repo
                    && known_git_root.as_ref() == Some(repo)
                    && !known_worktrees.is_empty()
                {
                    panel.worktrees = known_worktrees;
                }
            }
            panel.workspace_root = Some(ws_root.clone());
            panel.git_repo = git_repo.clone();
            refresh_repo = git_repo;
        } else {
            panel.workspace_root = None;
            panel.git_repo = None;
            panel.selected_worktree = None;
            panel.worktrees.clear();
            panel.worktree_creating = false;
        }
        let target_root = workspace_root
            .as_ref()
            .map(|ws_root| {
                panel
                    .selected_worktree
                    .clone()
                    .unwrap_or_else(|| ws_root.clone())
            })
            .or_else(|| winc_config::config_path().map(|path| path.with_file_name(standalone_dir)));
        let Some(root) = target_root else {
            panel.root = None;
            panel.error = Some(t!("agent-no-workspace").into());
            return;
        };
        if panel.root.as_ref() != Some(&root) || panel.standalone != standalone {
            panel.catalog = Catalog::default();
            panel.conversations.clear();
            panel.selected = None;
            panel.attachments.clear();
            panel.images.clear();
            panel.history_ui = management::HistoryState::default();
            panel.default_model = None;
            panel.default_effort = None;
        }
        panel.apply_saved_preferences(&self.state);
        panel.standalone = standalone;
        panel.root = Some(root.clone());
        panel.error = None;
        if let Some(proxy) = self.link.proxy.clone() {
            let wake = move || {
                let _ = proxy.send_event(UserEvent::Agent);
            };
            let connection = panel.backend.connect(root, standalone, executable, wake);
            match connection {
                Ok(provider) => {
                    panel.provider = Some(provider);
                    panel.connection = Connection::Connecting;
                    panel.error = None;
                    for session in panel.conversations.values_mut() {
                        session.loaded = false;
                        session.older_request = None;
                    }
                    panel.catalog = Catalog::default();
                }
                Err(_) => panel.error = Some(failure(panel.backend, Failure::Start)),
            }
        }
        if refresh_repo.is_some() {
            self.refresh_agent_worktrees();
        }
    }

    pub(super) fn agent_timer_tick(&mut self, now: Instant) -> Option<Instant> {
        let first = self.agent_pane_timer_tick(now);
        let second = if self.agent_peer.is_some() {
            self.swap_agent_panes();
            let wake = self.agent_pane_timer_tick(now);
            self.swap_agent_panes();
            wake
        } else {
            None
        };
        first.into_iter().chain(second).min()
    }

    fn agent_pane_timer_tick(&mut self, now: Instant) -> Option<Instant> {
        let animations_on = self.animations_on();
        let (scrollbar_wake, scrollbar_redraw) = {
            let panel = self.agent.as_mut()?;
            if panel.shown {
                panel.scrollbar.tick(now, animations_on)
            } else {
                panel.scrollbar.hide();
                (None, false)
            }
        };
        if scrollbar_redraw {
            self.request_redraw();
        }
        let panel = self.agent.as_mut()?;
        let quota_wake = if panel.shown
            && panel.connection == Connection::Ready
            && panel.backend == Backend::Codex
        {
            let due = panel.rate_limits_refresh.unwrap_or(now);
            if now >= due {
                if panel.rate_limits_request.is_none() {
                    panel.rate_limits_request = panel.submit(Command::RateLimits);
                }
                panel.rate_limits_refresh = Some(now + Duration::from_secs(60));
            }
            panel.rate_limits_refresh
        } else {
            None
        };
        let process_animating = panel.tab == Tab::Chat
            && panel.approval().is_none()
            && panel
                .current()
                .is_some_and(|session| session.transcript.process_animating);
        let base_wake = quota_wake.into_iter().chain(scrollbar_wake).min();
        if !panel.shown || !(panel.busy() || process_animating || panel.worktree_creating) {
            panel.timer_wake = None;
            return base_wake;
        }
        if let Some(wake) = panel.timer_wake
            && now < wake
        {
            return Some(base_wake.map_or(wake, |base| base.min(wake)));
        }
        let next = now + Duration::from_millis(if process_animating { 16 } else { 33 });
        let redraw = panel.timer_wake.is_some();
        panel.timer_wake = Some(next);
        if redraw {
            self.request_redraw();
        }
        Some(base_wake.map_or(next, |base| base.min(next)))
    }

    pub(super) fn advance_agent_stream(&mut self, now: Instant) {
        let smooth = self.animations_on();
        let advance = |panel: &mut Panel| {
            if !panel.shown || panel.tab != Tab::Chat || !smooth {
                panel.flush_all_streams();
                return;
            }
            let selected = panel.selected.as_deref().map(str::to_owned);
            let mut ready_to_dequeue = Vec::new();
            for (id, session) in &mut panel.conversations {
                let had_pending = session.transcript.has_stream_pending();
                if selected.as_deref() == Some(id.as_str()) {
                    session.advance_stream(now);
                } else {
                    session.flush_stream();
                }
                if had_pending
                    && !session.transcript.has_stream_pending()
                    && !session.queue.is_empty()
                    && session.editing.is_none()
                    && session.running.is_none()
                    && session.status == Some(TurnStatus::Completed)
                {
                    ready_to_dequeue.push(id.clone());
                }
            }
            for id in ready_to_dequeue {
                panel.send_queued(&id, 0, false);
            }
        };
        if let Some(panel) = &mut self.agent {
            advance(panel);
        }
        if self.agent_split
            && let Some(peer) = &mut self.agent_peer
        {
            advance(peer);
        }
    }

    pub(super) fn agent_animating(&self) -> bool {
        if !self.animations_on() {
            return false;
        }
        let now = Instant::now();
        let active = |panel: &Panel| {
            panel.shown
                && (panel.scrollbar_animating(now)
                    || (panel.tab == Tab::Chat
                        && panel.approval().is_none()
                        && panel.elicitation().is_none()
                        && panel.current().is_some_and(|session| {
                            session.transcript.has_stream_pending()
                                || session.transcript.follow_animating
                                || session.transcript.process_animating
                        })))
        };
        self.agent.as_deref().is_some_and(active)
            || (self.agent_split && self.agent_peer.as_deref().is_some_and(active))
    }

    pub(super) fn poll_agent(&mut self) {
        let focused = self.window.focused && self.focus == Focus::Agent && !self.settings.open;
        self.poll_agent_pane(focused);
        if self.agent_peer.is_some() {
            self.swap_agent_panes();
            self.poll_agent_pane(false);
            self.swap_agent_panes();
        }
    }

    fn poll_agent_pane(&mut self, focused: bool) {
        let animations_on = self.animations_on();
        let Some(panel) = &mut self.agent else { return };
        let Some(events) = panel.provider.as_mut().map(|provider| provider.drain()) else {
            return;
        };
        let smooth = animations_on
            && panel.shown
            && panel.tab == Tab::Chat
            && panel.approval().is_none()
            && panel.elicitation().is_none();
        let mut hidden_approval = false;
        let mut touched = Vec::new();
        let mut notices = Vec::new();
        let mut checkpoints = Vec::new();
        for event in events {
            notices.extend(panel.completion_notice(&event, focused));
            hidden_approval |=
                !panel.shown && matches!(event, Event::Approval(_) | Event::Elicitation(_));
            if let Event::TurnStarted(_, turn) = &event
                && !panel.standalone
                && let Some(root) = panel.root.as_ref()
                && !winc_backend::is_remote(root)
                && panel
                    .conversations
                    .get(&turn.session)
                    .is_some_and(|session| !session.turn_checkpoints.contains_key(turn))
            {
                checkpoints.push((root.clone(), turn.clone()));
            }
            if let Event::Item(_, item, true) = &event
                && item.kind == ItemKind::FileChange
            {
                touched.extend(editor::reported_files(panel.root.as_deref(), &item.files));
            }
            panel.ingest_event(event, smooth);
        }
        if !notices.is_empty() {
            let title = t!("agent-notification-completed").to_owned();
            let _ = std::thread::Builder::new()
                .name("agent-notifications".into())
                .spawn(move || {
                    for body in notices {
                        let _ = notify_rust::Notification::new()
                            .appname("Winc")
                            .summary(&title)
                            .body(&body)
                            .show();
                    }
                });
        }
        let queued_sessions: Vec<_> = panel
            .conversations
            .iter()
            .filter(|(_, session)| {
                !session.queue.is_empty()
                    && session.editing.is_none()
                    && session.running.is_none()
                    && !session.transcript.has_stream_pending()
                    && session.status == Some(TurnStatus::Completed)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in queued_sessions {
            panel.send_queued(&id, 0, false);
        }
        panel.limit_transcripts();
        let shown = panel.shown;
        if !shown && !panel.any_active() && panel.backend == Backend::Codex {
            panel.provider = None;
        }
        self.persist_agent_preferences();
        if !touched.is_empty() {
            self.sync_documents(|path| touched.iter().any(|changed| changed == path));
        }
        for (root, turn) in checkpoints {
            self.capture_agent_checkpoint(root, turn);
        }
        if shown {
            self.request_redraw();
        } else if hidden_approval {
            self.flash(t!("agent-hidden-approval"));
        }
    }

    pub(super) fn paste_agent_image(&mut self) -> bool {
        let Some(panel) = &mut self.agent else {
            return false;
        };
        if panel.history_field_focused() || panel.elicitation_field_focused() {
            return false;
        }
        let Some(png) = self.clipboard.png() else {
            return false;
        };
        panel.push_image_bytes(png);
        true
    }

    pub(super) fn agent_send(&mut self) {
        if !self.ime.field_preedit.is_empty() || !self.agent_project_matches() {
            return;
        }
        if self
            .agent
            .as_mut()
            .is_some_and(|panel| panel.confirm_workspace_prompt())
        {
            self.persist_agent_preferences();
            self.request_redraw();
            return;
        }
        if self.try_dispatch_agent_slash() {
            self.request_redraw();
            return;
        }
        let prompt_opened;
        if let Some(panel) = &mut self.agent {
            if panel.can_stop() || panel.editing_queue() {
                panel.enqueue();
            } else {
                panel.send();
            }
            prompt_opened = panel.workspace_prompt_open();
            self.persist_agent_preferences();
            self.request_redraw();
        } else {
            prompt_opened = false;
        }
        if prompt_opened {
            self.refresh_agent_worktrees();
        }
    }

    fn try_dispatch_agent_slash(&mut self) -> bool {
        let Some(panel) = self.agent.as_ref() else {
            return false;
        };
        if panel.editing_queue() || !panel.attachments.is_empty() || !panel.images.is_empty() {
            return false;
        }
        let trimmed = panel.field.text().trim();
        if !trimmed.starts_with('/') {
            return false;
        }
        let (head, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((head, rest)) => (head, rest.trim()),
            None => (trimmed, ""),
        };
        let command = head.to_ascii_lowercase();
        let ready = panel.connection == Connection::Ready;
        match command.as_str() {
            "/new" if rest.is_empty() && ready && panel.opening.is_none() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.new_conversation(false);
                true
            }
            "/resume" if rest.is_empty() && ready => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.show_tab(Tab::History);
                true
            }
            "/diff" if rest.is_empty() && panel.current().is_some() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.show_tab(Tab::Changes);
                true
            }
            "/model" if rest.is_empty() && !panel.models().is_empty() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.show_tab(Tab::Models);
                true
            }
            "/compact" if rest.is_empty() && panel.can_compact() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                if panel.compact_session() {
                    self.flash(t!("agent-compact-started"));
                }
                true
            }
            "/fork" if rest.is_empty() && panel.can_fork() && panel.selected.is_some() => {
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.fork_current_session();
                true
            }
            "/plan" if panel.has_plan_control() => {
                if rest.is_empty() {
                    let panel = self.agent.as_mut().expect("active agent");
                    panel.field.set_text("");
                    panel.completion = composer::Completion::default();
                    if panel.toggle_plan_mode() {
                        let label = if panel.plan_mode() {
                            t!("agent-plan-mode-on")
                        } else {
                            t!("agent-plan-mode-off")
                        };
                        self.flash(label);
                    }
                    true
                } else {
                    let rest = rest.to_owned();
                    let panel = self.agent.as_mut().expect("active agent");
                    panel.set_plan_mode(true);
                    panel.field.set_text(&rest);
                    panel.field.set_caret(rest.len(), false);
                    panel.completion = composer::Completion::default();
                    false
                }
            }
            "/review" if panel.can_review() => {
                let branches = self.agent_review_branches(panel);
                let target = if rest.is_empty() {
                    winc_agent::ReviewTarget::UncommittedChanges
                } else if let Some(branch) = rest
                    .strip_prefix("base ")
                    .or_else(|| rest.strip_prefix("--base "))
                    .map(str::trim)
                    .filter(|b| !b.is_empty())
                {
                    winc_agent::ReviewTarget::BaseBranch(branch.to_owned())
                } else if branches.iter().any(|branch| branch == rest) {
                    winc_agent::ReviewTarget::BaseBranch(rest.to_owned())
                } else {
                    winc_agent::ReviewTarget::Custom(rest.to_owned())
                };
                let panel = self.agent.as_mut().expect("active agent");
                panel.field.set_text("");
                panel.completion = composer::Completion::default();
                panel.start_review(target);
                true
            }
            _ => false,
        }
    }

    fn agent_project_matches(&mut self) -> bool {
        let matches = self
            .agent
            .as_ref()
            .is_some_and(|panel| self.agent_matches_workspace(panel));
        if !matches {
            self.flash(t!("agent-project-changed"));
        }
        matches
    }

    pub(crate) fn agent_matches_workspace(&self, panel: &Panel) -> bool {
        match &self.editor.workspace {
            None => panel.standalone,
            Some(workspace) => {
                !panel.standalone
                    && panel.workspace_root.as_ref().or(panel.root.as_ref())
                        == Some(&workspace.root)
            }
        }
    }

    pub(crate) fn agent_rects(&self) -> PanelRects {
        self.agent
            .as_ref()
            .filter(|panel| panel.shown)
            .map_or(PanelRects::default(), |panel| panel.rects)
    }

    pub(super) fn agent_caption_controls(&self) -> impl Iterator<Item = Rect> + '_ {
        self.agent
            .iter()
            .chain(self.agent_peer.iter().filter(|_| self.agent_split))
            .filter(|panel| panel.shown && panel.rects.body.w > 0.0)
            .flat_map(|panel| {
                std::iter::once(panel.rects.divider).chain(panel.hits.iter().map(|(rect, _)| *rect))
            })
            .filter(|rect| rect.y < TOP_BAR_END)
    }

    pub(super) fn layout_agent(&mut self) {
        let available_width = self.agent_available_width();
        let git_full = self.git.panel.full && self.git_panel_shown();
        let Some(panel) = self.agent.as_mut().filter(|panel| panel.shown) else {
            return;
        };
        panel.rects = PanelRects::default();
        if git_full || !self.config.agent_enabled.unwrap_or(true) {
            return;
        }
        let layout = &mut self.layout;
        if panel.maximized {
            panel.rects.body = Rect::new(
                layout.editor.x,
                layout.top_bar.y,
                layout.editor.w,
                layout.editor.bottom() - layout.top_bar.y,
            );
            return;
        }
        let right = layout.editor.right();
        let max_width = (available_width * 0.8).floor();
        let preferred_width = if panel.width.is_finite() {
            panel.width
        } else {
            available_width * 0.5
        };
        let w = preferred_width.min(max_width).round();
        let left = right - w;
        let end = left - ISLAND_GAP;
        let top = layout.top_bar.y;
        let height = layout.editor.bottom() - top;
        panel.rects.body = Rect::new(left, top, w, height);
        let divider_top = layout.top_bar.y;
        panel.rects.divider = Rect::new(
            end,
            divider_top,
            ISLAND_GAP,
            layout.editor.bottom() - divider_top,
        );
        layout.editor.w = (end - layout.editor.x).max(0.0);
        layout.top_bar.w = (end - layout.top_bar.x).max(0.0);
        layout.tabs.w = layout.tabs.w.min((end - 8.0 - layout.tabs.x).max(0.0));
        layout.text.w = (end - layout.text.x).max(0.0);
        layout.search.w = layout.search.w.min((layout.editor.w - 48.0).max(0.0));
        if layout.search.h > 0.0 {
            layout.search.x = (end - layout.search.w - 18.0).max(layout.editor.x);
        }
        layout.picker.w = layout.picker.w.min((layout.editor.w - 48.0).max(0.0));
        if layout.picker.h > 0.0 {
            layout.picker.x = (layout.editor.x + (layout.editor.w - layout.picker.w) * 0.5).round();
        }
    }

    pub(in crate::app) fn agent_click(&mut self, x: f32, y: f32) -> bool {
        self.focus_agent_pane_at(x, y);
        let rects = self.agent_rects();
        if rects.divider.contains(x, y) {
            self.pointer.drag = Drag::AgentDivider {
                grab: x - rects.body.x,
            };
            return true;
        }
        if !rects.body.contains(x, y)
            || self.window_control_at(x, y).is_some()
            || self.resize_edge_at(x, y).is_some()
        {
            if let Some(panel) = &mut self.agent {
                let prompt_closed = panel.cancel_workspace_prompt();
                let overlay_closed = std::mem::take(&mut panel.permissions_open)
                    || std::mem::take(&mut panel.worktree_open);
                if prompt_closed || overlay_closed {
                    self.request_redraw();
                }
            }
            return false;
        }
        let Some(panel) = &mut self.agent else {
            return false;
        };
        if panel.workspace_prompt_open() {
            let hit = panel.hits.iter().find_map(|(rect, hit)| {
                if !rect.contains(x, y) {
                    return None;
                }
                match hit {
                    Hit::SelectWorktree(target) => Some(Hit::SelectWorktree(target.clone())),
                    Hit::CreateWorktree => Some(Hit::CreateWorktree),
                    Hit::WorkspacePromptConfirm => Some(Hit::WorkspacePromptConfirm),
                    Hit::WorkspacePromptCancel => Some(Hit::WorkspacePromptCancel),
                    _ => None,
                }
            });
            match hit {
                Some(Hit::SelectWorktree(target)) => self.choose_agent_worktree(target),
                Some(Hit::CreateWorktree) => self.create_agent_worktree(),
                Some(Hit::WorkspacePromptConfirm) => {
                    if panel.confirm_workspace_prompt() {
                        self.persist_agent_preferences();
                    }
                }
                Some(Hit::WorkspacePromptCancel) | None => {
                    panel.cancel_workspace_prompt();
                }
                _ => {}
            }
            self.request_redraw();
            return true;
        }
        if panel.permissions_open {
            panel.permissions_open = false;
            if let Some(hit) = panel.hits.iter().find_map(|(rect, hit)| match hit {
                Hit::SetPermissions(mode) if rect.contains(x, y) => {
                    Some(Hit::SetPermissions(*mode))
                }
                Hit::SetMode(mode) if rect.contains(x, y) => Some(Hit::SetMode(mode.clone())),
                _ => None,
            }) {
                match hit {
                    Hit::SetPermissions(mode) => {
                        panel.permissions = mode;
                        self.update_state(move |state| state.agent_permissions = mode);
                    }
                    Hit::SetMode(mode) => {
                        panel.choose_mode(mode);
                        self.persist_agent_preferences();
                    }
                    _ => {}
                }
            }
            self.request_redraw();
            return true;
        }
        if panel.worktree_open {
            panel.worktree_open = false;
            if let Some(hit) = panel.hits.iter().find_map(|(rect, hit)| match hit {
                Hit::SelectWorktree(target) if rect.contains(x, y) => {
                    Some(Hit::SelectWorktree(target.clone()))
                }
                Hit::CreateWorktree if rect.contains(x, y) => Some(Hit::CreateWorktree),
                _ => None,
            }) {
                match hit {
                    Hit::SelectWorktree(target) => self.choose_agent_worktree(target),
                    Hit::CreateWorktree => self.create_agent_worktree(),
                    _ => {}
                }
            }
            self.request_redraw();
            return true;
        }
        if panel.field.view.area.contains(x, y) {
            panel.clear_history_focus();
            if let Some(elicit) = panel.elicitation_mut() {
                elicit.focused_field = None;
            }
            panel.selection = None;
            self.focus = Focus::Agent;
            self.click_field(x, y);
        } else if let Some(hit) = panel
            .hits
            .iter()
            .find_map(|(rect, hit)| rect.contains(x, y).then(|| hit.clone()))
        {
            if !matches!(
                hit,
                Hit::HistorySearchFocus | Hit::HistoryRenameFocus | Hit::StartRenameSession(_)
            ) {
                panel.clear_history_focus();
            }
            match hit {
                Hit::New => {
                    if self.agent_project_matches() {
                        self.agent
                            .as_mut()
                            .expect("panel in hit area")
                            .new_conversation(false);
                    }
                }
                Hit::Close => self.toggle_agent(),
                Hit::Split => self.toggle_agent_split(),
                Hit::Maximize => {
                    panel.maximized = !panel.maximized;
                    self.relayout();
                    self.request_redraw();
                }
                Hit::Send => self.agent_send(),
                Hit::QueueDelete(index) => {
                    if let Some(session) = panel.current_mut() {
                        session.queue.remove(index);
                    }
                }
                Hit::QueueSend(index) => {
                    if let Some(id) = panel.selected.clone() {
                        panel.send_queued(&id, index, true);
                    }
                }
                Hit::QueueEdit(index) => {
                    if !panel.editing_queue() {
                        let previous = panel.draft_message();
                        if let Some(session) = panel.current_mut()
                            && let Some(draft) = session.queue.remove(index)
                        {
                            session.editing = Some((index, previous));
                            panel.put_draft(draft);
                            self.focus = Focus::Agent;
                        }
                    }
                }
                Hit::Complete(index) => self.agent_complete(index),
                Hit::Stop => panel.stop(),
                Hit::Retry => {
                    if panel.connection != Connection::Connecting && !panel.any_active() {
                        self.connect_agent();
                    }
                }
                Hit::CopyMessage(index) => {
                    if let Some(chat) = panel.transcript()
                        && let Some(local) = index.checked_sub(chat.first)
                        && let Some(card) = chat.cards.get(local)
                    {
                        let text = chat.full_card_text(card);
                        self.set_clipboard(text, false);
                    }
                }
                Hit::CopyCode(text) => self.set_clipboard(text.to_string(), false),
                Hit::Follow => {
                    if let Some(session) = panel.current_mut() {
                        session.flush_stream();
                        session.transcript.follow();
                    }
                }
                Hit::CopyApproval => {
                    if let Some(approval) = panel.approval() {
                        let text = approval.details.clone();
                        self.set_clipboard(text, false);
                    }
                }
                Hit::Expand(index) => {
                    if let Some(card) = panel.transcript().and_then(|chat| chat.card_mut(index)) {
                        card.expanded = !card.expanded;
                    }
                }
                Hit::ToggleProcess(index) => {
                    panel.selection = None;
                    if let Some(card) = panel.transcript().and_then(|chat| chat.card_mut(index))
                        && let Some(summary) = card.process_summary
                    {
                        card.process_expanded = Some(!summary.expanded);
                    }
                }
                Hit::ScrollTable(card, section, table, pixels) => {
                    if let Some(layout) = panel
                        .transcript()
                        .and_then(|chat| chat.card_mut(card))
                        .and_then(|card| card.layout.as_mut())
                    {
                        layout.scroll_table(section, table, pixels);
                    }
                }
                Hit::Detach(index) => panel.remove_attachment(index),
                Hit::RemoveImage(index) => panel.remove_image(index),
                Hit::StartReview(target) => {
                    panel.start_review(target);
                }
                Hit::Compact => {
                    if panel.compact_session() {
                        self.flash(t!("agent-compact-started"));
                    }
                }
                Hit::RevertAll => self.agent_revert_all(),
                Hit::RevertFile(path) => {
                    let turn = panel.current().and_then(|s| s.change_turn.clone());
                    self.agent_revert_files(vec![path], turn);
                }
                Hit::HistorySearchFocus => {
                    panel.focus_history_filter();
                    self.focus = Focus::Agent;
                    self.click_field(x, y);
                }
                Hit::HistorySearchClear => {
                    panel.clear_history_filter();
                    self.focus = Focus::Agent;
                }
                Hit::HistoryRenameFocus => {
                    self.focus = Focus::Agent;
                    self.click_field(x, y);
                }
                Hit::StartRenameSession(id) => {
                    panel.start_rename_session(id);
                    self.focus = Focus::Agent;
                }
                Hit::ArchiveSession(id) => {
                    if panel.pending(&id) {
                        self.flash(t!("agent-archive-busy"));
                    } else {
                        panel.archive_session(id);
                    }
                }
                Hit::ForkSession(id) => {
                    panel.fork_session(id);
                }
                Hit::TogglePermissions => {
                    panel.worktree_open = false;
                    panel.permissions_open = true;
                    self.focus = Focus::Agent;
                }
                Hit::SetPermissions(_) | Hit::SetMode(_) => {}
                Hit::ToggleWorktrees => {
                    panel.permissions_open = false;
                    panel.worktree_open = true;
                    self.focus = Focus::Agent;
                    self.refresh_agent_worktrees();
                }
                Hit::SelectWorktree(target) => self.choose_agent_worktree(target),
                Hit::CreateWorktree => self.create_agent_worktree(),
                Hit::ElicitSelect(field, value) => {
                    if let Some(elicit) = panel.elicitation_mut() {
                        elicit.select_single(field, value);
                    }
                }
                Hit::ElicitToggle(field, value) => {
                    if let Some(elicit) = panel.elicitation_mut() {
                        elicit.toggle_multi(field, value);
                    }
                }
                Hit::ElicitBool(field) => {
                    if let Some(elicit) = panel.elicitation_mut() {
                        elicit.toggle_bool(field);
                    }
                }
                Hit::ElicitFocusField(field) => {
                    if let Some(elicit) = panel.elicitation_mut()
                        && field < elicit.texts.len()
                    {
                        elicit.focused_field = Some(field);
                        self.focus = Focus::Agent;
                        self.click_field(x, y);
                    }
                }
                Hit::ElicitSubmit => panel.submit_elicitation(),
                Hit::ElicitDecline => panel.respond_elicitation(ElicitationResponse::Decline),
                Hit::ElicitCancel => panel.respond_elicitation(ElicitationResponse::Cancel),
                Hit::ChooseBackend(backend) => self.choose_agent_backend(backend),
                Hit::Show(tab) => panel.show_tab(if panel.tab == tab { Tab::Chat } else { tab }),
                Hit::ChooseSession(id) => panel.choose(id),
                Hit::ChooseModel(id) => panel.choose_model(id),
                Hit::ChooseEffort(effort) => panel.choose_effort(effort),
                Hit::More => panel.next_page(),
                Hit::Older => panel.load_older(),
                Hit::WorkspacePromptConfirm | Hit::WorkspacePromptCancel => {}
                Hit::SwitchProject => {
                    if !panel.any_active() {
                        self.connect_agent();
                    }
                }
                Hit::Open(link, diff) => self.agent_open_link(link, diff),
                Hit::OpenUrl(url) => self.agent_open_url(url),
                Hit::Decide(approval, decision) => {
                    panel.submit(Command::Approve { approval, decision });
                }
            }
            self.persist_agent_preferences();
        } else if y < TOP_BAR_END {
            return false;
        } else if let Some((card, point, words, paragraphs, section_len)) = panel
            .text_hits
            .iter()
            .find(|hit| hit.rect.contains(x, y))
            .map(|hit| {
                (
                    hit.card,
                    hit.position(x),
                    hit.words.clone(),
                    hit.paragraphs.clone(),
                    hit.section_len,
                )
            })
        {
            let clicks = self.click_count(x, y);
            let (anchor, head) =
                expanded_text_selection(point, clicks, &words, &paragraphs, section_len);
            let panel = self.agent.as_mut().expect("agent hit area");
            panel.selection = Some(TextSelection { card, anchor, head });
            self.focus = Focus::Agent;
            self.pointer.drag = if clicks == 1 {
                Drag::AgentText
            } else {
                Drag::None
            };
        } else {
            panel.clear_history_focus();
            panel.selection = None;
        }
        self.request_redraw();
        true
    }

    pub(in crate::app) fn drag_agent_text(&mut self, x: f32, y: f32) {
        let Some(panel) = &mut self.agent else { return };
        let Some(selection) = &mut panel.selection else {
            return;
        };
        let distance = |value: f32, start: f32, end: f32| (start - value).max(value - end).max(0.0);
        if let Some(hit) = panel
            .text_hits
            .iter()
            .filter(|hit| hit.card == selection.card)
            .min_by(|a, b| {
                let score = |hit: &TextHit| {
                    (
                        (y - hit.rect.y - hit.rect.h * 0.5).abs(),
                        distance(x, hit.rect.x, hit.rect.right()),
                    )
                };
                let a = score(a);
                let b = score(b);
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            })
        {
            selection.head = hit.position(x);
            self.request_redraw();
        }
    }

    pub(super) fn copy_agent_text(&mut self) -> bool {
        let Some(panel) = &mut self.agent else {
            return false;
        };
        let Some(selection) = panel.selection.filter(|s| s.anchor != s.head) else {
            return false;
        };
        let Some(layout) = panel
            .transcript()
            .and_then(|chat| chat.card_mut(selection.card))
            .and_then(|card| card.layout.as_ref())
        else {
            return false;
        };
        let text = layout.selected_text(selection);
        if text.is_empty() {
            return false;
        }
        self.set_clipboard(text, false);
        true
    }

    pub(in crate::app) fn resize_agent(&mut self, x: f32, grab: f32) {
        let max_width = (self.agent_available_width() * 0.8).floor();
        if let Some(panel) = &mut self.agent {
            panel.width =
                (panel.rects.body.right() - x + grab).clamp(MIN_WIDTH.min(max_width), max_width);
            self.relayout();
            self.request_redraw();
        }
    }

    fn agent_available_width(&self) -> f32 {
        let left = (self.layout.sidebar.right() + ISLAND_GAP).max(ISLAND_MARGIN);
        (self.layout.window.right() - ISLAND_MARGIN - left).max(0.0)
    }

    pub(in crate::app) fn sync_agent_preferences(&mut self) {
        let sync_panel = |panel: &mut Panel, state: &winc_config::State| {
            if !panel.preferences_dirty {
                panel.apply_saved_preferences(state);
            }
            for parked in panel.parked_backends.values_mut() {
                if !parked.preferences_dirty {
                    parked.apply_saved_preferences(state);
                }
            }
        };
        if let Some(panel) = &mut self.agent {
            sync_panel(panel, &self.state);
        }
        if let Some(peer) = &mut self.agent_peer {
            sync_panel(peer, &self.state);
        }
    }

    pub(in crate::app) fn persist_agent_preferences(&mut self) {
        let mut updates = Vec::new();
        let collect =
            |panel: &mut Panel, updates: &mut Vec<(String, winc_config::AgentPreferences)>| {
                if std::mem::take(&mut panel.preferences_dirty) {
                    updates.push((
                        panel.backend.key().to_owned(),
                        panel.saved_preferences.clone(),
                    ));
                }
                for parked in panel.parked_backends.values_mut() {
                    if std::mem::take(&mut parked.preferences_dirty) {
                        updates.push((
                            parked.backend.key().to_owned(),
                            parked.saved_preferences.clone(),
                        ));
                    }
                }
            };
        if let Some(panel) = &mut self.agent {
            collect(panel, &mut updates);
        }
        if let Some(peer) = &mut self.agent_peer {
            collect(peer, &mut updates);
        }
        if updates.is_empty() {
            return;
        }
        self.update_state(move |state| {
            for (key, prefs) in updates {
                if prefs.is_empty() {
                    state.agent_preferences.remove(&key);
                } else {
                    state.agent_preferences.insert(key, prefs);
                }
            }
        });
        self.sync_agent_preferences();
    }

    fn choose_agent_backend(&mut self, backend: Backend) {
        self.persist_agent_preferences();
        let Some(panel) = self.agent.as_mut() else {
            return;
        };
        if panel.backend == backend {
            panel.show_tab(Tab::Chat);
            return;
        }
        if panel.backend_switch_blocked() {
            return;
        }

        let mut parked = std::mem::take(&mut panel.parked_backends);
        let mut next = parked.remove(&backend).unwrap_or_else(|| {
            let mut next = Box::new(Panel::new());
            next.backend = backend;
            next
        });
        next.permissions = self.state.agent_permissions;
        next.apply_saved_preferences(&self.state);
        next.rects = panel.rects;
        next.shown = panel.shown;
        next.width = panel.width;
        next.maximized = panel.maximized;
        next.workspace_root = panel.workspace_root.clone();
        next.git_repo = panel.git_repo.clone();
        next.selected_worktree = panel.selected_worktree.clone();
        next.worktrees = panel.worktrees.clone();
        next.worktree_creating = panel.worktree_creating;
        next.worktree_open = false;
        next.show_tab(Tab::Chat);
        panel.show_tab(Tab::Chat);
        let old = std::mem::replace(panel, next);
        parked.insert(old.backend, old);
        panel.parked_backends = parked;
        let expected_root = panel
            .selected_worktree
            .as_ref()
            .or(panel.workspace_root.as_ref());
        let reconnect =
            panel.provider.is_none() || (!panel.standalone && panel.root.as_ref() != expected_root);
        if reconnect
            || !self
                .agent
                .as_ref()
                .is_some_and(|panel| self.agent_matches_workspace(panel))
        {
            self.connect_agent();
        } else {
            self.poll_agent();
        }
        self.request_redraw();
    }

    pub(super) fn refresh_agent_worktrees(&mut self) {
        let Some(repo) = self.agent.as_ref().and_then(|panel| panel.git_repo.clone()) else {
            return;
        };
        if self.link.proxy.is_none() && self.git.tool.get().is_none() {
            // In unit tests without a running event loop, only spawn git if a tool was explicitly
            // configured or avoid slowing down unrelated snapshot tests.
            return;
        }
        let sender = self.agent_worktrees.sender.clone();
        self.spawn_git(UserEvent::AgentWorktrees, move |tool| {
            let worktrees = match tool {
                Ok(git) if git.reaches(&repo) => {
                    let cancel = winc_editor::format::Cancel::default();
                    Ok(git.worktrees(&repo, &cancel).unwrap_or_default())
                }
                _ => Err(()),
            };
            let _ = sender.send(WorktreeOutcome::Listed { repo, worktrees });
        });
    }

    pub(crate) fn choose_agent_worktree(&mut self, target: Option<PathBuf>) {
        let Some(panel) = self.agent.as_mut() else {
            return;
        };
        if panel.selected_worktree == target {
            return;
        }
        if panel.any_active() {
            self.flash(t!("agent-worktree-busy"));
            return;
        }
        panel.selected_worktree = target;
        panel.worktree_open = false;
        self.connect_agent();
        self.request_redraw();
    }

    fn create_agent_worktree(&mut self) {
        let Some(panel) = self.agent.as_mut() else {
            return;
        };
        if panel.worktree_creating {
            return;
        }
        if panel.any_active() {
            self.flash(t!("agent-worktree-busy"));
            return;
        }
        let Some(repo) = panel.git_repo.clone() else {
            return;
        };
        panel.worktree_creating = true;
        panel.worktree_open = false;
        let pane_right = self.agent_focus_right;
        let sender = self.agent_worktrees.sender.clone();
        let worktree_root = self.config.git_worktree_root.clone();
        let copy_globs = self.config.git_worktree_copy.clone();
        let trusted_fp = self.state.trusted_repo(&repo);
        self.spawn_git(UserEvent::AgentWorktrees, move |tool| {
            let result = (|| -> Result<(PathBuf, Vec<winc_editor::git::Worktree>), String> {
                let git = tool.map_err(|e| e.to_string())?;
                if !git.reaches(&repo) {
                    return Err(winc_editor::git::Unavailable::NotInstalled.to_string());
                }
                if let Some(fp) = trusted_fp {
                    git.trust(&repo, fp);
                }
                let cancel = winc_editor::format::Cancel::default();
                let existing = git.worktrees(&repo, &cancel).unwrap_or_default();
                let branches = git.branches(&repo, &cancel).unwrap_or_default();
                let main = existing
                    .first()
                    .map(|w| w.path.as_path())
                    .unwrap_or(repo.as_path());
                let branch = next_agent_worktree_branch(&branches, &existing);
                let home = winc_editor::wsl::home_dir(main);
                let dir = winc_editor::git::worktree_dir(
                    main,
                    worktree_root.as_deref(),
                    home.as_deref(),
                    &branch,
                );
                let target = winc_editor::host::arg(&repo, &dir);
                git.operate(
                    &repo,
                    &[
                        "worktree",
                        "add",
                        "-b",
                        &branch,
                        "--end-of-options",
                        &target,
                    ],
                )?;
                let _ = git.copy_ignored(&repo, &dir, &copy_globs, &cancel);
                let refreshed = git.worktrees(&repo, &cancel).unwrap_or_default();
                let dir = winc_config::files::canonicalize(&dir).unwrap_or(dir);
                let path = refreshed
                    .iter()
                    .find(|w| w.branch() == Some(branch.as_str()))
                    .map(|w| w.path.clone())
                    .unwrap_or(dir);
                Ok((path, refreshed))
            })();
            let _ = sender.send(WorktreeOutcome::Created {
                repo,
                pane_right,
                result,
            });
        });
        self.request_redraw();
    }

    pub(in crate::app) fn poll_agent_worktrees(&mut self) {
        let mut outcomes = Vec::new();
        while let Ok(outcome) = self.agent_worktrees.receiver.try_recv() {
            outcomes.push(outcome);
        }
        if outcomes.is_empty() {
            return;
        }
        let apply_list =
            |panel: &mut Panel,
             repo: &Path,
             worktrees: &Result<Vec<winc_editor::git::Worktree>, ()>| {
                if panel.git_repo.as_deref() == Some(repo) {
                    match worktrees {
                        Ok(list) => panel.worktrees = list.clone(),
                        Err(()) => {
                            panel.git_repo = None;
                            panel.selected_worktree = None;
                            panel.worktrees.clear();
                            panel.worktree_open = false;
                            panel.worktree_creating = false;
                        }
                    }
                }
                for parked in panel.parked_backends.values_mut() {
                    if parked.git_repo.as_deref() == Some(repo) {
                        match worktrees {
                            Ok(list) => parked.worktrees = list.clone(),
                            Err(()) => {
                                parked.git_repo = None;
                                parked.selected_worktree = None;
                                parked.worktrees.clear();
                            }
                        }
                    }
                }
            };
        for outcome in outcomes {
            match outcome {
                WorktreeOutcome::Listed { repo, worktrees } => {
                    if let Some(panel) = &mut self.agent {
                        apply_list(panel, &repo, &worktrees);
                    }
                    if let Some(peer) = &mut self.agent_peer {
                        apply_list(peer, &repo, &worktrees);
                    }
                }
                WorktreeOutcome::Created {
                    repo,
                    pane_right,
                    result,
                } => {
                    let is_focused = pane_right == self.agent_focus_right;
                    if !is_focused && self.agent_peer.is_some() {
                        self.swap_agent_panes();
                    }
                    if let Some(panel) = &mut self.agent {
                        panel.worktree_creating = false;
                    }
                    match result {
                        Ok((path, list)) => {
                            let ok_list = Ok(list);
                            if let Some(panel) = &mut self.agent {
                                apply_list(panel, &repo, &ok_list);
                            }
                            if let Some(peer) = &mut self.agent_peer {
                                apply_list(peer, &repo, &ok_list);
                            }
                            if self.agent.as_ref().and_then(|p| p.git_repo.as_deref())
                                == Some(repo.as_path())
                            {
                                self.choose_agent_worktree(Some(path));
                            }
                            if self.git.root.as_deref() == Some(repo.as_path()) {
                                self.git_refresh();
                            }
                        }
                        Err(error) => {
                            let message =
                                t!("agent-worktree-create-failed", error = error.as_str());
                            self.flash(message);
                        }
                    }
                    if !is_focused && self.agent_peer.is_some() {
                        self.swap_agent_panes();
                    }
                }
            }
        }
        self.request_redraw();
    }
}
