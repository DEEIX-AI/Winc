//! Markdown 只看预览时的「锁定编辑」：状态栏右下角的只读开关在这里锁定预览里的编辑，离开预览
//! 时自动解开。

use super::*;

impl App {
    /// 状态栏右下角的只读开关是否作为「锁定编辑」显示：Markdown 处于「只看预览」模式、整个编辑区
    /// 显示的确实是排版后的预览，且文档可以被用户设为只读。
    ///
    /// 与锁定的当前状态无关（锁着也要能解锁）。源代码、分栏模式不显示；同样按 Markdown 排版的
    /// LaTeX / Mermaid 不显示；非排版类预览（SVG / CSV / 图片）和阅读标签（docx / EPUB）不显示；
    /// 因自身状态只读的文档（`can_lock` 为假）同样不显示。
    ///
    /// 窗口把全部文件设为只读时不显示：此时预览本就不能编辑，开关既无从解锁，图标（按只读原因
    /// 画成关锁）与提示（按文档自己的锁写「锁定编辑」）也会互相矛盾。
    pub(crate) fn markdown_lock_shown(&self) -> bool {
        shown_area(self).is_some_and(|a| a == self.layout.editor)
            && !self.editor.all_locked()
            && self
                .editor
                .active()
                .is_some_and(|d| d.preview_kind() == Some(PreviewKind::Markdown) && d.can_lock())
    }

    /// 状态栏右下角的只读开关（「锁定编辑」）：把当前文档设为只读或恢复为可以编辑。
    ///
    /// 锁定后预览不再可以直接编辑，点击正文只选中文字、不放光标，见 [`App::markdown_live`]。
    /// 锁只在只看预览时有效：换成源代码或分栏后自动解锁（见 [`App::release_markdown_lock`]）。
    pub(in crate::app) fn toggle_markdown_lock(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        if let Some(reason) = doc.unwritable_reason() {
            self.flash(reason);
            return;
        }
        let (id, on) = (doc.id, !doc.is_locked());
        self.set_read_only(id, on);
        if on {
            self.preview.markdown.button_locked.push(id);
            self.leave_markdown_editing();
        }
        // 点击后提示立即收起：鼠标还停在按钮上时不再显示，移出再移入才重新计时。提示文字随锁定
        // 状态变化，不收起就会在鼠标不动的情况下原地换成另一个动作的说明。
        self.leave_tooltip();
        self.overlays.tooltip.since = None;
        self.overlays.tooltip.shown = false;
        self.request_redraw();
    }

    /// 文档 `id` 离开只看预览时调用：锁按钮加上的锁随之解除，文档恢复可以编辑。
    ///
    /// 只解除由锁按钮加上的锁（[`MarkdownPreview::button_locked`]）；状态栏、全部只读加的锁不动。
    /// 用户自己又改过只读状态时（[`App::set_read_only`] 会记下它已不是锁按钮锁的），同样不动。
    pub(in crate::app) fn release_markdown_lock(&mut self, id: DocumentId) {
        let marked = self.preview.markdown.button_locked.contains(&id);
        self.preview.markdown.button_locked.retain(|d| *d != id);
        if marked
            && self
                .editor
                .active()
                .is_some_and(|d| d.id == id && d.is_locked())
        {
            self.set_read_only(id, false);
        }
    }

    /// 文档被锁定后退出可编辑预览的编辑状态：不再显示光标，光标所在的块恢复排版，
    /// 进行中的选区拖动、格式工具栏和输入法组字一并结束。
    pub(in crate::app) fn leave_markdown_editing(&mut self) {
        let md = &mut self.preview.markdown;
        md.editing = None;
        md.followed = None;
        md.live_drag = None;
        md.toolbar = None;
        md.goal = None;
        md.line_end = None;
        md.clicked = None;
        self.ime.preedit.clear();
        if self.pointer.drag == crate::app::Drag::MarkdownText {
            self.pointer.drag = crate::app::Drag::None;
        }
        self.request_redraw();
    }
}
