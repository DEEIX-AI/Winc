//! 可编辑预览中的分隔线：光标所在的一行是分隔线时按回车，按 `/` 菜单的「分隔线」在其下另起一段。

use super::*;
use crate::app::preview::markdown::slash::Slash;
use crate::app::preview::markdown::suggest::Hit;
use winit::keyboard::{Key, NamedKey};

/// 用 `/` 菜单的「分隔线」在光标处插入分隔线。
fn slash_divider(app: &mut App) {
    app.focus = crate::app::Focus::Editor;
    // 列表靠「版本变了」才打开：先记下当前版本，再输入。
    app.track_suggest();
    app.insert_typed_text("/hr".into());
    app.track_suggest();
    paint(app);
    assert!(
        matches!(
            app.preview.markdown.suggest.hits.first(),
            Some(Hit::Command(Slash::Divider))
        ),
        "筛选结果应为分隔线"
    );
    assert!(
        app.suggest_key(&Key::Named(NamedKey::Enter)),
        "应接受分隔线命令"
    );
    settle(app);
}

/// 按回车并等待排版完成，返回回车是否被预览接管。
fn enter(app: &mut App) -> bool {
    let handled = app.markdown_key(&Key::Named(NamedKey::Enter), false);
    settle(app);
    handled
}

/// 回归：敲完 `---` 后这一行仍是原文、光标留在行尾；按回车才按 `/` 菜单的「分隔线」另起一段。
#[test]
fn a_typed_rule_stays_raw_until_enter() {
    let (mut app, dir) = live_doc("md-live-rule", "");
    for _ in 0..3 {
        app.insert_typed_text("-".into());
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), "---");
    assert_eq!(with_caret(&app), "---|");

    assert!(enter(&mut app), "分隔线行尾的回车应被接管");
    assert_eq!(doc_text(&app), "---\n\n");
    assert_eq!(with_caret(&app), "---\n\n|");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `CommonMark` 的各种分隔线写法按回车后都另起一段，敲出的写法原样保留（`/` 菜单写入的是 `---`）。
#[test]
fn every_commonmark_rule_syntax_breaks_below_it_on_enter() {
    for (name, typed) in [
        ("md-live-rule-dash", "---"),
        ("md-live-rule-star", "***"),
        ("md-live-rule-under", "___"),
        ("md-live-rule-spaced", "- - -"),
        ("md-live-rule-indent", " ---"),
    ] {
        let (mut app, dir) = live_doc(name, "");
        for c in typed.chars() {
            app.insert_typed_text(c.to_string());
        }
        settle(&mut app);
        assert_eq!(doc_text(&app), typed, "{typed}");
        assert!(enter(&mut app), "{typed}");
        assert_eq!(doc_text(&app), format!("{typed}\n\n"), "{typed}");
        assert_eq!(with_caret(&app), format!("{typed}\n\n|"), "{typed}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 分隔线不在文档开头：回车后光标移到分隔线下面隔一个空行的新段落。
#[test]
fn enter_on_a_rule_after_a_paragraph_breaks_below_it() {
    let (mut app, dir) = live_doc("md-live-rule-mid", "甲\n\n---\n");
    put_caret(&mut app, "---", true);
    assert!(enter(&mut app));
    assert_eq!(doc_text(&app), "甲\n\n---\n\n\n");
    assert_eq!(with_caret(&app), "甲\n\n---\n\n|\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 两段之间：分隔线与光标之间隔一个空行，下面的段落不受影响。
#[test]
fn enter_on_a_rule_between_paragraphs_breaks_below_it() {
    let (mut app, dir) = live_doc("md-live-rule-between", "甲\n\n---\n\n乙\n");
    put_caret(&mut app, "---", true);
    assert!(enter(&mut app));
    assert_eq!(doc_text(&app), "甲\n\n---\n\n\n\n乙\n");
    assert_eq!(with_caret(&app), "甲\n\n---\n\n|\n\n乙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 一次提交 `---`（输入法）同样是原文，回车后才另起一段。
#[test]
fn a_rule_committed_at_once_stays_raw_until_enter() {
    let (mut app, dir) = live_doc("md-live-rule-once", "");
    app.insert_typed_text("---".into());
    settle(&mut app);
    assert_eq!(doc_text(&app), "---");
    assert!(enter(&mut app));
    assert_eq!(doc_text(&app), "---\n\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 已有分隔线的一行上再输入符号：光标留在这一行，回车后按敲出的写法另起一段。
#[test]
fn extending_a_rule_keeps_the_caret_on_it_until_enter() {
    let (mut app, dir) = live_doc("md-live-rule-more", "---\n");
    put_caret(&mut app, "---", true);
    app.insert_typed_text("-".into());
    settle(&mut app);
    assert_eq!(with_caret(&app), "----|\n");
    assert!(enter(&mut app));
    // 原文末尾自带一个换行：光标在分隔线下面隔一个空行的那一行。
    assert_eq!(with_caret(&app), "----\n\n|\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 围栏代码块里的 `---` 是代码：回车不被分隔线接管。
#[test]
fn a_rule_typed_in_a_code_block_is_not_finished() {
    let (mut app, dir) = live_doc("md-live-rule-code", "```\ncode\n```\n");
    put_caret(&mut app, "code", true);
    for _ in 0..3 {
        app.insert_typed_text("-".into());
    }
    settle(&mut app);
    assert!(!enter(&mut app), "代码块里的回车按普通换行处理");
    assert_eq!(with_caret(&app), "```\ncode---|\n```\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 段落后面的 `---` 是 Setext 标题的下划线：回车按普通的标题回车处理，不按分隔线另起一段。
#[test]
fn a_setext_underline_is_not_finished() {
    let (mut app, dir) = live_doc("md-live-rule-setext", "甲\n---\n");
    put_caret(&mut app, "---", true);
    enter(&mut app);
    // 分隔线另起一段会插入两个换行；这里是普通的回车，只多一个换行。
    assert_eq!(doc_text(&app), "甲\n---\n\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 标题、列表项、引用后面的 `---` 按 `CommonMark` 仍是分隔线：回车另起一段。
#[test]
fn a_rule_after_a_heading_or_list_or_quote_is_finished() {
    for (name, text) in [
        ("md-live-rule-heading", "# 标题\n---\n"),
        ("md-live-rule-list", "- 项\n---\n"),
        ("md-live-rule-quote", "> 引用\n---\n"),
    ] {
        let (mut app, dir) = live_doc(name, text);
        put_caret(&mut app, "---", true);
        assert!(enter(&mut app), "{text}");
        assert_eq!(
            doc_text(&app),
            format!("{}\n\n\n", text.trim_end_matches('\n')),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `---` 之后按回车与 `/` 菜单的「分隔线」结果一致：同样的文档和光标位置。
#[test]
fn enter_on_a_rule_matches_the_slash_menu_divider() {
    for (name, text, line) in [
        ("md-rule-same-empty", "", None),
        ("md-rule-same-mid", "甲\n\n", Some(1)),
        ("md-rule-same-between", "甲\n\n乙\n", Some(1)),
    ] {
        let (mut typed, dir) = live_doc(name, text);
        if let Some(line) = line {
            put_caret_at_line(&mut typed, line);
        }
        for _ in 0..3 {
            typed.insert_typed_text("-".into());
        }
        settle(&mut typed);
        assert!(enter(&mut typed), "{name}");
        let (mut menu, menu_dir) = live_doc(&format!("{name}-menu"), text);
        if let Some(line) = line {
            put_caret_at_line(&mut menu, line);
        }
        slash_divider(&mut menu);
        assert_eq!(doc_text(&typed), doc_text(&menu), "{name}");
        assert_eq!(with_caret(&typed), with_caret(&menu), "{name}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&menu_dir);
    }
}

/// 撤销粒度：敲出的符号是一步，回车另起的一段是一步；撤销回车后文字回来、光标在行尾、没有选区。
#[test]
fn undoing_a_typed_rule_and_its_enter_takes_two_steps() {
    let (mut app, dir) = live_doc("md-live-rule-undo", "");
    for _ in 0..3 {
        app.insert_typed_text("-".into());
    }
    settle(&mut app);
    assert!(enter(&mut app));
    assert_eq!(doc_text(&app), "---\n\n");
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "---");
    assert_eq!(with_caret(&app), "---|");
    assert!(
        app.editor.active().unwrap().selection.is_empty(),
        "撤销后不应留下选区"
    );
    app.run(winc_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), "");
    let _ = std::fs::remove_dir_all(&dir);
}
