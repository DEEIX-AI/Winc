//! 拖动差异分界线时，两侧分别按各自的文字区宽度断行。

use super::*;
use winc_editor::diff_view::{DiffSide, DiffView, LEFT, RIGHT};

#[test]
fn dragging_the_diff_split_wraps_each_side_to_its_own_width() {
    let dir = sample_folder("diff-split-wrap");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.word_wrap = Some(true);
    let text = format!("let message = \"{}\";\n", "long message ".repeat(16));
    let language = winc_syntax::detect("a.rs");
    for old in ["", text.as_str()] {
        let view = DiffView::new(
            DiffSide::new("old", old, None, language),
            DiffSide::new("new", &text, None, language),
        );
        app.editor.show_diff("a.rs", view);
        app.diff.split_share = None;
        paint(&mut app);
        let ribbon = app
            .hits
            .diff
            .iter()
            .find(|(_, t)| *t == DiffTarget::Split)
            .unwrap()
            .0;
        let (x, y) = (ribbon.x + ribbon.w / 2.0, ribbon.y + 10.0);
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        for delta in [-220.0, 220.0] {
            app.on_mouse_move(x + delta, y);
            paint(&mut app);
            let view = app.editor.active().unwrap().diff.as_deref().unwrap();
            let parts = app.diff_parts(view);
            let cols = parts.wrap_columns(app.metrics.cell);
            for side in [LEFT, RIGHT] {
                if side == LEFT && old.is_empty() {
                    continue;
                }
                let chars: Vec<_> = text.trim_end().chars().collect();
                assert_eq!(
                    view.breaks(side, 0),
                    winc_core::wrap::breaks(&chars, cols[side], app.editor.active_tab_width()),
                    "side {side}, delta {delta}, missing old {}",
                    old.is_empty()
                );
            }
            if delta < 0.0 && old.is_empty() {
                shoot_if_asked(&mut app, "diff-split-wrap-fixed");
            }
        }
        app.on_mouse_up(MouseButton::Left);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn combined_diffs_use_each_sections_pane_widths() {
    use crate::app::git::combined::Body;

    let Some((mut app, root)) = git_app("combined-diff-wrap", true) else {
        return;
    };
    let text = format!("let message = \"{}\";\n", "long message ".repeat(16));
    std::fs::write(root.join("src/main.rs"), &text).unwrap();
    app.git_refresh();
    app.config.word_wrap = Some(true);
    app.diff.split_share = Some(0.25);
    assert!(app.run_action(Action::GitShowAllChanges));
    paint(&mut app);
    let body = app.combined_parts().body;
    let tab = app.combined_tab().unwrap();
    assert!(!tab.sections.is_empty());
    for section in &tab.sections {
        let Body::Ready(view) = &section.body else {
            panic!("差异未就绪");
        };
        let parts =
            crate::app::diff::diff_parts(body, view, app.metrics.cell, app.diff.split_share);
        let cols = parts.wrap_columns(app.metrics.cell);
        for side in [LEFT, RIGHT] {
            assert_eq!(
                view.wrap(side),
                Some((cols[side], app.editor.active_tab_width()))
            );
        }
    }
    std::fs::remove_dir_all(&root).unwrap();
}
