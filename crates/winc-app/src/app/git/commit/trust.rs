//! Connect deferred trust decisions to the ordinary staging and commit outcomes.

use super::*;
use crate::app::NoticeKind;
use crate::app::git::trust_ui::{BlockedWrite, Write};

#[derive(Clone, Copy)]
pub(super) enum TrustWriteStop {
    ContextUnavailable,
    ContextChanged,
    RisksChanged,
    RisksUnavailable,
}

impl TrustWriteStop {
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::ContextUnavailable => t!("git-trust-context-unavailable"),
            Self::ContextChanged => t!("git-trust-context-changed"),
            Self::RisksChanged => t!("git-trust-risks-changed-during-resume"),
            Self::RisksUnavailable => t!("git-trust-config-unreadable"),
        }
    }
}

impl App {
    pub(in crate::app::git) fn verify_git_trust(&mut self, sequence: u64, root: PathBuf) {
        let sender = self.git.commit.results.0.clone();
        self.spawn_git(UserEvent::GitCommit, move |git| {
            let result = git
                .as_ref()
                .map_err(unusable)
                .and_then(|git| git.inspect(&root));
            let _ = sender.send(Outcome::TrustVerified(sequence, result));
        });
    }

    pub(in crate::app::git) fn abort_trust_write(&mut self, write: &Write) {
        match write {
            Write::Stage(_) => {
                self.git.commit.staging_running = false;
                self.git.commit.staging_queue.clear();
                self.git.commit.commit_queued = false;
                self.git.commit.index.clear();
            }
            Write::Commit { .. } => self.git.commit.busy = false,
        }
        self.git.commit.drop_push_intent();
        self.git_refresh();
    }

    pub(in crate::app::git) fn resume_trust_write(
        &mut self,
        root: &Path,
        blocked: BlockedWrite,
        fingerprint: u64,
    ) {
        if self.git.root.as_deref() != Some(root) {
            return;
        }
        let BlockedWrite { write, context } = blocked;
        let same_intent = match &write {
            Write::Stage(_) => {
                self.git.commit.staging_running
                    && !self.git.commit.commit_queued
                    && self.git.commit.staging_queue.is_empty()
            }
            Write::Commit {
                message,
                options,
                picked,
                indent_heuristic,
            } => {
                self.git.commit.busy
                    && self.git.commit.commit_message() == *message
                    && self.git.commit.amend == options.amend
                    && self.git.commit.no_verify == options.no_verify
                    && self.commit_signs_off() == options.sign_off
                    && self.git.commit.staging() == picked.is_none()
                    && picked.as_ref().is_none_or(|plan| {
                        self.editor.diff_indent_heuristic == *indent_heuristic
                            && self
                                .git
                                .status
                                .as_ref()
                                .is_some_and(|status| self.picked_commit_plan(status) == **plan)
                    })
            }
        };
        let context = match context {
            Some(context) if same_intent => context,
            context => {
                let reason = if context.is_none() {
                    TrustWriteStop::ContextUnavailable
                } else {
                    TrustWriteStop::ContextChanged
                };
                self.abort_trust_write(&write);
                self.notify(NoticeKind::Info, reason.message());
                return;
            }
        };
        let sender = self.git.commit.results.0.clone();
        let epoch = self.git.trust_ui.repo_epoch;
        self.run_git_job(move |git, root| {
            let recheck = |git: &Git| {
                match git.write_context(root, &write.paths()) {
                    None => return Err(TrustWriteStop::ContextUnavailable),
                    Some(latest) if latest != context => {
                        return Err(TrustWriteStop::ContextChanged);
                    }
                    Some(_) => {}
                }
                let risks = git
                    .inspect(root)
                    .map_err(|_| TrustWriteStop::RisksUnavailable)?;
                if risks.unreadable {
                    return Err(TrustWriteStop::RisksUnavailable);
                }
                if risks.fingerprint != fingerprint || !git.allows_risks(root, &risks) {
                    return Err(TrustWriteStop::RisksChanged);
                }
                Ok(())
            };
            if let Ok(git) = git.as_ref()
                && let Err(reason) = recheck(git)
            {
                let _ = sender.send(Outcome::TrustWriteStopped(
                    root.to_owned(),
                    epoch,
                    write,
                    reason,
                ));
                return;
            }
            let outcome = match write {
                Write::Stage(path) => {
                    let result = git.and_then(|git| git.stage(root, &[path]).map(drop));
                    Outcome::Staged(result, root.to_owned())
                }
                Write::Commit {
                    message,
                    options,
                    picked,
                    indent_heuristic,
                } => {
                    let result = git.and_then(|git| match picked {
                        Some(plan) => super::picks::write_picked(
                            git,
                            root,
                            (&message, options),
                            &plan,
                            false,
                            indent_heuristic,
                        ),
                        None => git.commit_with(root, &message, options),
                    });
                    Outcome::Committed(result, message, root.to_owned())
                }
            };
            let _ = sender.send(outcome);
        });
    }
}
