use winc_core::{Change, EditKind, Selection, Transaction};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::*;
use crate::app::lsp::CompletionRow;
use crate::app::preview::markdown::suggest::{Hit, Kind};

fn editor(text: &str) -> App {
    let mut app = blank_app(false);
    app.new_file();
    if !text.is_empty() {
        app.run(Command::Insert(text.into()));
        app.select(0, 0);
    }
    app
}

fn insert(app: &mut App, source: &str) {
    assert!(app.insert_code_snippet(source, None, Vec::new()).is_some());
}

fn key(app: &mut App, name: NamedKey, mods: ModifiersState) {
    app.pointer.modifiers = mods;
    assert!(app.snippet_key(&Key::Named(name)));
    app.pointer.modifiers = ModifiersState::empty();
}

fn tab(app: &mut App) {
    key(app, NamedKey::Tab, ModifiersState::empty());
}

fn ranges(app: &App) -> Vec<(usize, usize)> {
    app.editor
        .active()
        .unwrap()
        .selections()
        .0
        .iter()
        .map(|s| (s.from(), s.to()))
        .collect()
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
fn snippet_visits_stops_in_order_and_replaces_mirrors() {
    let mut app = editor("");
    insert(&mut app, r"f(${2:z}, ${1:x}, $1)${0}!");
    assert_eq!(ranges(&app), [(5, 6), (8, 9)]);
    app.run(Command::Insert("éé".into()));
    assert_eq!(text(&app), "f(z, éé, éé)!");
    tab(&mut app);
    assert_eq!(ranges(&app), [(2, 3)]);
    key(&mut app, NamedKey::Tab, ModifiersState::SHIFT);
    assert_eq!(ranges(&app), [(5, 7), (9, 11)]);
    tab(&mut app);
    tab(&mut app);
    assert_eq!(ranges(&app), [(12, 12)]);
    assert!(app.snippet.is_none());
}

#[test]
fn snippet_adjacent_mirrors_keep_separate_ranges_after_typing() {
    let mut app = editor("");
    insert(&mut app, r"${1:x}$1-${2:y}");
    app.run(Command::Insert("a".into()));
    app.run(Command::Insert("b".into()));
    assert_eq!(text(&app), "abab-y");
    tab(&mut app);
    key(&mut app, NamedKey::Tab, ModifiersState::SHIFT);
    assert_eq!(ranges(&app), [(0, 2), (2, 4)]);
}

#[test]
fn snippet_mirrors_a_caret_moved_inside_a_stop() {
    let mut app = editor("");
    insert(&mut app, r"${1:word} $1");
    app.select(7, 7);
    app.relayout();
    assert_eq!(ranges(&app), [(2, 2), (7, 7)]);
    app.run(Command::Insert("x".into()));
    assert_eq!(text(&app), "woxrd woxrd");
}

#[test]
fn snippet_choice_uses_the_completion_list() {
    let mut app = editor("");
    insert(&mut app, r"${1|yes,no,\$2|}:$1 ${2:next}");
    paint(&mut app);
    assert!(app.suggest_key(&Key::Named(NamedKey::ArrowDown)));
    assert!(app.suggest_key(&Key::Named(NamedKey::Tab)));
    assert_eq!(text(&app), "no:no next");
    assert!(app.snippet.is_some());
    tab(&mut app);
    assert_eq!(ranges(&app), [(6, 10)]);
}

#[test]
fn snippet_maps_other_edits_and_transforms_on_leaving() {
    let mut app = editor("prefix ");
    app.select(7, 7);
    insert(&mut app, r"(${1:x}) ${1/(.*)/${1:/upcase}/} ${2:y}");
    app.run(Command::Insert("élan".into()));
    let doc = app.editor.active_mut().unwrap();
    let change = Change {
        start: 0,
        removed: "prefix".into(),
        inserted: "pré".into(),
    };
    let after = winc_core::edit::shift_selection(doc.selection, std::slice::from_ref(&change));
    doc.apply(Transaction::new(
        vec![change],
        doc.selection,
        after,
        EditKind::Other,
    ));
    app.relayout();
    assert_eq!(ranges(&app), [(9, 9)]);
    tab(&mut app);
    assert_eq!(text(&app), "pré (élan) ÉLAN y");
    assert_eq!(ranges(&app), [(16, 17)]);
}

#[test]
fn snippet_nests_and_continues_the_outer_session() {
    let mut app = editor("");
    insert(&mut app, r"before ${1:outer} / ${2:last}");
    insert(&mut app, r"inner(${1:a},${2:b})$0");
    assert_eq!(ranges(&app), [(13, 14)]);
    tab(&mut app);
    assert_eq!(ranges(&app), [(15, 16)]);
    tab(&mut app);
    assert_eq!(ranges(&app), [(20, 24)]);
    tab(&mut app);
    assert_eq!(ranges(&app), [(24, 24)]);
    assert!(app.snippet.is_none());
}

#[test]
fn snippet_multicursor_uses_each_context_and_undoes_together() {
    let mut app = editor("  one\n    two");
    let doc = app.editor.active_mut().unwrap();
    doc.set_indent_size(2);
    doc.set_selections(vec![Selection::new(2, 5), Selection::new(10, 13)], 1);
    insert(&mut app, "$TM_SELECTED_TEXT:$TM_CURRENT_WORD\n\t${1:x}");
    assert_eq!(text(&app), "  one:one\n    x\n    two:two\n      x");
    assert_eq!(ranges(&app), [(14, 15), (34, 35)]);
    app.run(Command::Undo);
    assert_eq!(text(&app), "  one\n    two");
    assert_eq!(ranges(&app), [(2, 5), (10, 13)]);
    assert!(app.snippet.is_none());
}

#[test]
fn snippet_ends_on_escape_and_retains_the_selection() {
    let lists = [
        (
            Kind::LanguageServer,
            Hit::LanguageServer(CompletionRow {
                index: 0,
                label: "example".into(),
                suffix: String::new(),
                detail: String::new(),
                kind: None,
            }),
        ),
        (
            Kind::Link(winc_preview::markdown::paragraph::Target::Anchor),
            Hit::Heading(1, "Example".into(), "example".into()),
        ),
    ];
    for (kind, hit) in lists {
        let mut app = editor("");
        insert(&mut app, r"${1:xx} $1");
        let id = app.editor.active().unwrap().id;
        app.preview.markdown.suggest.at = Some((id, 0, kind));
        app.preview.markdown.suggest.hits = vec![hit];
        paint(&mut app);
        assert!(app.hits.suggest_card.is_some());

        let escape = Key::Named(NamedKey::Escape);
        assert!(!app.snippet_key(&escape), "{kind:?}");
        assert!(app.suggest_key(&escape));
        assert!(app.preview.markdown.suggest.at.is_none());
        assert!(app.snippet.is_some());

        key(&mut app, NamedKey::Escape, ModifiersState::empty());
        assert!(app.snippet.is_none());
        assert_eq!(ranges(&app), [(0, 2), (3, 5)]);
    }
}

#[test]
fn snippet_ends_on_click_or_motion_outside_its_stops() {
    let mut app = editor("");
    insert(&mut app, r"abcdef${1:x}");
    paint(&mut app);
    let (x, y) = (app.layout.text.x + app.text_pad(), app.layout.text.y + 5.0);
    click(&mut app, (x, y));
    app.relayout();
    assert_eq!(ranges(&app), [(0, 0)]);
    assert!(app.snippet.is_none());

    insert(&mut app, r"before${1:x}");
    app.run(Command::MoveLeft {
        extend: false,
        word: false,
    });
    assert!(app.snippet.is_some());
    app.run(Command::MoveLeft {
        extend: false,
        word: false,
    });
    app.relayout();
    assert!(app.snippet.is_none());
}

#[test]
fn snippet_ends_when_a_replacement_consumes_it() {
    let mut app = editor("abc");
    app.select(1, 1);
    insert(&mut app, r"[${1:x}]");
    let doc = app.editor.active_mut().unwrap();
    let old = doc.selection;
    let change = Change {
        start: 0,
        removed: "a[x]b".into(),
        inserted: "b".into(),
    };
    doc.apply(Transaction::new(
        vec![change],
        old,
        Selection::point(1),
        EditKind::Other,
    ));
    app.relayout();
    assert!(app.snippet.is_none());
}

#[test]
fn snippet_ends_when_the_document_changes() {
    let mut app = editor("");
    insert(&mut app, r"[${1:y}]");
    assert!(app.snippet.is_some());
    app.new_file();
    assert!(app.snippet.is_none());
}

#[test]
fn snippet_without_editable_stops_places_only_the_caret() {
    let mut app = editor("");
    insert(&mut app, "first");
    assert_eq!(ranges(&app), [(5, 5)]);
    assert!(app.snippet.is_none());
    insert(&mut app, "second$0");
    assert_eq!(ranges(&app), [(11, 11)]);
    assert!(app.snippet.is_none());
}

#[test]
fn snippet_enters_vim_insert_and_escape_leaves_it() {
    let mut app = editor("");
    app.config.vim_enabled = Some(true);
    app.vim_apply_config();
    assert_eq!(app.vim_mode(), Some(winc_vim::Mode::Normal));
    insert(&mut app, r"f(${1:x})");
    assert_eq!(app.vim_mode(), Some(winc_vim::Mode::Insert));
    assert_eq!(ranges(&app), [(2, 3)]);
    app.run(Command::Insert("q".into()));
    assert_eq!(text(&app), "f(q)");
    key(&mut app, NamedKey::Escape, ModifiersState::empty());
    assert!(app.snippet.is_none());
    assert_eq!(app.vim_mode(), Some(winc_vim::Mode::Normal));
}

#[test]
fn snippet_highlight_is_drawn_in_the_editor() {
    let mut app = editor("");
    insert(&mut app, r"f(${1:parameter}, ${2:other})");
    shoot_if_asked(&mut app, "snippet-active");
    let capture = |app: &App| {
        app.frame
            .renderer
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap()
            .pixels
            .clone()
    };
    let active = capture(&app);
    app.snippet.take();
    paint(&mut app);
    let inactive = capture(&app);
    let width = (SIZE.0 * SCALE) as usize;
    let y = (app.layout.text.y * SCALE) as usize;
    let bottom = ((app.layout.text.y + app.fonts.line_height) * SCALE) as usize;
    let left = ((app.layout.text.x + app.text_pad() + 2.0 * app.metrics.cell) * SCALE) as usize;
    let right = left + (9.0 * app.metrics.cell * SCALE) as usize;
    assert!(
        (y..bottom).any(|y| active[y * width + left..y * width + right]
            != inactive[y * width + left..y * width + right])
    );
}
