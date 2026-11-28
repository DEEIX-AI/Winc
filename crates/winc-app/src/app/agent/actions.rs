//! High-level Agent workflow actions: Context Compaction, Plan Mode, and Code Review (P0-2 & P0-3).

use winc_agent::ReviewTarget;

use super::*;

impl Panel {
    /// Returns whether the connected backend supports toggling Plan Mode.
    pub(crate) fn has_plan_control(&self) -> bool {
        self.capabilities.plan_mode || self.acp_plan_mode_id().is_some()
    }

    /// Returns whether Plan Mode is currently active for the selected conversation.
    pub(crate) fn plan_mode(&self) -> bool {
        if self.capabilities.plan_mode {
            return self
                .current()
                .map_or(self.default_plan_mode, |session| session.plan_mode);
        }
        self.current_mode()
            .is_some_and(is_plan_mode_option)
    }

    /// Explicitly sets Plan Mode on or off when supported by the backend.
    pub(super) fn set_plan_mode(&mut self, next: bool) -> bool {
        if self.capabilities.plan_mode {
            self.default_plan_mode = next;
            if let Some(session) = self.current_mut() {
                session.plan_mode = next;
            }
            return true;
        }
        let Some(plan_id) = self.acp_plan_mode_id().map(str::to_owned) else {
            return false;
        };
        if next == self.plan_mode() {
            return true;
        }
        if !next {
            let fallback = self
                .previous_non_plan_mode
                .clone()
                .filter(|id| self.modes().iter().any(|m| &m.id == id))
                .or_else(|| {
                    self.modes()
                        .iter()
                        .find(|m| !is_plan_mode_option(m))
                        .map(|m| m.id.clone())
                });
            if let Some(mode) = fallback {
                self.choose_mode(mode);
                return true;
            }
            return false;
        }
        if let Some(current) = self.current_mode()
            && !is_plan_mode_option(current)
        {
            self.previous_non_plan_mode = Some(current.id.clone());
        }
        self.choose_mode(plan_id);
        true
    }

    /// Toggles Plan Mode either natively (Codex read-only planning) or via ACP `SetMode`.
    pub(super) fn toggle_plan_mode(&mut self) -> bool {
        let next = !self.plan_mode();
        self.set_plan_mode(next)
    }

    /// Returns whether a context compaction request is currently in flight.
    pub(crate) fn compacting(&self) -> bool {
        self.current()
            .is_some_and(|session| session.compact_request.is_some())
    }

    /// Returns whether `/compact` is available for the active session.
    pub(crate) fn can_compact(&self) -> bool {
        self.connection == Connection::Ready
            && self.current().is_some_and(|session| {
                session.loaded && session.running.is_none() && session.compact_request.is_none()
            })
            && (self.capabilities.compact || self.has_provider_command("compact"))
    }

    /// Triggers context compaction via native RPC (`thread/compact/start`) or ACP `/compact`.
    pub(super) fn compact_session(&mut self) -> bool {
        if !self.can_compact() {
            return false;
        }
        let Some(session) = self.selected.clone() else {
            return false;
        };
        if self.capabilities.compact {
            if let Some(id) = self.submit(Command::Compact(session)) {
                if let Some(conv) = self.current_mut() {
                    conv.compact_request = Some(id);
                }
                return true;
            }
            return false;
        }
        if self.has_provider_command("compact") {
            self.send_slash_prompt("/compact");
            return true;
        }
        false
    }

    /// Returns whether the connected backend supports initiating a code review.
    pub(crate) fn has_review_control(&self) -> bool {
        self.capabilities.review || self.has_provider_command("review")
    }

    /// Returns whether `/review` is available for the active session.
    pub(crate) fn can_review(&self) -> bool {
        self.connection == Connection::Ready
            && self
                .current()
                .is_some_and(|session| session.loaded && session.running.is_none())
            && self.has_review_control()
    }

    /// Starts an inline code review via native RPC (`review/start`) or ACP `/review`.
    pub(super) fn start_review(&mut self, target: ReviewTarget) -> bool {
        self.review_open = false;
        if !self.can_review() {
            return false;
        }
        let Some(session) = self.selected.clone() else {
            return false;
        };
        if self.capabilities.review {
            if self.submit(Command::Review { session, target }).is_some() {
                self.show_tab(Tab::Chat);
                return true;
            }
            return false;
        }
        if self.has_provider_command("review") {
            let prompt = match target {
                ReviewTarget::UncommittedChanges => "/review".to_owned(),
                ReviewTarget::BaseBranch(branch) => {
                    let branch = branch.trim();
                    if branch.is_empty() {
                        return false;
                    }
                    format!("/review base {branch}")
                }
                ReviewTarget::Custom(instructions) => {
                    let extra = instructions.trim();
                    if extra.is_empty() {
                        "/review".to_owned()
                    } else {
                        format!("/review {extra}")
                    }
                }
            };
            self.send_slash_prompt(&prompt);
            return true;
        }
        false
    }

    fn acp_plan_mode_id(&self) -> Option<&str> {
        self.modes()
            .iter()
            .find(|mode| is_plan_mode_option(mode))
            .map(|mode| mode.id.as_str())
    }

    fn has_provider_command(&self, name: &str) -> bool {
        self.commands()
            .iter()
            .any(|cmd| cmd.name.eq_ignore_ascii_case(name))
    }

    fn send_slash_prompt(&mut self, prompt: &str) {
        self.field.set_text(prompt);
        self.field.set_caret(prompt.len(), false);
        self.send();
    }
}

impl App {
    /// Returns candidate base branches (excluding the active branch) for `/review` base-branch diffs.
    pub(crate) fn agent_review_branches(&self, panel: &Panel) -> Vec<String> {
        let active_root = panel
            .selected_worktree
            .as_deref()
            .or(panel.workspace_root.as_deref())
            .or(panel.root.as_deref());
        let current_wt_branch = active_root.and_then(|root| {
            panel
                .worktrees
                .iter()
                .find(|wt| wt.path == root)
                .and_then(|wt| wt.branch())
        });
        let current_git_branch = (self.git.root.as_ref() == panel.git_repo.as_ref())
            .then(|| {
                self.git
                    .branches
                    .iter()
                    .find(|branch| !branch.remote && branch.current)
                    .map(|branch| branch.name.as_str())
            })
            .flatten();
        let current = current_wt_branch.or(current_git_branch);

        let mut candidates: Vec<String> = Vec::new();
        if self.git.root.is_some() && self.git.root == panel.git_repo {
            for branch in &self.git.branches {
                if !branch.remote && Some(branch.name.as_str()) != current {
                    candidates.push(branch.name.clone());
                }
            }
        }
        for wt in &panel.worktrees {
            if let Some(branch) = wt.branch()
                && Some(branch) != current
                && !candidates.iter().any(|existing| existing == branch)
            {
                candidates.push(branch.to_owned());
            }
        }

        let mut ordered = Vec::new();
        for preferred in ["main", "master", "dev", "develop"] {
            if let Some(pos) = candidates.iter().position(|name| name == preferred) {
                ordered.push(candidates.remove(pos));
            }
        }
        for name in candidates {
            if ordered.len() >= 4 {
                break;
            }
            ordered.push(name);
        }
        ordered
    }
}

fn is_plan_mode_option(mode: &ModeOption) -> bool {
    mode.id.eq_ignore_ascii_case("plan") || mode.name.eq_ignore_ascii_case("plan")
}
