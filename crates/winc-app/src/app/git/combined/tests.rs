//! 合并差异的测试辅助：直接用给定的差异打开合并差异标签。

use super::*;

impl App {
    /// 打开合并差异标签，各段是给定的路径和差异，已经比较好。
    pub(in crate::app) fn open_test_combined(&mut self, sections: Vec<(PathBuf, DiffView)>) {
        let index = self.editor.show_output("combined", "");
        self.start_combined_in(index);
        if let Some(tab) = self.git.combined.as_mut() {
            for (path, view) in sections {
                let id = tab.next_id;
                tab.next_id += 1;
                tab.sections.push(Section {
                    id,
                    path,
                    from: None,
                    kind: DiffKind::Whole,
                    change: Change::Modified,
                    body: Body::Ready(Box::new(view)),
                    folded: false,
                    stale: false,
                    running: false,
                    revision: None,
                    stamp: None,
                });
            }
        }
        self.relayout();
    }
}
