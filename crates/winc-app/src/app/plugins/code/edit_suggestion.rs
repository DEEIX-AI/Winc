//! 代码插件的编辑建议：插件用 `winc/setEditSuggestion` 给出或清除一处修改，编辑器显示差异预览，
//! 接受或取消后通知插件。

use winc_editor::Document;

use super::editor::offset;
use super::ghost::{Suggestion, check_size, line_col, suggestion_text};
use super::messages::{self, Inbound, Position, Reason};
use super::*;

/// 取消编辑建议时通知插件的方法名。
pub(super) const DISMISSED: &str = "winc/editSuggestionDismissed";

/// `winc/setEditSuggestion` 的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EditUpdate {
    /// 文档标识。
    pub(super) document: u64,
    /// 建议基于的文档版本。
    pub(super) revision: u64,
    /// 被替换的范围和替换后的文字，为 `None` 时清除建议。
    pub(super) edit: Option<(Position, Position, String)>,
}

/// 读取 `winc/setEditSuggestion` 的参数。
pub(super) fn set_edit_suggestion(params: &Json) -> Result<Inbound, Reason> {
    const METHOD: &str = "winc/setEditSuggestion";
    let bad = |field| Reason::BadParams {
        method: METHOD,
        field,
    };
    let document = messages::integer(params.get("document"), 0.0, messages::MAX_INTEGER)
        .ok_or_else(|| bad("document"))?;
    let revision = messages::integer(params.get("revision"), 0.0, messages::MAX_INTEGER)
        .ok_or_else(|| bad("revision"))?;
    let edit = match params.get("range") {
        None | Some(Json::Null) => None,
        Some(range) => {
            let start = messages::position(range.get("start")).ok_or_else(|| bad("range.start"))?;
            let end = messages::position(range.get("end")).ok_or_else(|| bad("range.end"))?;
            let text = (params.get("text").and_then(Json::as_str)).ok_or_else(|| bad("text"))?;
            Some((start, end, suggestion_text(text)?))
        }
    };
    Ok(Inbound::Suggest(Suggestion::Edit(EditUpdate {
        document,
        revision,
        edit,
    })))
}

impl App {
    /// 设置或清除插件 `plugin` 的编辑建议。范围在文本之外时忽略。
    pub(super) fn code_set_edit_suggestion(&mut self, plugin: &str, update: EditUpdate) {
        let id = DocumentId(update.document);
        let replaced = self.other_suggestion(plugin, id);
        let Some(doc) = self.editor.document_mut(id) else {
            return;
        };
        let Some((start, end, text)) = update.edit else {
            if doc.clear_edit_suggestion(Some(plugin)).is_some() {
                self.clamp_scroll();
                self.request_redraw();
            }
            return;
        };
        let (Some(from), Some(to)) = (offset(doc.text(), start), offset(doc.text(), end)) else {
            return;
        };
        let lines = end.line.saturating_sub(start.line) + 1;
        if let Err(reason) = check_size(doc.text().byte_len(from, to) as usize, lines) {
            self.code_log(plugin, &reason.text());
            return;
        }
        if doc.set_edit_suggestion(plugin, update.revision, from..to, text) {
            self.clamp_scroll();
            self.request_redraw();
            self.suggestion_replaced(id, replaced);
        }
    }

    /// 当前文档是否显示着可以用按键接受或取消的编辑建议：只有一个光标，没有选区。
    pub(super) fn edit_suggestion_usable(&self) -> bool {
        let usable = |doc: &Document| {
            doc.edit_suggestion().is_some()
                && doc.selection.is_empty()
                && doc.extra_selections().is_empty()
        };
        self.editor.active().is_some_and(usable) && self.active_shows_text()
    }

    /// 当前文档的编辑建议不在可见范围内时，返回修改起点的行号（从 0 起）和它是否在上方。
    pub(crate) fn edit_suggestion_away(&self) -> Option<(usize, bool)> {
        if !self.edit_suggestion_usable() || !self.suggestion_keys_active() {
            return None;
        }
        let doc = self.editor.active()?;
        let shown = doc.edit_suggestion()?;
        // 替换和插入以新增内容为准。仅有删除时预览就在原文上。
        let folds = doc.folds();
        let hidden = !folds.is_empty() && shown.source_lines().any(|line| folds.is_hidden(line));
        let row = shown.preview_row(doc) as f64;
        let bottom = doc.scroll_line + self.visible_lines() as f64;
        let above = row < doc.scroll_line.floor();
        let start = doc.text().line_of(shown.range.start);
        (hidden || above || row >= bottom).then_some((start, above))
    }

    /// 离屏或被折叠时，第一次 Tab 展开并定位预览，保留原文和建议。
    pub(super) fn reveal_edit_suggestion(&mut self) -> bool {
        let Some((line, _)) = self.edit_suggestion_away() else {
            return false;
        };
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some(shown) = doc.edit_suggestion() else {
            return false;
        };
        let col = shown.range.start - doc.text().line_start(line);
        let lines = shown.source_lines();
        doc.reveal_lines(lines);
        // 多行纯插入的光标在新增内容之后。先定位光标，再让预览本身进入视口。
        self.jump_to(line, col, 0);
        if let Some(doc) = self.editor.active()
            && let Some(shown) = doc.edit_suggestion()
        {
            self.scroll_to_row(shown.preview_row(doc), 1.0 / 3.0, true);
        }
        true
    }

    /// 清除已失效或不在当前文档中的编辑建议并通知插件，其余的按当前的自动换行宽度断行。
    pub(super) fn sweep_edit_suggestions(&mut self) {
        let active = self.editor.active().map(|doc| doc.id);
        let mut cleared = Vec::new();
        for doc in &mut self.editor.documents {
            if doc.stored_edit_suggestion().is_none() {
                continue;
            }
            if active == Some(doc.id) && doc.edit_suggestion().is_some() {
                doc.refresh_edit_suggestion();
                continue;
            }
            if let Some(edit) = doc.clear_edit_suggestion(None) {
                let at = edit.range.start.min(doc.text().end_pos());
                cleared.push((doc.id, edit.plugin, line_col(doc.text(), at)));
            }
        }
        for (id, plugin, position) in cleared {
            self.request_redraw();
            self.ghost_notify(&plugin, DISMISSED, id, position, Some("stale"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::{Key, NamedKey};

    #[test]
    fn edit_suggestion_jumps_then_accepts_as_one_edit() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.plugins = Some(Box::default());
        app.code_fake_start("acme.a", "test");
        app.code_fake_grants("acme.a", &[Permission::Edit]);
        let text = "line\n".repeat(500);
        app.editor
            .insert_document(Document::from_text(DocumentId(1), &text));
        app.focus = Focus::Editor;
        app.layout.text.h = app.fonts.line_height * 20.0;
        let set = r#"{"method":"winc/setEditSuggestion","params":{"document":1,"revision":0,"range":{"start":{"line":400,"column":1},"end":{"line":401,"column":5}},"text":"a\nb\nc"}}"#;
        app.code_message("acme.a", set);
        assert!(app.edit_suggestion_away().is_some());

        assert!(app.ghost_key(&Key::Named(NamedKey::Tab)));
        let doc = app.editor.active().unwrap();
        assert_eq!((doc.revision, doc.selection.head), (0, 399 * 5));
        assert!(app.edit_suggestion_away().is_none());

        assert!(app.ghost_key(&Key::Named(NamedKey::Tab)));
        assert_eq!(app.editor.active().unwrap().text().line_count(), 502);
        app.run(winc_editor::Command::Undo);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().rope().unwrap().to_string(), text);
        let sent = app.code_fake_sent("acme.a");
        assert!((sent.iter()).any(|m| m.contains("winc/editSuggestionAccepted")));
    }

    #[test]
    fn tab_reveals_hidden_replacements_and_tall_insertions_before_writing() {
        let text = "line\n".repeat(500);
        let tab = Key::Named(NamedKey::Tab);
        for (range, replacement) in [
            (0..9, "header\nbody".to_owned()),
            (1000..1000, "added\n".repeat(30)),
        ] {
            let mut app = App::for_test(Editor::default(), Config::default());
            app.layout.text.h = app.fonts.line_height * 20.0;
            let mut doc = Document::from_text(DocumentId(1), &text);
            if !range.is_empty() {
                doc.fold_lines(0, 1);
            }
            let expected = format!(
                "{}{}{}",
                &text[..range.start],
                replacement,
                &text[range.end..]
            );
            assert!(doc.set_edit_suggestion("fixture", doc.revision, range, replacement));
            app.editor.insert_document(doc);
            assert!(app.ghost_key(&tab));
            let doc = app.editor.active().unwrap();
            assert_eq!(doc.revision, 0);
            let first = doc.folds().ghost_rows().unwrap().start as f64;
            assert!(first >= doc.scroll_line && first < doc.scroll_line + 20.0);
            assert!(app.ghost_key(&tab));
            assert_eq!(
                app.editor
                    .active()
                    .unwrap()
                    .text()
                    .rope()
                    .unwrap()
                    .to_string(),
                expected
            );
        }
    }
}
