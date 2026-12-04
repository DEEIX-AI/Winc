//! 修复期间的提交范围与失败确认。

use std::sync::Arc;

use super::*;
use crate::app::{AlertButton, NoticeKind};

/// 修复开始后，勾选范围与编辑器内容必须仍适用于同一次提交。
pub(super) struct Scope {
    head: Option<Head>,
    oid: Option<String>,
    operation: Option<Operation>,
    staging: bool,
    amend: bool,
    show_others: bool,
    picks: u64,
    other_checked: HashSet<PathBuf>,
    other_skipped: HashMap<PathBuf, Vec<Skip>>,
    paths: HashSet<PathBuf>,
}

impl CommitState {
    pub(super) fn clear_file_checks(&mut self) {
        self.prepared_files = None;
        self.fix_scope = None;
    }
}

impl App {
    /// 校验提交信息后才允许修复工具改写文件。继续变基使用原来的提交信息。
    pub(super) fn prepare_fix_first(&mut self) -> bool {
        let Some(status) = self.git.status.as_ref() else {
            return false;
        };
        if self.git.commit.message.text().trim().is_empty()
            && status.operation != Some(Operation::Rebase)
        {
            self.flash(t!("git-commit-message-required"));
            self.focus = Focus::CommitMessage;
            return true;
        }
        self.prepare_commit_files(Task::Fix)
    }

    pub(super) fn remember_fix_scope(&mut self) {
        let Some(status) = self.git.status.as_ref() else {
            return;
        };
        let commit = &self.git.commit;
        self.git.commit.fix_scope = Some(Scope {
            head: status.head.clone(),
            oid: status.oid.clone(),
            operation: status.operation,
            staging: commit.staging(),
            amend: commit.amend,
            show_others: self.commit_shows_others(),
            picks: commit.picks.version(),
            other_checked: commit.other_checked.clone(),
            other_skipped: commit.other_skipped.clone(),
            paths: self
                .commit_prepare_paths(Task::Fix)
                .into_iter()
                .map(|(path, _)| path)
                .collect(),
        });
    }

    /// 选择变了或有新的未保存修改时停止这次提交，避免提交尚未检查的新内容。
    pub(super) fn commit_fix_scope_valid(&mut self) -> bool {
        let commit = &self.git.commit;
        let Some(scope) = commit.fix_scope.as_ref() else {
            return true;
        };
        let same_head = self.git.status.as_ref().is_some_and(|status| {
            status.head == scope.head
                && status.oid == scope.oid
                && status.operation == scope.operation
        });
        let dirty = !scope.staging
            && self.editor.documents.iter().any(|doc| {
                doc.is_dirty()
                    && doc
                        .path
                        .as_ref()
                        .is_some_and(|path| scope.paths.contains(path))
            });
        let new_paths = self
            .commit_prepare_paths(Task::Fix)
            .iter()
            .any(|(path, _)| !scope.paths.contains(path));
        if same_head
            && !dirty
            && !new_paths
            && scope.staging == commit.staging()
            && scope.amend == commit.amend
            && scope.show_others == self.commit_shows_others()
            && scope.picks == commit.picks.version()
            && scope.other_checked == commit.other_checked
            && scope.other_skipped == commit.other_skipped
            && !commit.staging_active()
            && !commit.other_staging_active()
        {
            return true;
        }
        self.git.commit.clear_file_checks();
        self.git.commit.todo_passed = false;
        self.notify(NoticeKind::Warning, t!("git-commit-fix-scope-changed"));
        false
    }

    /// 一次只列出一页，文件多时也能看到确认和取消按钮。
    pub(in crate::app) fn show_commit_fix_failures(
        &mut self,
        root: PathBuf,
        failed: Arc<[PathBuf]>,
        offset: usize,
    ) {
        if self.git.root.as_ref() != Some(&root) {
            return;
        }
        const PAGE_SIZE: usize = 4;
        let message = t!("git-commit-fix-failed", count = failed.len());
        let end = (offset + PAGE_SIZE).min(failed.len());
        let base = self.editor.root().unwrap_or(&root);
        let detail = failed[offset..end]
            .iter()
            .map(|path| {
                path.strip_prefix(base)
                    .unwrap_or(path)
                    .display()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut buttons = vec![
            AlertButton::destructive(t!("git-commit-todo-confirm-button")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        if failed.len() > PAGE_SIZE {
            buttons.push(AlertButton::new(t!("git-commit-fix-more-files")));
        }
        let next = if end < failed.len() { end } else { 0 };
        self.git.commit.check_asked =
            self.show_alert(&message, &detail, buttons, None, move |choice, _| {
                Some(match choice {
                    2 => UserEvent::GitCommitFixMore(root.clone(), failed.clone(), next),
                    _ => UserEvent::GitCommitFix(root.clone(), choice == 0),
                })
            });
        if !self.git.commit.check_asked {
            self.git.commit.clear_file_checks();
            self.git.commit.drop_push_intent();
        }
    }

    /// 修复失败后继续提交，或取消这次提交。
    pub(in crate::app) fn commit_fix_confirmed(&mut self, root: &Path, ok: bool) {
        if self.git.root.as_deref() != Some(root) || !self.git.commit.check_asked {
            return;
        }
        self.git.commit.check_asked = false;
        if ok {
            self.git.commit.prepared_files = Some(Task::Fix);
            self.git_commit_resumed();
        } else {
            self.git.commit.clear_file_checks();
            self.git.commit.drop_push_intent();
        }
    }

    /// 打开或关闭提交前修复（提交按钮的菜单）。
    pub(super) fn toggle_commit_fix(&mut self) {
        self.update_state(|state| state.commit_fix = !state.commit_fix);
    }
}
