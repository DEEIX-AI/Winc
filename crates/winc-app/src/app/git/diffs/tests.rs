//! Git 差异标签的测试辅助：准备差异失败时把原因交回界面线程。

use super::*;

impl App {
    /// 测试用：在 `root` 里给 `path` 准备差异失败（`Target::Open`）时，收下结果。
    pub(in crate::app) fn diff_failed_in(&mut self, root: &Path, path: &Path) {
        let _ = self.git.prepared.0.send(Prepared {
            root: root.into(),
            path: path.into(),
            oid: None,
            kind: DiffKind::Whole,
            target: Target::Open,
            view: Err("读不出来".into()),
        });
        self.poll_git_content();
    }
}

impl App {
    /// 测试用：模拟已发出的比较在打开冲突文件之后才送达。
    pub(in crate::app) fn deliver_delayed_preview(&mut self, root: &Path, path: &Path, seq: u64) {
        let git = self.git.tool.get().unwrap();
        let view = prepare(
            &git,
            root,
            path,
            self.editor_snapshot(path).unwrap(),
            None,
            DiffKind::Whole,
            &self.editor.folder_links(),
            self.editor.indent_heuristic,
        );
        assert!(view.as_ref().is_ok_and(|view| !view.is_identical()));
        self.git
            .prepared
            .0
            .send(Prepared {
                root: root.to_path_buf(),
                path: path.to_path_buf(),
                oid: None,
                kind: DiffKind::Whole,
                target: Target::Preview(seq),
                view,
            })
            .unwrap();
        self.poll_git_content();
    }
}
