use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use winc_editor::git::Change;

use super::GitState;

#[derive(Default)]
pub(super) struct OtherRepositoryMarks {
    built_for_summaries_version_and_root: RefCell<Option<(u64, Option<PathBuf>)>>,
    marks: RefCell<HashMap<PathBuf, Change>>,
}

impl GitState {
    /// 返回文件树中 `path` 显示的状态。
    pub fn change_of(&self, path: &Path) -> Option<Change> {
        (self.decorations.get(path).copied()).or_else(|| self.change_in_other_repositories_of(path))
    }

    /// `path` 是否被 Git 忽略：`path` 本身或任一上级目录位于最近一次状态的忽略列表中。
    pub fn is_ignored(&self, path: &Path) -> bool {
        if self.ignored_paths.is_empty() {
            return false;
        }
        let root = self.root.as_deref();
        path.ancestors()
            .take_while(|p| Some(*p) != root)
            .any(|p| self.ignored_paths.contains(p))
    }

    pub(super) fn change_in_other_repositories_of(&self, path: &Path) -> Option<Change> {
        self.root.as_ref()?;
        let version = self.summaries_version();
        let cache = &self.other_repository_marks;
        let fresh = (cache.built_for_summaries_version_and_root.borrow().as_ref())
            .is_some_and(|(v, root)| *v == version && *root == self.root);
        if !fresh {
            *cache.marks.borrow_mut() = self.merge_marks_of_other_repositories();
            *cache.built_for_summaries_version_and_root.borrow_mut() =
                Some((version, self.root.clone()));
        }
        cache.marks.borrow().get(path).copied()
    }

    pub(super) fn paths_touch_another_repository(&self, paths: &[PathBuf], root: &Path) -> bool {
        paths
            .iter()
            .any(|p| (self.repositories.iter()).any(|repo| repo != root && p.starts_with(repo)))
    }

    fn merge_marks_of_other_repositories(&self) -> HashMap<PathBuf, Change> {
        let summaries = self
            .summaries
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut merged = HashMap::new();
        let others = summaries
            .iter()
            .filter(|(root, _)| Some(*root) != self.root.as_ref());
        for (root, status) in others {
            for (path, change) in status.decorations(root) {
                let slot = merged.entry(path).or_insert(change);
                *slot = (*slot).max(change);
            }
        }
        merged
    }
}
