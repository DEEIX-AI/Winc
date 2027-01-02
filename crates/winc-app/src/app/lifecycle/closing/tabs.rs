//! 关闭指定的标签：前台窗格中的标签，以及文档在各窗格中的标签。

use winc_editor::DocumentId;
use winc_editor::panes::PaneId;

use super::CloseRequest;
use crate::app::App;

impl App {
    /// 关闭第 `index` 个标签；有未保存的修改时先询问。
    pub(in crate::app) fn close_tab(&mut self, index: usize) {
        if let Some(doc) = self.editor.documents.get(index) {
            self.close_tabs(vec![doc.id]);
        }
    }

    /// 一次关闭多个标签：没有修改的直接关闭，有修改的合并为一次询问。
    pub(in crate::app) fn close_tabs(&mut self, ids: Vec<DocumentId>) {
        if ids.is_empty() {
            return;
        }
        if !self.confirm_editor_terminal_tabs(&ids) {
            self.request_close(CloseRequest::Tabs(self.editor.panes.focused, ids));
        }
    }

    /// 关闭文档 `ids` 在各窗格中的标签，有未保存的修改时询问。各窗格依次处理，排在正在进行的
    /// 关闭之后。已在等待关闭或正在询问的文档不重复处理。
    pub(in crate::app) fn request_close_documents(&mut self, mut ids: Vec<DocumentId>) {
        let closing = &self.closing;
        let requests = (closing.waiting.iter().map(|waiting| &waiting.request))
            .chain(closing.discarded.iter().map(|waiting| &waiting.request))
            .chain(
                (closing.prompt.iter().chain(&closing.saved))
                    .filter_map(|prompt| prompt.request.as_ref()),
            );
        for request in requests {
            if let CloseRequest::Tabs(_, pending) = request {
                ids.retain(|id| !pending.contains(id));
            }
        }
        self.vim_commit_insert_in(&ids);
        let panes = &self.editor.panes;
        let shown = self.editor.tabs().iter().map(|doc| doc.id).collect();
        let panes: Vec<(PaneId, Vec<DocumentId>)> = (panes.others.iter())
            .map(|pane| (pane.id, pane.tabs.clone()))
            .chain([(panes.focused, shown)])
            .collect();
        for (pane, mut tabs) in panes {
            tabs.retain(|id| ids.contains(id));
            if !tabs.is_empty() {
                self.resume_close_after_discard(CloseRequest::Tabs(pane, tabs), Vec::new());
            }
        }
    }
}
