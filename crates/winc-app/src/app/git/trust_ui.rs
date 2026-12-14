//! Review repository risks and continue foreground writes that stopped at the trust check.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use winc_editor::DocumentId;
use winc_editor::git::{CommitOptions, Git, Risks, WriteContext};
use winc_i18n::t;

use crate::app::{AlertButton, App, Focus, NoticeAction, NoticeKey, NoticeKind, UserEvent};

pub(super) enum Write {
    Stage(PathBuf),
    Commit {
        message: String,
        options: CommitOptions,
        picked: Option<Box<super::commit::PickedCommit>>,
        indent_heuristic: bool,
    },
}

impl Write {
    pub(super) fn paths(&self) -> Vec<PathBuf> {
        match self {
            Self::Stage(path) => vec![path.clone()],
            Self::Commit { picked, .. } => {
                picked.as_ref().map_or_else(Vec::new, |plan| plan.paths())
            }
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Stage(path) => t!("git-trust-stage", file = winc_editor::display_name(path)),
            Self::Commit { message, .. } => {
                let subject = message.lines().next().unwrap_or_default();
                t!("git-trust-commit", subject = subject)
            }
        }
    }
}

pub(super) struct BlockedWrite {
    pub write: Write,
    pub context: Option<WriteContext>,
}

impl BlockedWrite {
    pub(super) fn new(git: &Git, root: &Path, write: Write) -> Self {
        let context = git.write_context(root, &write.paths());
        Self { write, context }
    }
}

struct Prompt {
    root: PathBuf,
    risks: Arc<Risks>,
    blocked: Option<BlockedWrite>,
    details: Option<DocumentId>,
    focus: Focus,
}

#[derive(Default)]
pub(super) struct TrustUi {
    prompt: Option<Prompt>,
    sequence: u64,
    checking: bool,
    pub(super) repo_epoch: u64,
}

impl App {
    pub(in crate::app) fn check_git_trust(&mut self) {
        self.git.trust_due = false;
        if self.git.trust_ui.prompt.is_some()
            || self.git.commit.pending()
            || self.git.commit.staging_active()
        {
            return;
        }
        let (Some(root), Some(git)) = (self.git.root.clone(), self.git.tool.get()) else {
            return;
        };
        let Some(risks) = git.known_untrusted(&root) else {
            return;
        };
        if !risks.unreadable && self.state.trusted_repo(&root) == Some(risks.fingerprint) {
            git.trust(&root, risks.fingerprint);
            return;
        }
        if !self
            .git
            .asked_trust
            .contains(&(root.clone(), risks.fingerprint))
        {
            self.start_git_trust(root, risks, None);
        }
    }

    pub(in crate::app) fn git_trust_due(&self) -> bool {
        self.git.trust_due && self.overlays.alert.is_none()
    }

    pub(in crate::app) fn git_trust_action(&self, root: Option<&Path>) -> Option<NoticeAction> {
        let root = root?;
        self.git.tool.get()?.known_untrusted(root)?;
        Some(NoticeAction::TrustGitRepository(root.to_path_buf()))
    }

    pub(in crate::app) fn review_git_trust(&mut self, root: &Path) {
        if self
            .git
            .trust_ui
            .prompt
            .as_ref()
            .is_some_and(|prompt| prompt.root == root)
        {
            self.return_to_git_trust(self.git.trust_ui.sequence);
        } else if self.git.trust_ui.prompt.is_none()
            && let Some(risks) = self
                .git
                .tool
                .get()
                .and_then(|git| git.known_untrusted(root))
        {
            self.start_git_trust(root.to_path_buf(), risks, None);
        }
    }

    pub(super) fn git_write_blocked(
        &mut self,
        root: PathBuf,
        risks: Arc<Risks>,
        write: BlockedWrite,
    ) {
        if let Some(prompt) = &self.git.trust_ui.prompt {
            if prompt.blocked.is_some() {
                self.abort_trust_write(&write.write);
                self.notify_with(
                    NoticeKind::Info,
                    t!("git-trust-operation-pending"),
                    NoticeAction::ReturnToGitTrust(self.git.trust_ui.sequence),
                );
                return;
            }
            self.close_git_trust();
        }
        self.start_git_trust(root, risks, Some(write));
    }

    fn start_git_trust(&mut self, root: PathBuf, risks: Arc<Risks>, blocked: Option<BlockedWrite>) {
        self.git.trust_ui.sequence += 1;
        self.git.trust_ui.prompt = Some(Prompt {
            root,
            risks,
            blocked,
            details: None,
            focus: self.focus,
        });
        self.show_git_trust();
    }

    fn show_git_trust(&mut self) {
        self.git.trust_due = false;
        let Some(prompt) = &self.git.trust_ui.prompt else {
            return;
        };
        if self.git.trust_ui.checking {
            return;
        }
        if self.overlays.alert.is_some() {
            self.git.trust_due = true;
            return;
        }
        let risks = &prompt.risks;
        let name = winc_editor::display_name(&prompt.root);
        let path = full_path(&prompt.root);
        let mut detail = t!("git-trust-confirm-detail", path = path);
        if let Some(blocked) = &prompt.blocked {
            detail.push_str("\n\n");
            detail.push_str(&blocked.write.label());
            if blocked.context.is_none() {
                detail.push('\n');
                detail.push_str(t!("git-trust-context-unavailable-prompt"));
            }
        }
        detail.push('\n');
        const SHOWN: usize = 5;
        for item in risks.items.iter().take(SHOWN) {
            // Keep the modal compact. Full values are available in the details tab.
            let label: String = item
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(100)
                .collect();
            detail.push_str("\n· ");
            detail.push_str(&label);
        }
        if risks.items.len() > SHOWN {
            detail.push('\n');
            detail.push_str(&t!("git-trust-more", count = risks.items.len()));
        }
        let mut buttons = vec![
            AlertButton::safe_default(t!("common-cancel")),
            AlertButton::new(t!("git-trust-details")),
        ];
        if risks.unreadable {
            detail.push_str("\n\n");
            detail.push_str(t!("git-trust-config-unreadable"));
        } else {
            let label = if prompt
                .blocked
                .as_ref()
                .is_some_and(|blocked| blocked.context.is_some())
            {
                t!("git-trust-continue")
            } else {
                t!("git-trust-allow")
            };
            buttons.push(AlertButton::new(label));
        }
        let key = (prompt.root.clone(), risks.fingerprint);
        let sequence = self.git.trust_ui.sequence;
        let shown = self.show_in_app_alert(
            &t!("git-trust-confirm", name = name),
            &detail,
            buttons,
            None,
            false,
            move |choice, _| Some(UserEvent::GitTrust(sequence, choice)),
        );
        if shown {
            self.git.asked_trust.insert(key);
        }
    }

    pub(in crate::app) fn retry_git_trust(&mut self) {
        self.show_git_trust();
    }

    pub(in crate::app) fn answer_git_trust(&mut self, sequence: u64, choice: usize) {
        if sequence != self.git.trust_ui.sequence {
            return;
        }
        let Some(prompt) = &self.git.trust_ui.prompt else {
            return;
        };
        match choice {
            1 => self.show_git_trust_details(),
            2 if !prompt.risks.unreadable => {
                let root = prompt.root.clone();
                self.git.trust_ui.checking = true;
                self.verify_git_trust(sequence, root);
            }
            _ => {
                if let Some(prompt) = self.close_git_trust()
                    && let Some(blocked) = prompt.blocked
                {
                    self.abort_trust_write(&blocked.write);
                }
            }
        }
    }

    fn show_git_trust_details(&mut self) {
        let Some(prompt) = &mut self.git.trust_ui.prompt else {
            return;
        };
        let path = full_path(&prompt.root);
        let mut text = format!("{path}\n\n{}\n", prompt.risks.items.join("\n"));
        for hook in &prompt.risks.hooks {
            text.push_str("\n\n");
            text.push_str(&full_path(&hook.path));
            text.push_str("\n\n");
            text.push_str(
                hook.preview
                    .as_deref()
                    .unwrap_or_else(|| t!("git-trust-preview-unavailable")),
            );
        }
        prompt.details = Some(self.editor.show_output_at(
            prompt.details,
            t!("git-trust-details-title"),
            &text,
        ));
        self.set_focus(Focus::Editor);
        self.relayout();
        self.ensure_caret_visible();
        self.pin_notice(
            NoticeKey::GitTrust,
            t!("git-trust-reviewing"),
            NoticeAction::ReturnToGitTrust(self.git.trust_ui.sequence),
        );
    }

    pub(in crate::app) fn return_to_git_trust(&mut self, sequence: u64) {
        if sequence == self.git.trust_ui.sequence {
            self.show_git_trust();
        }
    }

    pub(in crate::app) fn git_trust_details_closed(&mut self, ids: &[DocumentId]) {
        if let Some(prompt) = &mut self.git.trust_ui.prompt
            && prompt
                .details
                .is_some_and(|id| ids.contains(&id) && self.editor.index_of(id).is_none())
        {
            prompt.details = None;
            let focus = prompt.focus;
            self.set_focus(focus);
            self.dismiss_notice(NoticeKey::GitTrust);
            self.show_git_trust();
        }
    }

    fn close_git_trust(&mut self) -> Option<Prompt> {
        let prompt = self.git.trust_ui.prompt.take()?;
        self.git.trust_ui.checking = false;
        self.git.trust_due = false;
        self.dismiss_notice(NoticeKey::GitTrust);
        if let Some(id) = prompt.details {
            self.discard_tab(id);
            self.set_focus(prompt.focus);
            self.relayout();
            self.request_redraw();
        }
        Some(prompt)
    }

    pub(super) fn git_trust_root_changed(&mut self) {
        self.close_git_trust();
        self.git.trust_ui.sequence += 1;
        self.git.trust_ui.repo_epoch += 1;
    }

    pub(super) fn git_trust_verified(&mut self, sequence: u64, result: Result<Arc<Risks>, String>) {
        if sequence != self.git.trust_ui.sequence {
            return;
        }
        let Some(mut prompt) = self.close_git_trust() else {
            return;
        };
        let risks = match result {
            Ok(risks) if !risks.unreadable => risks,
            result => {
                if let Some(blocked) = prompt.blocked {
                    self.abort_trust_write(&blocked.write);
                }
                let error = result
                    .err()
                    .unwrap_or_else(|| t!("git-trust-config-unreadable").to_owned());
                self.notify(NoticeKind::Error, error);
                return;
            }
        };
        if risks.fingerprint != prompt.risks.fingerprint && !risks.is_empty() {
            self.notify(NoticeKind::Info, t!("git-trust-risks-changed"));
            self.start_git_trust(prompt.root, risks, prompt.blocked);
            return;
        }
        if !risks.is_empty() {
            let granted_at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs() as i64);
            let repo = winc_config::TrustedRepo {
                root: prompt.root.clone(),
                fingerprint: risks.fingerprint,
                granted_at: Some(granted_at),
            };
            self.update_state(move |state| state.trust_repo(repo));
            self.sync_git_trust_records();
        }
        if let Some(blocked) = prompt.blocked.take() {
            self.resume_trust_write(&prompt.root, blocked, risks.fingerprint);
        } else {
            self.git_refresh();
        }
    }

    pub(in crate::app) fn sync_git_trust_records(&self) {
        self.git.tool.set_policy(
            self.config.git_trust_all_repositories == Some(true),
            self.config.remote_git_identity == Some(true),
            self.state
                .trusted_repos()
                .map(|repo| (repo.root.clone(), repo.fingerprint))
                .collect(),
        );
    }

    pub(in crate::app) fn git_trust_all_changed(&mut self) {
        self.sync_git_trust_records();
        self.git_refresh();
    }

    pub(in crate::app) fn show_git_trust_records(&mut self, page: usize) {
        let records: Vec<_> = self.state.trusted_repos().collect();
        let count = records.len();
        let page = page.min(count.saturating_sub(1));
        let mut buttons = vec![AlertButton::safe_default(t!("common-close"))];
        let mut detail = t!("git-trust-records-empty").to_owned();
        let mut root = None;
        if let Some(repo) = records.get(page) {
            let date = repo
                .granted_at
                .map(|secs| {
                    let (year, month, day, hour, minute, _) = crate::system::local_time_at(secs);
                    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
                })
                .unwrap_or_else(|| t!("git-trust-time-unknown").to_owned());
            let path = full_path(&repo.root);
            detail = t!(
                "git-trust-record",
                page = page + 1,
                count = count,
                path = path,
                date = date
            );
            root = Some(repo.root.clone());
            buttons.push(AlertButton::new(t!("git-trust-revoke")));
            buttons.push(AlertButton::new(t!("git-trust-clear")));
            if count > 1 {
                buttons.push(AlertButton::new(t!("git-trust-next")));
            }
        }
        if self.config.git_trust_all_repositories == Some(true) {
            detail.push_str("\n\n");
            detail.push_str(t!("git-trust-global-active"));
        }
        self.show_in_app_alert(
            t!("git-trust-records"),
            &detail,
            buttons,
            None,
            false,
            move |choice, _| Some(UserEvent::GitTrustRecords(page, choice, root.clone())),
        );
    }

    pub(in crate::app) fn git_trust_records_action(
        &mut self,
        page: usize,
        choice: usize,
        root: Option<PathBuf>,
    ) {
        match choice {
            1 => {
                if let Some(root) = root {
                    self.update_state(move |state| state.revoke_repo(&root));
                }
            }
            2 => {
                let buttons = vec![
                    AlertButton::safe_default(t!("common-cancel")),
                    AlertButton::destructive(t!("git-trust-clear")),
                ];
                self.show_in_app_alert(
                    t!("git-trust-clear-confirm"),
                    "",
                    buttons,
                    None,
                    false,
                    move |choice, _| Some(UserEvent::GitTrustRecords(page, 4 + choice, None)),
                );
                return;
            }
            3 => {
                let next = page + 1;
                self.show_git_trust_records(if next < self.state.trusted_repos().count() {
                    next
                } else {
                    0
                });
                return;
            }
            4 => {
                self.show_git_trust_records(page);
                return;
            }
            5 => self.update_state(winc_config::State::clear_trusted_repos),
            _ => return,
        }
        self.sync_git_trust_records();
        self.show_git_trust_records(page);
        self.git_refresh();
    }
}

fn full_path(path: &Path) -> String {
    winc_backend::display(path).unwrap_or_else(|| path.display().to_string())
}
