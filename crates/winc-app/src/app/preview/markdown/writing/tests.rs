//! 任务勾选命令在源码与可编辑预览中的文字、光标和撤销行为。

use super::*;
use crate::keymap::Action;
use winc_core::Selection;
use winc_editor::{Command, Document, Editor};

fn app(text: &str, mode: PreviewMode) -> App {
    let mut editor = Editor::default();
    let at = editor.new_untitled();
    let mut doc = Document::from_text(editor.documents[at].id, text);
    if text.contains("\r\n") {
        doc.line_ending = winc_core::LineEnding::CrLf;
    }
    doc.set_language("notes.md");
    assert!(doc.set_preview_mode(mode));
    editor.documents[at] = doc;
    App::for_test(editor, winc_config::Config::default())
}

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

#[test]
fn task_command_cycles_at_a_chinese_caret_and_undoes_each_step() {
    for mode in [
        PreviewMode::Source,
        PreviewMode::Split,
        PreviewMode::Preview,
    ] {
        let mut app = app("你好\n", mode);
        app.editor.active_mut().unwrap().selection = Selection::point(1);
        for expected in ["- [ ] 你好\n", "- [x] 你好\n", "- [ ] 你好\n"] {
            assert!(app.run_action(Action::MarkdownToggleTask));
            assert_eq!(text(&app), expected);
            assert_eq!(app.editor.active().unwrap().selection, Selection::point(7));
        }
        for expected in ["- [x] 你好\n", "- [ ] 你好\n", "你好\n"] {
            app.run(Command::Undo);
            assert_eq!(text(&app), expected);
        }
    }
}

#[test]
fn task_selection_is_one_undo_skips_code_and_excludes_the_next_line() {
    let before = "正文\n- [ ] 待办\n- [X] 完成\n\n```md\n- [ ] code\n```\n尾行\n";
    let after = "- [ ] 正文\n- [x] 待办\n- [ ] 完成\n\n```md\n- [ ] code\n```\n尾行\n";
    for mode in [PreviewMode::Source, PreviewMode::Preview] {
        let mut app = app(before, mode);
        let end = before[..before.find("尾行").unwrap()].chars().count();
        app.editor.active_mut().unwrap().selection = Selection::new(end, 0);
        assert!(app.run_action(Action::MarkdownToggleTask));
        assert_eq!(text(&app), after);
        app.run(Command::Undo);
        assert_eq!(text(&app), before);
        app.run(Command::Redo);
        assert_eq!(text(&app), after);
    }
}

#[test]
fn task_command_preserves_crlf_and_moves_a_marker_caret_into_the_body() {
    let mut app = app("> 2) [X]  中文\r\n", PreviewMode::Source);
    assert_eq!(
        app.editor.active().unwrap().line_ending,
        winc_core::LineEnding::CrLf
    );
    app.editor.active_mut().unwrap().selection = Selection::point(5);
    assert!(app.run_action(Action::MarkdownToggleTask));
    assert_eq!(text(&app), "> 2) [ ]  中文\r\n");
    assert_eq!(app.editor.active().unwrap().selection, Selection::point(10));
    app.run(Command::Undo);
    assert_eq!(text(&app), "> 2) [X]  中文\r\n");
}

#[test]
fn protected_task_lines_leave_text_selection_and_history_unchanged() {
    for (before, caret) in [("  \n", 1), ("```\n- [ ] code\n```\n", 6)] {
        let mut app = app(before, PreviewMode::Source);
        app.editor.active_mut().unwrap().selection = Selection::point(caret);
        let revision = app.editor.active().unwrap().revision;
        assert!(app.run_action(Action::MarkdownToggleTask));
        assert_eq!(text(&app), before);
        assert_eq!(
            app.editor.active().unwrap().selection,
            Selection::point(caret)
        );
        assert_eq!(app.editor.active().unwrap().revision, revision);
    }
}

#[test]
fn task_command_uses_the_existing_markdown_editability_and_shortcut_gates() {
    let mut app = app("plain", PreviewMode::Source);
    app.editor.active_mut().unwrap().set_language("notes.txt");
    assert!(!app.run_action(Action::MarkdownToggleTask));
    app.editor.active_mut().unwrap().set_language("notes.md");
    app.editor.active_mut().unwrap().readonly = true;
    assert!(!app.run_action(Action::MarkdownToggleTask));
    app.editor.active_mut().unwrap().readonly = false;
    app.config.markdown_shortcuts = Some(false);
    assert!(!app.run_action(Action::MarkdownToggleTask));
    assert_eq!(text(&app), "plain");
}
