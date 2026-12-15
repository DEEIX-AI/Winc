//! 文件树中各仓库的状态与忽略标记：打开的目录里有多个或嵌套的仓库时，每个仓库的文件夹和其中的
//! 文件都按各自所属仓库的状态和忽略规则显示，而不只是当前仓库的。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use winc_editor::git::Change;

use super::GitState;

/// 其他各仓库的忽略路径集合，按仓库根目录索引。
type IgnoredByRepo = HashMap<PathBuf, HashSet<PathBuf>>;

/// 当前仓库以外各仓库的文件树状态与忽略路径，由 [`GitState::summaries`] 换算。
///
/// 绘制文件树时按行查询，换算一次后按状态的版本缓存。
#[derive(Default)]
pub(super) struct OtherMarks {
    /// 换算时的（各仓库状态的版本，当前仓库）；两者之一变了就重新换算。
    built_for: RefCell<Option<(u64, Option<PathBuf>)>>,
    marks: RefCell<HashMap<PathBuf, Change>>,
    /// 其他各仓库各自的忽略路径集合，按仓库根目录索引。
    ignored: RefCell<IgnoredByRepo>,
}

/// `path` 是否位于仓库 `root` 的忽略列表 `ignored` 中（含其任一上级目录，不含 `root` 本身）。
fn path_in_ignored(path: &Path, root: &Path, ignored: &HashSet<PathBuf>) -> bool {
    if ignored.is_empty() {
        return false;
    }
    path.ancestors()
        .take_while(|p| *p != root)
        .any(|p| ignored.contains(p))
}

impl GitState {
    /// 返回文件树中 `path` 显示的状态：当前仓库的，没有时取其他仓库最近一次读到的。
    ///
    /// 当前仓库的文件夹本身（打开的目录里有多个仓库时它也是树中的一行）取其中最显眼的状态，
    /// 与其他仓库的文件夹一致。
    pub fn change_of(&self, path: &Path) -> Option<Change> {
        let own = || {
            let top = || self.decorations.values().max().copied();
            (self.root.as_deref() == Some(path)).then(top).flatten()
        };
        (self.decorations.get(path).copied())
            .or_else(own)
            .or_else(|| self.other_change_of(path))
    }

    /// `path` 是否被所属的 Git 仓库忽略：`path` 本身或任一上级目录（不含仓库根目录本身）位于
    /// 包含 `path` 的最内层已知仓库最近一次状态的忽略列表中。
    ///
    /// 嵌套在其他仓库中的独立仓库以自身为边界，不因外层仓库的 `.gitignore` 忽略它而受影响。
    pub fn is_ignored(&self, path: &Path) -> bool {
        if self.root.is_none() && self.repositories.is_empty() {
            return false;
        }
        self.ensure_other_marks();
        let other = self.other_marks.ignored.borrow();
        let Some(owner) = self.owner_with(path, &other) else {
            return false;
        };
        if self.root.as_deref() == Some(owner) {
            return path_in_ignored(path, owner, &self.ignored_paths);
        }
        other
            .get(owner)
            .is_some_and(|ignored| path_in_ignored(path, owner, ignored))
    }

    /// `paths` 中是否有归属当前仓库 `root` 且未被其忽略的路径。
    pub(in crate::app) fn touches_current_repository(
        &self,
        paths: &[PathBuf],
        root: &Path,
    ) -> bool {
        self.ensure_other_marks();
        let other = self.other_marks.ignored.borrow();
        paths.iter().any(|path| {
            self.owner_with(path, &other) == Some(root)
                && !path_in_ignored(path, root, &self.ignored_paths)
        })
    }

    /// `paths` 中是否有归属当前仓库 `root` 以外的已知仓库且未被其忽略的路径。
    pub(in crate::app) fn touches_other_repository(&self, paths: &[PathBuf], root: &Path) -> bool {
        self.ensure_other_marks();
        let other = self.other_marks.ignored.borrow();
        paths.iter().any(|path| {
            let Some(owner) = self.owner_with(path, &other) else {
                return false;
            };
            owner != root
                && other
                    .get(owner)
                    .is_none_or(|ignored| !path_in_ignored(path, owner, ignored))
        })
    }

    /// 返回包含 `path` 的最内层已知仓库根目录（`repositories`、当前仓库及 `other` 中的位置）。
    fn owner_with<'a>(&'a self, path: &Path, other: &'a IgnoredByRepo) -> Option<&'a Path> {
        self.repositories
            .iter()
            .chain(&self.root)
            .chain(other.keys())
            .filter(|repo| path.starts_with(repo))
            .max_by_key(|repo| repo.as_os_str().len())
            .map(PathBuf::as_path)
    }

    /// 返回 `path` 在当前仓库以外的仓库中的状态。
    fn other_change_of(&self, path: &Path) -> Option<Change> {
        self.root.as_ref()?;
        self.ensure_other_marks();
        self.other_marks.marks.borrow().get(path).copied()
    }

    /// 确保 [`OtherMarks`] 缓存与当前各仓库状态的版本和当前仓库一致。
    fn ensure_other_marks(&self) {
        let version = self.summaries_version();
        let cache = &self.other_marks;
        let fresh = (cache.built_for.borrow().as_ref())
            .is_some_and(|(built, root)| *built == version && *root == self.root);
        if !fresh {
            let (marks, ignored) = self.other_marks();
            *cache.marks.borrow_mut() = marks;
            *cache.ignored.borrow_mut() = ignored;
            *cache.built_for.borrow_mut() = Some((version, self.root.clone()));
        }
    }

    /// 其他各仓库的文件树状态与忽略路径集合；状态含仓库的文件夹本身，同一路径取最显眼的。
    fn other_marks(&self) -> (HashMap<PathBuf, Change>, IgnoredByRepo) {
        let summaries = self
            .summaries
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut merged: HashMap<PathBuf, Change> = HashMap::new();
        let mut ignored: IgnoredByRepo = HashMap::new();
        let others = summaries
            .iter()
            .filter(|(root, _)| Some(*root) != self.root.as_ref());
        for (root, status) in others {
            let marks = status.decorations(root);
            if let Some(&top) = marks.values().max() {
                let slot = merged.entry(root.clone()).or_insert(top);
                *slot = (*slot).max(top);
            }
            for (path, change) in marks {
                let slot = merged.entry(path).or_insert(change);
                *slot = (*slot).max(change);
            }
            ignored.insert(root.clone(), status.ignored.iter().cloned().collect());
        }
        (merged, ignored)
    }
}
