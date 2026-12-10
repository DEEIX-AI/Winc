//! 在差异中转到定义、查找符号的测试。

use winc_editor::diff_view::{DiffSide, DiffView, LEFT, RIGHT, ReadSelection};

use super::*;

/// 打开 `dir` 中 `src/main.rs` 的差异：左侧是改动前的内容，右侧是工作区中的这个文件。
fn main_diff(dir: &Path) -> App {
    let main = winc_editor::canonical_path(&dir.join("src/main.rs"));
    std::fs::write(
        &main,
        "fn helper() {}\n\nfn main() {\n    helper();\n    shared();\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn shared() {}\n").unwrap();
    let old = "fn main() {\n    shared();\n}\n";
    let new = std::fs::read_to_string(&main).unwrap();
    let rust = winc_syntax::detect("main.rs");
    let mut app = app_with(dir, false);
    let view = DiffView::new(
        DiffSide::new("HEAD", old, None, rust),
        DiffSide::new("main.rs", &new, Some(main), rust),
    );
    app.editor.show_diff("main.rs", view);
    paint(&mut app);
    app
}

/// 把只读光标放到差异第 `side` 侧第 `line` 行第 `col` 列。
fn read_caret(app: &mut App, side: usize, line: usize, col: usize) {
    let view = app
        .editor
        .active_mut()
        .unwrap()
        .diff
        .as_deref_mut()
        .unwrap();
    let pos = view.side(side).text.line_to_char(line) + col;
    view.editing = false;
    view.read_selection = Some(ReadSelection {
        side,
        range: (pos, pos),
    });
}

/// 当前标签的名字。
fn active_name(app: &App) -> String {
    app.editor.active().unwrap().name().into_owned()
}

/// 右侧文件中选中的文字。
fn selected(app: &App) -> String {
    let doc = app.diff_navigation_doc().unwrap();
    doc.text_range(doc.selection.from(), doc.selection.to())
        .unwrap_or_default()
}

/// 右侧的名字交给文件的文档查找：定义在同一文件中时差异中的光标移过去，在其他文件中时打开
/// 那个文件；只读的左侧按名字在项目中查找。
#[test]
fn definitions_are_found_from_either_side_of_a_diff() {
    let dir = sample_folder("diff-navigate-definition");
    let mut app = main_diff(&dir);

    read_caret(&mut app, RIGHT, 3, 5);
    app.go_to_definition();
    assert!(app.editor.active().unwrap().diff.is_some());
    assert_eq!(selected(&app), "helper");
    assert_eq!(app.diff_caret_place(), Some((RIGHT, 0)));

    read_caret(&mut app, RIGHT, 4, 5);
    app.go_to_definition();
    assert_eq!(active_name(&app), "lib.rs");

    app.editor.active = app.editor.documents.iter().position(|d| d.diff.is_some());
    read_caret(&mut app, LEFT, 1, 5);
    app.go_to_definition();
    assert_eq!(active_name(&app), "lib.rs");
    let _ = std::fs::remove_dir_all(&dir);
}
