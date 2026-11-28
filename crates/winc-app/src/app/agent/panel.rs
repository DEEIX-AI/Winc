use super::*;

pub(crate) enum TurnTiming {
    Running(Instant),
    Finished(Duration),
}

#[derive(Clone)]
pub(crate) struct QueuedMessage {
    pub(crate) text: String,
    pub(crate) attachments: Vec<std::rc::Rc<editor::Attachment>>,
    pub(crate) images: Vec<std::rc::Rc<DraftImage>>,
}

#[derive(Default)]
pub(crate) struct PendingRestore {
    pub(crate) mode: Option<String>,
    pub(crate) awaiting_mode: Option<String>,
    pub(crate) mode_request: Option<u64>,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) awaiting_model: Option<String>,
    pub(crate) model_request: Option<u64>,
    pub(crate) awaiting_effort: Option<String>,
    pub(crate) effort_request: Option<u64>,
    pub(crate) send_after_restore: bool,
}

impl PendingRestore {
    pub(crate) fn has_pending_work(&self) -> bool {
        self.mode.is_some()
            || self.model.is_some()
            || self.awaiting_model.is_some()
            || self.effort.is_some()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Opening {
    pub(crate) request: u64,
    pub(crate) send: bool,
    pub(crate) is_new: bool,
}

pub(crate) struct WorkspacePrompt {
    pub(crate) scroll: usize,
}

pub(crate) struct Conversation {
    pub(crate) queue: VecDeque<QueuedMessage>,
    pub(crate) editing: Option<(usize, QueuedMessage)>,
    pub(crate) session: Session,
    pub(crate) transcript: Transcript,
    pub(crate) running: Option<TurnKey>,
    pub(crate) timing: Option<TurnTiming>,
    pub(crate) send_request: Option<Submission>,
    pub(crate) stop_request: Option<u64>,
    pub(crate) status: Option<TurnStatus>,
    pub(crate) tokens: (u64, u64, Option<u64>),
    pub(crate) draft: TextField,
    pub(crate) attachments: Vec<std::rc::Rc<editor::Attachment>>,
    pub(crate) images: Vec<std::rc::Rc<DraftImage>>,
    pub(crate) plan_mode: bool,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) loaded: bool,
    pub(crate) older_cursor: Option<String>,
    pub(crate) older_request: Option<u64>,
    pub(crate) finished: Option<TurnKey>,
    pub(crate) changes: BTreeMap<PathBuf, editor::Change>,
    pub(crate) change_turn: Option<TurnKey>,
    pub(crate) turn_changes: HashMap<TurnKey, BTreeMap<PathBuf, editor::Change>>,
    pub(crate) turn_change_order: VecDeque<TurnKey>,
    pub(crate) turn_checkpoints: HashMap<TurnKey, TurnCheckpoint>,
    pub(crate) turn_checkpoint_order: VecDeque<TurnKey>,
    pub(crate) compact_request: Option<u64>,
    pub(crate) modes: Vec<ModeOption>,
    pub(crate) mode: Option<String>,
    pub(crate) commands: Vec<SlashCommand>,
    pub(crate) cost: Option<(f64, String)>,
    pub(crate) pending_restore: PendingRestore,
}

impl Conversation {
    pub(crate) fn new(session: Session) -> Self {
        Self {
            session,
            transcript: Transcript::default(),
            queue: VecDeque::new(),
            editing: None,
            running: None,
            timing: None,
            send_request: None,
            stop_request: None,
            status: None,
            tokens: (0, 0, None),
            draft: TextField::multiline(),
            attachments: Vec::new(),
            images: Vec::new(),
            plan_mode: false,
            model: None,
            effort: None,
            loaded: true,
            older_cursor: None,
            older_request: None,
            finished: None,
            changes: BTreeMap::new(),
            change_turn: None,
            turn_changes: HashMap::new(),
            turn_change_order: VecDeque::new(),
            turn_checkpoints: HashMap::new(),
            turn_checkpoint_order: VecDeque::new(),
            compact_request: None,
            modes: Vec::new(),
            mode: None,
            commands: Vec::new(),
            cost: None,
            pending_restore: PendingRestore::default(),
        }
    }

    pub(crate) fn finish_timing(&mut self) {
        if let Some(TurnTiming::Running(start)) = self.timing {
            self.timing = Some(TurnTiming::Finished(start.elapsed()));
        }
    }

    pub(crate) fn flush_stream(&mut self) -> bool {
        self.transcript.flush_stream(self.finished.as_ref())
    }

    pub(crate) fn advance_stream(&mut self, now: Instant) -> bool {
        self.transcript.advance_stream(now, self.finished.as_ref())
    }
}

pub(crate) struct ElicitationDraft {
    pub(crate) request: Elicitation,
    pub(crate) single: Vec<Option<String>>,
    pub(crate) multi: Vec<Vec<String>>,
    pub(crate) bools: Vec<bool>,
    pub(crate) texts: Vec<TextField>,
    pub(crate) focused_field: Option<usize>,
}

impl ElicitationDraft {
    pub(crate) fn new(request: Elicitation) -> Self {
        let mut single = Vec::with_capacity(request.fields.len());
        let mut multi = Vec::with_capacity(request.fields.len());
        let mut bools = Vec::with_capacity(request.fields.len());
        let mut texts = Vec::with_capacity(request.fields.len());
        for field in &request.fields {
            single.push(match &field.kind {
                ElicitationFieldKind::SingleSelect(_) => field.default_text.clone(),
                _ => None,
            });
            multi.push(field.default_values.clone());
            bools.push(field.default_bool.unwrap_or(false));
            let mut input = TextField::default();
            if matches!(
                field.kind,
                ElicitationFieldKind::Text | ElicitationFieldKind::Number { .. }
            ) && let Some(default) = &field.default_text
            {
                input.set_text(default);
            }
            texts.push(input);
        }
        Self {
            request,
            single,
            multi,
            bools,
            texts,
            focused_field: None,
        }
    }

    pub(crate) fn paired_other_index(&self, field_index: usize) -> Option<usize> {
        let name = &self.request.fields.get(field_index)?.name;
        let other = format!("{name}_other");
        self.request.fields.iter().position(|field| {
            field.name == other && matches!(field.kind, ElicitationFieldKind::Text)
        })
    }

    pub(crate) fn paired_select_index(&self, other_index: usize) -> Option<usize> {
        let base = self
            .request
            .fields
            .get(other_index)?
            .name
            .strip_suffix("_other")?;
        self.request.fields.iter().position(|field| {
            field.name == base
                && matches!(
                    field.kind,
                    ElicitationFieldKind::SingleSelect(_) | ElicitationFieldKind::MultiSelect(_)
                )
        })
    }

    pub(crate) fn select_single(&mut self, field_index: usize, value: String) {
        if let Some(slot) = self.single.get_mut(field_index) {
            *slot = Some(value);
            if let Some(other) = self.paired_other_index(field_index) {
                self.texts[other].set_text("");
                if self.focused_field == Some(other) {
                    self.focused_field = None;
                }
            }
        }
    }

    pub(crate) fn toggle_multi(&mut self, field_index: usize, value: String) {
        if let Some(list) = self.multi.get_mut(field_index) {
            if let Some(pos) = list.iter().position(|item| item == &value) {
                list.remove(pos);
            } else {
                list.push(value);
            }
        }
    }

    pub(crate) fn toggle_bool(&mut self, field_index: usize) {
        if let Some(flag) = self.bools.get_mut(field_index) {
            *flag = !*flag;
        }
    }

    pub(crate) fn sync_other_text(&mut self) {
        let Some(index) = self.focused_field else {
            return;
        };
        if !self.texts[index].text().trim().is_empty()
            && let Some(select_idx) = self.paired_select_index(index)
            && matches!(
                self.request.fields[select_idx].kind,
                ElicitationFieldKind::SingleSelect(_)
            )
        {
            self.single[select_idx] = None;
        }
    }

    pub(crate) fn can_submit(&self) -> bool {
        self.build_accept().is_some()
    }

    pub(crate) fn build_accept(&self) -> Option<Vec<(String, ElicitationValue)>> {
        let mut out = Vec::new();
        for (index, field) in self.request.fields.iter().enumerate() {
            let has_other = self
                .paired_other_index(index)
                .is_some_and(|other| !self.texts[other].text().trim().is_empty());
            match &field.kind {
                ElicitationFieldKind::SingleSelect(_) => {
                    if let Some(value) = &self.single[index] {
                        out.push((field.name.clone(), ElicitationValue::String(value.clone())));
                    } else if field.required && !has_other {
                        return None;
                    }
                }
                ElicitationFieldKind::MultiSelect(_) => {
                    if !self.multi[index].is_empty() {
                        out.push((
                            field.name.clone(),
                            ElicitationValue::Strings(self.multi[index].clone()),
                        ));
                    } else if field.required && !has_other {
                        return None;
                    }
                }
                ElicitationFieldKind::Boolean => {
                    out.push((
                        field.name.clone(),
                        ElicitationValue::Bool(self.bools[index]),
                    ));
                }
                ElicitationFieldKind::Text => {
                    let text = self.texts[index].text().trim();
                    if !text.is_empty() {
                        out.push((
                            field.name.clone(),
                            ElicitationValue::String(text.to_owned()),
                        ));
                    } else if field.required {
                        return None;
                    }
                }
                ElicitationFieldKind::Number { integer } => {
                    let text = self.texts[index].text().trim();
                    if text.is_empty() {
                        if field.required {
                            return None;
                        }
                    } else if *integer {
                        let parsed = text.parse::<i64>().ok()?;
                        out.push((field.name.clone(), ElicitationValue::Integer(parsed)));
                    } else {
                        let parsed = text.parse::<f64>().ok().filter(|n| n.is_finite())?;
                        out.push((field.name.clone(), ElicitationValue::Number(parsed)));
                    }
                }
            }
        }
        Some(out)
    }
}

#[derive(Clone)]
pub(crate) enum Hit {
    ChooseBackend(Backend),
    Split,
    Maximize,
    New,
    Close,
    Send,
    QueueEdit(usize),
    QueueDelete(usize),
    QueueSend(usize),
    Stop,
    Retry,
    CopyMessage(usize),
    CopyCode(std::sync::Arc<str>),
    Follow,
    Complete(usize),
    CopyApproval,
    Expand(usize),
    ToggleProcess(usize),
    ScrollTable(usize, usize, usize, f32),
    Decide(u64, ApprovalDecision),
    Detach(usize),
    RemoveImage(usize),
    StartReview(winc_agent::ReviewTarget),
    Compact,
    RevertAll,
    RevertFile(PathBuf),
    WorkspacePromptConfirm,
    WorkspacePromptCancel,
    HistorySearchFocus,
    HistorySearchClear,
    HistoryRenameFocus,
    StartRenameSession(String),
    ArchiveSession(String),
    ForkSession(String),
    TogglePermissions,
    SetPermissions(PermissionMode),
    SetMode(String),
    ToggleWorktrees,
    SelectWorktree(Option<PathBuf>),
    CreateWorktree,
    ElicitSelect(usize, String),
    ElicitToggle(usize, String),
    ElicitBool(usize),
    ElicitFocusField(usize),
    ElicitSubmit,
    ElicitDecline,
    ElicitCancel,
    Show(Tab),
    ChooseSession(String),
    ChooseModel(String),
    ChooseEffort(String),
    More,
    Older,
    SwitchProject,
    Open(Link, bool),
    OpenUrl(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Connection {
    Connecting,
    Ready,
    Login,
    Unavailable,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PanelRects {
    pub(crate) body: Rect,
    pub(crate) divider: Rect,
}

pub(crate) enum WorktreeOutcome {
    Listed {
        repo: PathBuf,
        worktrees: Result<Vec<winc_editor::git::Worktree>, ()>,
    },
    Created {
        repo: PathBuf,
        pane_right: bool,
        result: Result<(PathBuf, Vec<winc_editor::git::Worktree>), String>,
    },
}

pub(crate) struct WorktreeChannel {
    pub(crate) sender: mpsc::Sender<WorktreeOutcome>,
    pub(crate) receiver: mpsc::Receiver<WorktreeOutcome>,
}

impl Default for WorktreeChannel {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { sender, receiver }
    }
}

pub(crate) struct Panel {
    pub(crate) rate_limits: Vec<winc_agent::RateLimitWindow>,
    pub(crate) account_tier: Option<String>,
    pub(crate) rate_limits_request: Option<u64>,
    pub(crate) rate_limits_refresh: Option<Instant>,
    pub(crate) shown: bool,
    pub(crate) maximized: bool,
    pub(crate) rects: PanelRects,
    pub(crate) width: f32,
    pub(crate) field: TextField,
    pub(crate) completion: composer::Completion,
    pub(crate) connection: Connection,
    pub(crate) error: Option<String>,
    pub(crate) root: Option<PathBuf>,
    pub(crate) workspace_root: Option<PathBuf>,
    pub(crate) git_repo: Option<PathBuf>,
    pub(crate) selected_worktree: Option<PathBuf>,
    pub(crate) worktrees: Vec<winc_editor::git::Worktree>,
    pub(crate) worktree_open: bool,
    pub(crate) worktree_creating: bool,
    pub(crate) workspace_prompt_required: bool,
    pub(crate) workspace_prompt: Option<WorkspacePrompt>,
    pub(crate) standalone: bool,
    pub(crate) hits: Vec<(Rect, Hit)>,
    pub(crate) viewport: Rect,
    pub(crate) queue_viewport: Rect,
    pub(crate) queue_scroll: f32,
    pub(crate) text_hits: Vec<TextHit>,
    pub(crate) selection: Option<TextSelection>,
    pub(crate) scroll: f32,
    pub(crate) max_scroll: f32,
    pub(crate) workspace_parallel: bool,
    pub(crate) attachments: Vec<std::rc::Rc<editor::Attachment>>,
    pub(crate) images: Vec<std::rc::Rc<DraftImage>>,
    pub(crate) history_ui: management::HistoryState,
    pub(crate) capabilities: winc_agent::Capabilities,
    pub(crate) default_plan_mode: bool,
    pub(crate) previous_non_plan_mode: Option<String>,
    pub(crate) tab: Tab,
    pub(crate) permissions: PermissionMode,
    pub(crate) permissions_open: bool,
    pub(crate) catalog: Catalog,
    pub(crate) default_model: Option<String>,
    pub(crate) default_effort: Option<String>,
    pub(crate) saved_preferences: winc_config::AgentPreferences,
    pub(crate) preferences_dirty: bool,
    pub(crate) backend: Backend,
    pub(crate) parked_backends: HashMap<Backend, Box<Panel>>,
    pub(crate) provider: Option<Box<dyn AgentProvider>>,
    pub(crate) accepts_images: bool,
    pub(crate) conversations: HashMap<String, Conversation>,
    pub(crate) selected: Option<String>,
    pub(crate) opening: Option<Opening>,
    pub(crate) approvals: Vec<Approval>,
    pub(crate) elicitations: Vec<ElicitationDraft>,
    pub(crate) scrollbar: scrollbar::ScrollbarReveal,
    pub(crate) timer_wake: Option<Instant>,
}

impl Panel {
    pub(crate) fn new() -> Self {
        Self {
            shown: true,
            rate_limits: Vec::new(),
            account_tier: None,
            rate_limits_request: None,
            rate_limits_refresh: None,
            maximized: false,
            rects: PanelRects::default(),
            width: f32::INFINITY,
            field: TextField::multiline(),
            completion: composer::Completion::default(),
            connection: Connection::Unavailable,
            error: None,
            root: None,
            workspace_root: None,
            git_repo: None,
            selected_worktree: None,
            worktrees: Vec::new(),
            worktree_open: false,
            worktree_creating: false,
            workspace_prompt_required: false,
            workspace_prompt: None,
            standalone: false,
            hits: Vec::new(),
            viewport: Rect::default(),
            queue_viewport: Rect::default(),
            queue_scroll: 0.0,
            text_hits: Vec::new(),
            selection: None,
            scroll: 0.0,
            max_scroll: 0.0,
            workspace_parallel: false,
            attachments: Vec::new(),
            images: Vec::new(),
            history_ui: management::HistoryState::default(),
            capabilities: winc_agent::Capabilities::default(),
            default_plan_mode: false,
            previous_non_plan_mode: None,
            tab: Tab::Chat,
            permissions: PermissionMode::Ask,
            permissions_open: false,
            catalog: Catalog::default(),
            default_model: None,
            default_effort: None,
            saved_preferences: winc_config::AgentPreferences::default(),
            preferences_dirty: false,
            backend: Backend::default(),
            parked_backends: HashMap::new(),
            provider: None,
            accepts_images: true,
            conversations: HashMap::new(),
            selected: None,
            opening: None,
            approvals: Vec::new(),
            elicitations: Vec::new(),
            scrollbar: scrollbar::ScrollbarReveal::default(),
            timer_wake: None,
        }
    }

    pub(super) fn reveal_scrollbar(&mut self, now: Instant, animate: bool) {
        self.scrollbar.on_scroll(now, animate);
    }

    pub(crate) fn hide_scrollbar(&mut self) {
        self.scrollbar.hide();
    }

    pub(crate) fn scrollbar_opacity(&mut self, animate: bool) -> f32 {
        self.scrollbar.opacity_at(Instant::now(), animate)
    }

    pub(crate) fn scrollbar_animating(&self, now: Instant) -> bool {
        self.scrollbar.animating_at(now)
    }

    pub(crate) fn workspace_prompt_open(&self) -> bool {
        self.workspace_prompt.is_some()
    }

    pub(crate) fn workspace_prompt_can_confirm(&self) -> bool {
        self.workspace_prompt.is_some() && self.can_send()
    }

    pub(crate) fn workspace_prompt_scroll(&self) -> usize {
        self.workspace_prompt
            .as_ref()
            .map_or(0, |prompt| prompt.scroll)
    }

    pub(crate) fn scroll_workspace_prompt(&mut self, pixels: f32) -> bool {
        const VISIBLE_ROWS: usize = 6;
        let max = (self.worktree_entries().len() + usize::from(self.has_git_worktree_control()))
            .saturating_sub(VISIBLE_ROWS);
        let Some(prompt) = &mut self.workspace_prompt else {
            return false;
        };
        if pixels < 0.0 {
            prompt.scroll = (prompt.scroll + 1).min(max);
        } else if pixels > 0.0 {
            prompt.scroll = prompt.scroll.saturating_sub(1);
        }
        true
    }

    pub(crate) fn cancel_workspace_prompt(&mut self) -> bool {
        self.workspace_prompt.take().is_some()
    }

    pub(crate) fn confirm_workspace_prompt(&mut self) -> bool {
        if !self.workspace_prompt_can_confirm() {
            return false;
        }
        let Some(_) = self.workspace_prompt.take() else {
            return false;
        };
        self.workspace_prompt_required = false;
        self.send();
        true
    }

    pub(crate) fn needs_workspace_prompt(&self) -> bool {
        if !self.workspace_prompt_required {
            return false;
        }
        if self
            .current()
            .is_some_and(|session| !session.transcript.cards.is_empty())
        {
            return false;
        }
        let Some(main_root) = self.workspace_root.as_deref() else {
            return true;
        };
        if self
            .selected_worktree
            .as_deref()
            .is_some_and(|root| root != main_root)
        {
            return false;
        }
        self.current()
            .map(|session| session.session.cwd.as_path())
            .filter(|root| !root.as_os_str().is_empty())
            .is_none_or(|root| root == main_root)
    }

    pub(super) fn apply_saved_preferences(&mut self, state: &winc_config::State) {
        let prefs = state
            .agent_preferences
            .get(self.backend.key())
            .cloned()
            .unwrap_or_default();
        self.saved_preferences = prefs.clone();
        self.default_model = prefs.model;
        self.default_effort = prefs.effort;
        self.preferences_dirty = false;
    }

    pub(super) fn update_saved_preferences(
        &mut self,
        update: impl FnOnce(&mut winc_config::AgentPreferences),
    ) {
        let mut next = self.saved_preferences.clone();
        update(&mut next);
        if next != self.saved_preferences {
            self.saved_preferences = next;
            self.preferences_dirty = true;
        }
    }

    pub(super) fn remember_active_preferences(&mut self) {
        let Some(conv) = self.current() else {
            return;
        };
        let mode = conv.mode.clone();
        let mut model = conv.model.clone();
        let mut effort = conv.effort.clone();
        if self.backend == Backend::Codex
            && !self.catalog.models.is_empty()
            && self.catalog.model_cursor.is_none()
        {
            model = sessions::resolve_model(
                &self.catalog.models,
                model.as_deref(),
                self.default_model.as_deref(),
            )
            .map(|m| m.id.clone());
            effort = sessions::resolve_effort(
                &self.catalog.models,
                conv.model.as_deref(),
                effort.as_deref(),
                self.default_model.as_deref(),
                self.default_effort.as_deref(),
            )
            .map(str::to_owned);
        }
        if let Some(m) = &model {
            self.default_model = Some(m.clone());
            self.default_effort.clone_from(&effort);
        }
        self.update_saved_preferences(|prefs| {
            if let Some(mode) = mode {
                prefs.mode = Some(mode);
            }
            if let Some(model) = model {
                prefs.model = Some(model);
                prefs.effort = effort;
            }
        });
    }

    pub(crate) fn modes(&self) -> &[ModeOption] {
        self.current()
            .map_or(&[], |session| session.modes.as_slice())
    }

    pub(crate) fn commands(&self) -> &[SlashCommand] {
        self.current()
            .map_or(&[], |session| session.commands.as_slice())
    }

    pub(crate) fn current_mode(&self) -> Option<&ModeOption> {
        let session = self.current()?;
        let chosen = session.mode.as_deref();
        session
            .modes
            .iter()
            .find(|mode| Some(mode.id.as_str()) == chosen)
            .or_else(|| session.modes.first())
    }

    pub(crate) fn has_permission_control(&self) -> bool {
        self.backend == Backend::Codex || !self.modes().is_empty()
    }

    pub(crate) fn has_model_control(&self) -> bool {
        self.backend == Backend::Codex || !self.models().is_empty()
    }

    pub(crate) fn has_git_worktree_control(&self) -> bool {
        !self.standalone && self.git_repo.is_some()
    }

    pub(crate) fn worktree_label(&self) -> std::borrow::Cow<'static, str> {
        if self.worktree_creating {
            return std::borrow::Cow::Borrowed(t!("agent-worktree-creating"));
        }
        let Some(selected) = self.selected_worktree.as_deref() else {
            return std::borrow::Cow::Borrowed(t!("agent-worktree-local"));
        };
        if let Some(index) = self.worktrees.iter().position(|w| w.path == selected) {
            if index == 0 {
                return std::borrow::Cow::Borrowed(t!("agent-worktree-main"));
            }
            return std::borrow::Cow::Owned(winc_editor::git::repo_name(
                &self.worktrees[index].path,
            ));
        }
        std::borrow::Cow::Owned(winc_editor::git::repo_name(selected))
    }

    pub(crate) fn worktree_local_detail(&self) -> std::borrow::Cow<'static, str> {
        let local = self.workspace_root.as_deref().or(self.git_repo.as_deref());
        if let Some(local) = local
            && let Some(wt) = self.worktrees.iter().find(|w| w.path == local)
            && let Some(detail) = worktree_head_label(wt)
        {
            return std::borrow::Cow::Owned(detail);
        }
        std::borrow::Cow::Borrowed(t!("agent-worktree-local-detail"))
    }

    pub(crate) fn worktree_entries(&self) -> Vec<(String, String, bool, Option<PathBuf>)> {
        let mut entries = vec![(
            t!("agent-worktree-local").to_owned(),
            self.worktree_local_detail().into_owned(),
            self.selected_worktree.is_none(),
            None,
        )];
        let mut selected_listed = self.selected_worktree.is_none();
        for (index, wt) in self.worktrees.iter().enumerate() {
            if wt.head.is_none() || wt.prunable {
                continue;
            }
            if self.workspace_root.as_deref() == Some(wt.path.as_path())
                || self.git_repo.as_deref() == Some(wt.path.as_path())
            {
                continue;
            }
            let name = if index == 0 {
                t!("agent-worktree-main").to_owned()
            } else {
                winc_editor::git::repo_name(&wt.path)
            };
            let detail = worktree_head_label(wt).unwrap_or_default();
            let selected = self.selected_worktree.as_deref() == Some(wt.path.as_path());
            selected_listed |= selected;
            entries.push((name, detail, selected, Some(wt.path.clone())));
        }
        if !selected_listed && let Some(path) = &self.selected_worktree {
            entries.push((
                winc_editor::git::repo_name(path),
                String::new(),
                true,
                Some(path.clone()),
            ));
        }
        entries
    }

    pub(crate) fn cost_summary(&self) -> Option<String> {
        let (amount, currency) = self.current()?.cost.as_ref()?;
        if currency.eq_ignore_ascii_case("USD") {
            Some(format!("${amount:.2}"))
        } else {
            Some(format!("{amount:.2} {currency}"))
        }
    }

    pub(crate) fn elicitation(&self) -> Option<&ElicitationDraft> {
        self.elicitations
            .iter()
            .find(|draft| Some(&draft.request.session) == self.selected.as_ref())
    }

    pub(crate) fn elicitation_mut(&mut self) -> Option<&mut ElicitationDraft> {
        let selected = self.selected.as_ref()?;
        self.elicitations
            .iter_mut()
            .find(|draft| &draft.request.session == selected)
    }

    pub(crate) fn elicitation_field_focused(&self) -> bool {
        self.tab == Tab::Chat
            && self.approval().is_none()
            && self
                .elicitation()
                .is_some_and(|draft| draft.focused_field.is_some())
    }

    pub(crate) fn active_field_mut(&mut self) -> &mut TextField {
        if self.history_field_focused() {
            return self
                .history_active_field_mut()
                .expect("focused history field");
        }
        if self.tab == Tab::Chat && self.approval().is_none() {
            let selected = self.selected.as_ref();
            if let Some(index) = self.elicitations.iter().position(|draft| {
                Some(&draft.request.session) == selected && draft.focused_field.is_some()
            }) && let Some(field_idx) = self.elicitations[index].focused_field
                && field_idx < self.elicitations[index].texts.len()
            {
                return &mut self.elicitations[index].texts[field_idx];
            }
        }
        &mut self.field
    }

    pub(crate) fn submit_elicitation(&mut self) {
        let Some(draft) = self.elicitation() else {
            return;
        };
        let id = draft.request.id;
        let Some(values) = draft.build_accept() else {
            return;
        };
        self.submit(Command::AnswerElicitation {
            elicitation: id,
            response: ElicitationResponse::Accept(values),
        });
    }

    pub(crate) fn respond_elicitation(&mut self, response: ElicitationResponse) {
        let Some(id) = self.elicitation().map(|draft| draft.request.id) else {
            return;
        };
        self.submit(Command::AnswerElicitation {
            elicitation: id,
            response,
        });
    }

    pub(crate) fn supports_steer(&self) -> bool {
        self.backend == Backend::Codex
    }

    pub(crate) fn current(&self) -> Option<&Conversation> {
        self.conversations.get(self.selected.as_deref()?)
    }

    pub(crate) fn current_mut(&mut self) -> Option<&mut Conversation> {
        self.conversations.get_mut(self.selected.as_deref()?)
    }

    pub(crate) fn transcript(&mut self) -> Option<&mut Transcript> {
        self.current_mut().map(|session| &mut session.transcript)
    }

    pub(crate) fn session_title(&self) -> Option<&str> {
        self.current()
            .map(|session| session.session.title.as_str())
            .filter(|title| !title.is_empty())
    }

    pub(crate) fn changes(&self) -> Option<&BTreeMap<PathBuf, editor::Change>> {
        self.current().map(|session| &session.changes)
    }

    pub(crate) fn busy(&self) -> bool {
        self.current()
            .is_some_and(|s| s.running.is_some() || s.send_request.is_some())
    }

    pub(crate) fn thinking(&self) -> bool {
        let Some(session) = self.current() else {
            return false;
        };
        let Some(turn) = &session.running else {
            return session
                .send_request
                .as_ref()
                .is_some_and(|request| !request.steer);
        };
        if session.transcript.has_buffered_message(turn) {
            return false;
        }
        !session.transcript.cards.iter().rev().any(|card| {
            &card.turn == turn
                && match card.item.kind {
                    ItemKind::User => false,
                    ItemKind::Message => !card.item.text.trim().is_empty(),
                    _ => true,
                }
        })
    }

    pub(crate) fn turn_elapsed(&self) -> Option<Duration> {
        match self.current()?.timing.as_ref()? {
            TurnTiming::Running(start) => Some(start.elapsed()),
            TurnTiming::Finished(elapsed) => Some(*elapsed),
        }
    }

    pub(crate) fn any_active(&self) -> bool {
        self.conversations
            .values()
            .any(|s| s.running.is_some() || s.send_request.is_some())
            || self.opening.is_some()
            || !self.approvals.is_empty()
            || !self.elicitations.is_empty()
    }

    pub(crate) fn backend_switch_blocked(&self) -> bool {
        let initializing_new_session = self.opening.is_some_and(|opening| opening.is_new)
            && self
                .conversations
                .values()
                .all(|session| session.running.is_none() && session.send_request.is_none())
            && self.approvals.is_empty()
            && self.elicitations.is_empty();
        self.any_active() && !initializing_new_session
    }

    pub(crate) fn can_send(&self) -> bool {
        self.connection == Connection::Ready
            && self.catalog_ready()
            && self.opening.is_none()
            && self.approval().is_none()
            && self.elicitation().is_none()
            && self.current().is_none_or(|session| {
                session.send_request.is_none()
                    && session.stop_request.is_none()
                    && !session.pending_restore.send_after_restore
            })
            && self.current().is_none_or(|session| session.loaded)
            && (!self.field.text().trim().is_empty()
                || !self.attachments.is_empty()
                || !self.images.is_empty())
    }

    pub(crate) fn can_stop(&self) -> bool {
        self.current()
            .is_some_and(|s| s.running.is_some() && s.stop_request.is_none())
    }

    pub(crate) fn approval(&self) -> Option<&Approval> {
        self.approvals
            .iter()
            .find(|approval| Some(&approval.turn.session) == self.selected.as_ref())
    }

    pub(crate) fn status(&self) -> &str {
        if let Some(error) = self.error.as_deref() {
            return error;
        }
        match self.connection {
            Connection::Connecting if self.backend != Backend::Codex => {
                t!("agent-backend-connecting")
            }
            Connection::Connecting => t!("agent-connecting"),
            Connection::Login => match self.backend {
                Backend::Codex => t!("agent-login"),
                Backend::Antigravity => t!("agent-antigravity-login"),
                Backend::Claude => t!("agent-backend-login"),
            },
            Connection::Unavailable if self.backend != Backend::Codex => {
                t!("agent-backend-unavailable")
            }
            Connection::Unavailable => t!("agent-unavailable"),
            Connection::Ready if self.approval().is_some() => t!("agent-awaiting"),
            Connection::Ready if self.elicitation().is_some() => t!("agent-awaiting-input"),
            Connection::Ready if self.opening.is_some() => t!("agent-opening"),
            Connection::Ready if self.compacting() => t!("agent-compact-started"),
            Connection::Ready if self.busy() => t!("agent-running"),
            Connection::Ready => match self.current().and_then(|s| s.status) {
                Some(TurnStatus::Interrupted) => t!("agent-interrupted"),
                Some(TurnStatus::Completed) => t!("agent-completed"),
                Some(TurnStatus::Failed) if self.backend != Backend::Codex => {
                    t!("agent-backend-failed")
                }
                Some(TurnStatus::Failed) => t!("agent-failed"),
                Some(TurnStatus::Running) => t!("agent-running"),
                None => t!("agent-ready"),
            },
        }
    }

    pub(crate) fn limit_transcripts(&mut self) {
        const PANEL_BYTES: usize = 32 * 1024 * 1024;
        let mut total = 0;
        for session in self.conversations.values_mut() {
            let chat = &mut session.transcript;
            while chat.bytes > MAX_TRANSCRIPT_BYTES {
                chat.pop_front();
            }
            total += chat.bytes;
        }
        if total > PANEL_BYTES {
            for session in self.conversations.values_mut().filter(|session| {
                self.selected.as_ref() != Some(&session.session.id) && session.running.is_none()
            }) {
                while total > PANEL_BYTES {
                    let Some(card) = session.transcript.pop_front() else {
                        break;
                    };
                    total -= card.item.text.len() + card.item.output.len();
                }
            }
        }
        while total > PANEL_BYTES {
            let Some(session) = self
                .conversations
                .values_mut()
                .max_by_key(|s| s.transcript.cards.len())
            else {
                break;
            };
            let Some(card) = session.transcript.pop_front() else {
                break;
            };
            total -= card.item.text.len() + card.item.output.len();
        }
    }

    pub(crate) fn submit(&mut self, command: Command) -> Option<u64> {
        let Some(provider) = &mut self.provider else {
            return None;
        };
        match provider.submit(command) {
            Ok(id) => {
                self.error = None;
                Some(id)
            }
            Err(error) => {
                self.error = Some(
                    match error {
                        SubmitError::Busy => t!("agent-queue-full"),
                        SubmitError::Disconnected => t!("agent-disconnected"),
                        SubmitError::PromptTooLarge => t!("agent-prompt-too-large"),
                    }
                    .into(),
                );
                None
            }
        }
    }

    pub(crate) fn scroll_viewport(&mut self, pixels: f32) {
        if self.tab == Tab::Chat && self.approval().is_none() && self.elicitation().is_none() {
            let viewport = self.viewport.h;
            if let Some(session) = self.current_mut() {
                session.transcript.scroll(pixels, viewport);
                if session.transcript.anchor.is_some() {
                    session.flush_stream();
                }
            }
        } else {
            self.scroll = (self.scroll + pixels).clamp(0.0, self.max_scroll);
        }
    }

    pub(crate) fn older(&self) -> Option<bool> {
        let session = self.current()?;
        session.older_cursor.as_ref()?;
        (session.loaded && session.transcript.cards.len() < MAX_CARDS)
            .then_some(session.older_request.is_none())
    }

    pub(crate) fn load_older(&mut self) {
        if self.older() != Some(true) {
            return;
        }
        let Some(session) = self.current() else {
            return;
        };
        let Some(cursor) = session.older_cursor.clone() else {
            return;
        };
        let command = Command::Older {
            session: session.session.id.clone(),
            cursor,
        };
        if let Some(id) = self.submit(command) {
            let viewport = self.viewport.h;
            let session = self.current_mut().expect("selected session");
            session.older_request = Some(id);
            if session.transcript.anchor.is_none() {
                let (row, offset) = session.transcript.bottom(viewport);
                session.transcript.anchor = Some((session.transcript.first + row, offset));
            }
        }
    }

    pub(crate) fn new_conversation(&mut self, send: bool) {
        self.remember_active_preferences();
        if self.connection == Connection::Ready
            && self.opening.is_none()
            && let Some(id) = self.submit(Command::NewSession)
        {
            self.opening = Some(Opening {
                request: id,
                send,
                is_new: true,
            });
        }
    }

    pub(crate) fn queued(&self) -> impl Iterator<Item = &QueuedMessage> {
        self.current()
            .into_iter()
            .flat_map(|session| session.queue.iter())
    }

    pub(crate) fn editing_queue(&self) -> bool {
        self.current()
            .is_some_and(|session| session.editing.is_some())
    }

    pub(crate) fn draft_message(&self) -> QueuedMessage {
        QueuedMessage {
            text: self.field.text().to_owned(),
            attachments: self.attachments.clone(),
            images: self.images.clone(),
        }
    }

    pub(crate) fn put_draft(&mut self, draft: QueuedMessage) {
        self.field.set_text(&draft.text);
        self.attachments = draft.attachments;
        self.images = draft.images;
    }

    pub(crate) fn enqueue(&mut self) {
        if !self.can_send() {
            return;
        }
        let draft = self.draft_message();
        let Some(session) = self.current_mut() else {
            return;
        };
        if let Some((index, previous)) = session.editing.take() {
            session.queue.insert(index.min(session.queue.len()), draft);
            self.put_draft(previous);
        } else {
            session.queue.push_back(draft);
            self.field.set_text("");
            self.attachments.clear();
            self.images.clear();
        }
    }

    pub(crate) fn send_queued(&mut self, session_id: &str, index: usize, immediate: bool) {
        let Some(session) = self.conversations.get(session_id) else {
            return;
        };
        if self.connection != Connection::Ready
            || !session.loaded
            || session.send_request.is_some()
            || session.stop_request.is_some()
            || self
                .approvals
                .iter()
                .any(|approval| approval.turn.session == session_id)
            || (session.running.is_some() && (!immediate || !self.supports_steer()))
        {
            return;
        }
        let Some(draft) = session.queue.get(index).cloned() else {
            return;
        };
        let mut prompt = draft.text.clone();
        for attachment in &draft.attachments {
            attachment.append_to(&mut prompt);
        }
        let images: Vec<_> = draft.images.iter().map(|image| image.png.clone()).collect();
        let steer = session.running.is_some();
        let command = if let Some(turn) = session.running.clone() {
            Command::Steer {
                turn,
                text: prompt,
                images,
            }
        } else {
            Command::Send {
                session: session_id.to_owned(),
                text: prompt,
                images,
                model: self.model_for(Some(session)).map(|model| model.id.clone()),
                effort: self.effort_for(Some(session)).map(str::to_owned),
                permissions: self.permissions,
                plan_mode: self.capabilities.plan_mode && session.plan_mode,
            }
        };
        if let Some(id) = self.submit(command) {
            let session = self
                .conversations
                .get_mut(session_id)
                .expect("queued session");
            session.queue.remove(index);
            session.send_request = Some(Submission {
                queued: true,
                id,
                steer,
                text: draft.text,
                attachments: draft.attachments,
                images: draft.images,
            });
        }
    }

    pub(crate) fn send(&mut self) {
        if !self.can_send() {
            return;
        }
        if self.workspace_prompt.is_some() {
            return;
        }
        if self.needs_workspace_prompt() {
            self.workspace_prompt = Some(WorkspacePrompt { scroll: 0 });
            return;
        }
        let Some(session) = self.current() else {
            self.new_conversation(true);
            return;
        };
        let text = self.field.text().to_owned();
        let mut prompt = text.clone();
        for attachment in &self.attachments {
            attachment.append_to(&mut prompt);
        }
        if !session.loaded {
            return;
        }
        let attachments = self.attachments.clone();
        let images = self.images.clone();
        let pngs: Vec<_> = images.iter().map(|image| image.png.clone()).collect();
        let steer = session.running.is_some();
        let command = if let Some(turn) = session.running.clone() {
            Command::Steer {
                turn,
                text: prompt,
                images: pngs,
            }
        } else {
            Command::Send {
                session: session.session.id.clone(),
                text: prompt,
                images: pngs,
                model: self.model().map(|model| model.id.clone()),
                effort: self.effort().map(str::to_owned),
                permissions: self.permissions,
                plan_mode: self.capabilities.plan_mode && self.plan_mode(),
            }
        };
        if let Some(id) = self.submit(command) {
            let session = self.current_mut().expect("selected session");
            session.flush_stream();
            session.transcript.reset_follow_state();
            if !steer {
                session.timing = None;
            }
            session.send_request = Some(Submission {
                queued: false,
                id,
                steer,
                text,
                attachments,
                images,
            });
            self.show_tab(Tab::Chat);
        }
    }

    pub(crate) fn acknowledge_submission(&mut self, session_id: &str, request: u64, steer: bool) {
        let Some(session) = self.conversations.get_mut(session_id) else {
            return;
        };
        if !session
            .send_request
            .as_ref()
            .is_some_and(|sent| sent.id == request && sent.steer == steer)
        {
            return;
        }
        let sent = session.send_request.take().expect("matching submission");
        self.seed_title(session_id, &sent.text);
        if sent.queued {
            return;
        }
        let session = self
            .conversations
            .get_mut(session_id)
            .expect("matching session");
        let (field, attachments, images) = if self.selected.as_deref() == Some(session_id) {
            (&mut self.field, &mut self.attachments, &mut self.images)
        } else {
            (
                &mut session.draft,
                &mut session.attachments,
                &mut session.images,
            )
        };
        field.remember_text(&sent.text);
        if field.text() == sent.text {
            field.set_text("");
        }
        attachments.retain(|current| {
            !sent
                .attachments
                .iter()
                .any(|sent| std::rc::Rc::ptr_eq(sent, current))
        });
        images.retain(|current| {
            !sent
                .images
                .iter()
                .any(|sent| std::rc::Rc::ptr_eq(sent, current))
        });
    }

    pub(crate) fn stop(&mut self) {
        let Some(turn) = self.current().and_then(|s| s.running.clone()) else {
            return;
        };
        if self.can_stop()
            && let Some(id) = self.submit(Command::Stop(turn))
        {
            self.current_mut().expect("selected session").stop_request = Some(id);
        }
    }

    pub(crate) fn flush_all_streams(&mut self) {
        for session in self.conversations.values_mut() {
            session.flush_stream();
            session.transcript.reset_follow_state();
        }
    }

    #[cfg(test)]
    pub(crate) fn event(&mut self, event: Event) {
        self.ingest_event(event, false);
    }

    pub(crate) fn completion_notice(&self, event: &Event, pane_focused: bool) -> Option<String> {
        let Event::TurnEnded(turn, TurnStatus::Completed) = event else {
            return None;
        };
        let conversation = self.conversations.get(&turn.session)?;
        if conversation.running.as_ref() != Some(turn)
            || (pane_focused
                && self.shown
                && self.tab == Tab::Chat
                && self.selected.as_deref() == Some(turn.session.as_str()))
        {
            return None;
        }
        let title = conversation.session.title.trim();
        let title = if title.is_empty() {
            winc_agent::prefix(&turn.session, 8)
        } else {
            winc_agent::prefix(title, 160)
        };
        Some(t!("agent-notification-completed-body", session = title))
    }
}

pub(crate) fn append(target: &mut String, text: &str, limit: usize) {
    target.push_str(winc_agent::prefix(text, limit.saturating_sub(target.len())));
}

pub(crate) fn worktree_head_label(wt: &winc_editor::git::Worktree) -> Option<String> {
    match wt.head.as_ref()? {
        winc_editor::git::Head::Branch(name) => Some(name.clone()),
        winc_editor::git::Head::Detached(oid) => {
            Some(t!("agent-worktree-detached", oid = oid.as_str()))
        }
    }
}

pub(crate) fn next_agent_worktree_branch(
    branches: &[winc_editor::git::Branch],
    worktrees: &[winc_editor::git::Worktree],
) -> String {
    let mut index = 1usize;
    loop {
        let candidate = format!("agent-{index}");
        let taken_branch = branches.iter().any(|b| !b.remote && b.name == candidate);
        let taken_tree = worktrees
            .iter()
            .any(|w| w.branch() == Some(candidate.as_str()));
        if !taken_branch && !taken_tree {
            return candidate;
        }
        index += 1;
    }
}

pub(crate) fn failure(backend: Backend, error: Failure) -> String {
    match error {
        Failure::ExecutableNotFound => match backend {
            Backend::Codex => t!("agent-no-executable").into(),
            Backend::Claude => t!("agent-no-claude").into(),
            Backend::Antigravity => t!("agent-no-antigravity").into(),
        },
        Failure::Workspace => t!("agent-no-workspace").into(),
        Failure::Start | Failure::Exited => t!("agent-disconnected").into(),
        Failure::Protocol => t!("agent-protocol").into(),
        Failure::Timeout => t!("agent-timeout").into(),
        Failure::Rejected(code) => t!("agent-rejected", code = code),
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
