//! 代码插件的行内补全建议（幽灵文本）：插件用 `winc/setGhostText` 设置或清除建议，编辑器接受
//! 或取消后通知插件。

use winit::keyboard::{Key, NamedKey};

use super::editor::{offset, text_document};
use super::messages::{self, Inbound, Position, Reason};
use super::*;

/// 一条 `winc/setGhostText` 中最长的建议文字（字节）。
pub(super) const MAX_GHOST_BYTES: usize = 16 << 10;
/// 一条建议最多的显示行数。
pub(super) const MAX_GHOST_LINES: usize = 64;

/// 取消幽灵文本时通知插件的方法名。
const DISMISSED: &str = "winc/ghostTextDismissed";

/// 被取代的建议：插件标识、取消时的通知方法和位置（从 1 起的行号、列号）。
type Replaced = (String, &'static str, (usize, usize));

/// `winc/setGhostText` 的内容。`text` 为空时清除建议。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GhostUpdate {
    /// 文档标识。
    pub(super) document: u64,
    /// 建议基于的文档版本。
    pub(super) revision: u64,
    /// 建议插入的位置（从 1 起的行号和列号）。
    pub(super) position: Position,
    /// 建议文字；空串或 `null` 表示清除。
    pub(super) text: String,
}

/// 插件设置的一条建议。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Suggestion {
    /// 幽灵文本。
    Ghost(GhostUpdate),
    /// 编辑建议。
    Edit(super::edit_suggestion::EditUpdate),
}

/// 按消息中的字节数和实际显示的逻辑行数检查建议，返回统一换行后的文字。
pub(super) fn suggestion_text(text: &str) -> Result<String, Reason> {
    let normalized = winc_editor::normalize_newlines(text, "\n");
    check_size(text.len(), normalized.split('\n').count())?;
    Ok(normalized.into_owned())
}

/// 检查建议的字节数与逻辑行数。
pub(super) fn check_size(length: usize, lines: usize) -> Result<(), Reason> {
    if length > MAX_GHOST_BYTES {
        let limit = MAX_GHOST_BYTES;
        return Err(Reason::GhostTooLarge { length, limit });
    }
    if lines > MAX_GHOST_LINES {
        let limit = MAX_GHOST_LINES;
        return Err(Reason::GhostTooManyLines { lines, limit });
    }
    Ok(())
}

/// 读取 `winc/setGhostText` 的参数。
pub(super) fn set_ghost_text(params: &Json) -> Result<Inbound, Reason> {
    const METHOD: &str = "winc/setGhostText";
    let bad = |field| Reason::BadParams {
        method: METHOD,
        field,
    };
    let document = messages::integer(params.get("document"), 0.0, messages::MAX_INTEGER)
        .ok_or_else(|| bad("document"))?;
    let revision = messages::integer(params.get("revision"), 0.0, messages::MAX_INTEGER)
        .ok_or_else(|| bad("revision"))?;
    let position = messages::position(params.get("position")).ok_or_else(|| bad("position"))?;
    let text = match params.get("text") {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(text)) => suggestion_text(text)?,
        Some(_) => return Err(bad("text")),
    };
    Ok(Inbound::Suggest(Suggestion::Ghost(GhostUpdate {
        document,
        revision,
        position,
        text,
    })))
}

/// 返回文本 `text` 中位置 `at` 的（从 1 起的行号、列号）。
pub(super) fn line_col(text: &impl winc_core::Lines, at: usize) -> (usize, usize) {
    let line = text.line_of(at);
    (line + 1, at - text.line_start(line) + 1)
}

impl App {
    /// 处理插件 `plugin` 设置的建议。要求获准 `edit` 权限。文档版本不符、文档不可编辑或位置在
    /// 文本之外时忽略。
    pub(super) fn code_suggest(&mut self, plugin: &str, update: Suggestion) {
        if !self.code_has_permission(plugin, &Permission::Edit) {
            let text = t!("plugin-log-code-denied");
            self.code_log(plugin, text);
            return;
        }
        let (document, revision) = match &update {
            Suggestion::Ghost(update) => (update.document, update.revision),
            Suggestion::Edit(update) => (update.document, update.revision),
        };
        let Some(doc) = self.editor.document(DocumentId(document)) else {
            return;
        };
        if !text_document(doc)
            || doc.revision != revision
            || doc.in_provisional()
            || doc.readonly_reason().is_some()
        {
            return;
        }
        match update {
            Suggestion::Ghost(update) => self.code_set_ghost_text(plugin, update),
            Suggestion::Edit(update) => self.code_set_edit_suggestion(plugin, update),
        }
    }

    fn code_set_ghost_text(&mut self, plugin: &str, update: GhostUpdate) {
        let id = DocumentId(update.document);
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        let Some(at) = offset(doc.text(), update.position) else {
            return;
        };
        if update.text.is_empty() {
            let cleared = self
                .editor
                .document_mut(id)
                .and_then(|doc| doc.clear_ghost_text(Some(plugin)));
            if cleared.is_some() {
                self.request_redraw();
            }
            return;
        }
        let replaced = self.other_suggestion(plugin, id);
        let applied = self
            .editor
            .document_mut(id)
            .is_some_and(|doc| doc.set_ghost_text(plugin, update.revision, at, &update.text));
        if !applied {
            return;
        }
        self.request_redraw();
        self.suggestion_replaced(id, replaced);
    }

    /// 返回文档 `id` 中由 `plugin` 以外的插件给出的建议：插件标识、取消时的通知方法和位置。
    pub(super) fn other_suggestion(&self, plugin: &str, id: DocumentId) -> Option<Replaced> {
        let doc = self.editor.document(id)?;
        let ghost = (doc.stored_ghost()).map(|ghost| (&ghost.plugin, DISMISSED, ghost.at));
        let (owner, method, at) = ghost.or_else(|| {
            let edit = doc.stored_edit_suggestion()?;
            let method = super::edit_suggestion::DISMISSED;
            Some((&edit.plugin, method, edit.range.start))
        })?;
        let position = line_col(doc.text(), at.min(doc.text().end_pos()));
        (owner != plugin).then(|| (owner.clone(), method, position))
    }

    /// 通知插件它在文档 `id` 中的建议 `replaced` 已被取代。
    pub(super) fn suggestion_replaced(&mut self, id: DocumentId, replaced: Option<Replaced>) {
        if let Some((plugin, method, position)) = replaced {
            self.ghost_notify(&plugin, method, id, position, Some("replaced"));
        }
    }

    /// 建议可以接管正文的按键。分栏预览与正文共用编辑区焦点，按键只应交给当前一侧。
    pub(super) fn suggestion_keys_active(&self) -> bool {
        let list = &self.preview.markdown.suggest;
        self.editor_focused()
            && !self.preview_has_focus()
            && !self.markdown_focused()
            && !self.table_focused()
            && !self.ime_awaiting_commit()
            && self.input.pending_chord.is_none()
            && !self.bars.find.open
            && self.git.changes.popup.is_none()
            && !self.modal_open()
            && self.snippet.is_none()
            && (list.at.is_none() || list.hits.is_empty())
            && (self.vim_typing() || self.vim_normal_idle())
    }

    /// 用 Tab 接受建议，用 Esc 取消。Vim 普通模式只处理编辑建议，取消后仍把 Esc 交给 Vim。
    pub(crate) fn ghost_key(&mut self, key: &Key) -> bool {
        let accept = match key {
            Key::Named(NamedKey::Tab) => true,
            Key::Named(NamedKey::Escape) => false,
            _ => return false,
        };
        if !self.pointer.modifiers.is_empty() || !self.suggestion_keys_active() {
            return false;
        }
        let edit = self.edit_suggestion_usable();
        if edit && accept && self.reveal_edit_suggestion() {
            return true;
        }
        if !edit && !self.vim_typing() {
            return false;
        }
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        // 幽灵文本相当于范围为空的替换，两种建议共用编辑事务与通知。
        let (plugin, range, text, accepted, dismissed) = if edit {
            let Some(edit) = doc.clear_edit_suggestion(None) else {
                return false;
            };
            (
                edit.plugin,
                edit.range,
                edit.text,
                "winc/editSuggestionAccepted",
                super::edit_suggestion::DISMISSED,
            )
        } else {
            if doc.ghost().is_none() {
                return false;
            }
            let Some(ghost) = doc.clear_ghost_text(None) else {
                return false;
            };
            (
                ghost.plugin,
                ghost.at..ghost.at,
                ghost.text,
                "winc/ghostTextAccepted",
                DISMISSED,
            )
        };
        let (id, position) = (doc.id, line_col(doc.text(), range.start));
        if !accept {
            self.clamp_scroll();
            self.request_redraw();
            self.ghost_notify(&plugin, dismissed, id, position, Some("escape"));
            return self.vim.is_none();
        }
        let text = winc_editor::normalize_newlines(&text, doc.line_ending.as_str()).into_owned();
        let after = Selection::point(range.start + text.chars().count());
        if !doc.replace_text_range(range, text, after) {
            return false;
        }
        self.relayout();
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
        self.ghost_notify(&plugin, accepted, id, position, None);
        true
    }

    /// 去掉插件 `plugin`（`None` 为全部）留在文档中的幽灵文本和编辑建议，不通知插件。
    pub(crate) fn forget_code_ghost(&mut self, plugin: Option<&str>) {
        let mut changed = false;
        for doc in &mut self.editor.documents {
            changed |= doc.clear_edit_suggestion(plugin).is_some();
            changed |= doc.clear_ghost_text(plugin).is_some();
        }
        if changed {
            self.clamp_scroll();
            self.request_redraw();
        }
    }

    /// 在绘制前和按键处理后清除已失效的幽灵文本和编辑建议并通知插件。
    pub(crate) fn sweep_ghost_text(&mut self) {
        let focused = self.editor_focused() && self.ime.preedit.is_empty();
        let active = self.editor.active().map(|doc| doc.id);
        self.sweep_edit_suggestions();
        let mut cleared = Vec::new();
        for doc in &mut self.editor.documents {
            let Some(ghost) = doc.stored_ghost().cloned() else {
                continue;
            };
            if focused && active == Some(doc.id) && doc.ghost().is_some() {
                continue;
            }
            let position = line_col(doc.text(), ghost.at.min(doc.text().end_pos()));
            doc.clear_ghost_text(None);
            cleared.push((doc.id, ghost, position));
        }
        if cleared.is_empty() {
            return;
        }
        self.request_redraw();
        for (id, ghost, position) in cleared {
            self.ghost_notify(&ghost.plugin, DISMISSED, id, position, Some("stale"));
        }
    }

    pub(super) fn ghost_notify(
        &mut self,
        plugin: &str,
        method: &str,
        document: DocumentId,
        position: (usize, usize),
        reason: Option<&str>,
    ) {
        let mut fields = vec![
            ("document", Json::Number(document.0 as f64)),
            (
                "position",
                Json::object([
                    ("line", Json::Number(position.0 as f64)),
                    ("column", Json::Number(position.1 as f64)),
                ]),
            ),
        ];
        if let Some(reason) = reason {
            fields.push(("reason", Json::String(reason.to_owned())));
        }
        let body = messages::notification(method, Json::object(fields));
        if let Some(process) = self
            .plugins
            .as_mut()
            .and_then(|plugins| plugins.code.running.get_mut(plugin))
        {
            process.send(body, Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_config::plugin::Permission;
    use winc_core::Selection;
    use winc_editor::Document;

    fn app_with_doc() -> App {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.plugins = Some(Box::default());
        app.code_fake_start("acme.a", "test");
        app.code_fake_grants("acme.a", &[Permission::Edit]);
        let mut doc = Document::from_text(DocumentId(1), "let x = 1;\n");
        doc.selection = Selection::point(10);
        app.editor.insert_document(doc);
        app
    }

    const SET: &str = r#"{"method":"winc/setGhostText","params":{"document":1,"revision":0,"position":{"line":1,"column":11},"text":"0;\nlet y = 2;"}}"#;

    #[test]
    fn ghost_message_accepts_as_one_edit_and_notifies() {
        let mut app = app_with_doc();
        app.code_message("acme.a", SET);
        assert!(app.editor.active().unwrap().ghost().is_some());
        assert_eq!(app.editor.active().unwrap().rows_of(0), 2);
        assert!(app.ghost_key(&Key::Named(NamedKey::Tab)));
        let doc = app.editor.active().unwrap();
        assert_eq!(
            doc.text().rope().unwrap().to_string(),
            "let x = 1;0;\nlet y = 2;\n"
        );
        assert!(doc.stored_ghost().is_none());
        assert_eq!(doc.selection.head, 23);
        let sent = app.code_fake_sent("acme.a");
        assert!(sent.iter().any(|m| m.contains("winc/ghostTextAccepted")));
    }
}
