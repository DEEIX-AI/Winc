//! 文件树中其他仓库的状态标记：打开的目录里有多个仓库时，每个仓库的文件夹和其中有变化的文件
//! 都显示各自的状态，而不只是当前仓库的。

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use winc_editor::git::Change;

use super::GitState;

/// 当前仓库以外各仓库的文件树状态，由 [`GitState::summaries`] 换算。
///
/// 绘制文件树时按行查询，换算一次后按状态的版本缓存。
#[derive(Default)]
pub(super) struct OtherMarks {
    /// 换算时的（各仓库状态的版本，当前仓库）；两者之一变了就重新换算。
    built_for: RefCell<Option<(u64, Option<PathBuf>)>>,
    marks: RefCell<HashMap<PathBuf, Change>>,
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

    /// 返回 `path` 在当前仓库以外的仓库中的状态。
    fn other_change_of(&self, path: &Path) -> Option<Change> {
        self.root.as_ref()?;
        let version = self.summaries_version();
        let cache = &self.other_marks;
        let fresh = (cache.built_for.borrow().as_ref())
            .is_some_and(|(built, root)| *built == version && *root == self.root);
        if !fresh {
            *cache.marks.borrow_mut() = self.other_marks();
            *cache.built_for.borrow_mut() = Some((version, self.root.clone()));
        }
        cache.marks.borrow().get(path).copied()
    }

    /// `paths` 中是否有位于当前仓库 `root` 以外、列出的某个仓库里的路径。
    pub(super) fn touches_other_repository(&self, paths: &[PathBuf], root: &Path) -> bool {
        paths.iter().any(|path| {
            (self.repositories.iter()).any(|repo| repo != root && path.starts_with(repo))
        })
    }

    /// 其他各仓库的文件和各级目录的状态，含仓库的文件夹本身；同一路径取最显眼的。
    fn other_marks(&self) -> HashMap<PathBuf, Change> {
        let summaries = self
            .summaries
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut merged: HashMap<PathBuf, Change> = HashMap::new();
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
        }
        merged
    }
}
