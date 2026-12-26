//! 幽灵文本的绘制、接受与取消。

use super::*;

fn open_with_ghost(name: &str) -> App {
    let dir = winc_config::files::canonicalize(sample_folder(name)).unwrap();
    let path = dir.join("ghost.rs");
    std::fs::write(&path, "fn main() {\n    let x = 1;\n    let y = 2;\n}\n").unwrap();
    let mut app = app_with(&path, false);
    let doc = app.editor.active_mut().unwrap();
    let at = doc
        .text()
        .rope()
        .unwrap()
        .to_string()
        .find(";\n    let y")
        .unwrap()
        + 1;
    doc.selection = winc_core::Selection::point(at);
    let revision = doc.revision;
    assert!(doc.set_ghost_text("acme.a", revision, at, "0;\n    let z = 3;"));
    app
}

#[test]
fn ghost_text_renders_and_accepts_with_tab() {
    let mut app = open_with_ghost("ghost-render");
    assert_eq!(app.editor.active().unwrap().rows_of(1), 2);
    paint_once(&mut app);
    assert!(app.ghost_key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Tab)));
    assert!(
        text(&app)
            .starts_with("fn main() {\n    let x = 1;0;\n    let z = 3;\n    let y = 2;\n}\n"),
        "{}",
        text(&app)
    );
    assert!(app.editor.active().unwrap().stored_ghost().is_none());
    paint_once(&mut app);
    assert_eq!(app.editor.active().unwrap().rows_of(1), 1);
}

#[test]
fn ghost_text_dismisses_with_escape_without_changing_text() {
    let mut app = open_with_ghost("ghost-dismiss");
    let before = text(&app);
    paint_once(&mut app);
    assert!(app.ghost_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Escape
    )));
    assert_eq!(text(&app), before);
    assert!(app.editor.active().unwrap().stored_ghost().is_none());
    paint_once(&mut app);
}
