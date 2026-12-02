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

#[test]
fn a_read_only_diff_finds_a_split_declaration_in_a_project_header() {
    let dir = sample_folder("diff-split-declaration");
    let main = dir.join("main.cpp");
    std::fs::write(&main, "").unwrap();
    std::fs::write(
        dir.join("api.hpp"),
        "struct Api {\n    void\n    run();\n};\n",
    )
    .unwrap();
    let cpp = winc_syntax::detect("main.cpp");
    let view = DiffView::new(
        DiffSide::new(
            "HEAD",
            "void use(Api& api) {\n    api.run();\n}\n",
            None,
            cpp,
        ),
        DiffSide::new("main.cpp", "", Some(main), cpp),
    );
    let mut app = app_with(&dir, false);
    app.editor.show_diff("main.cpp", view);
    read_caret(&mut app, LEFT, 1, 9);
    app.go_to_definition();
    assert_eq!(active_name(&app), "api.hpp");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.from()), (2, 4));
    assert_eq!(
        doc.text_range(doc.selection.from(), doc.selection.to())
            .unwrap(),
        "run"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// `⌘` 单击（其他平台为 `Ctrl` 单击）右侧的名字：转到定义，不拖选。
#[test]
fn a_jump_click_in_a_diff_goes_to_the_definition() {
    use crate::app::diff::DIFF_TEXT_PAD;
    use winit::keyboard::ModifiersState;

    let dir = sample_folder("diff-navigate-click");
    let mut app = main_diff(&dir);
    let (x, y) = {
        let view = app.editor.active().unwrap().diff.as_deref().unwrap();
        let parts = app.diff_parts(view);
        let row = view.row_of(RIGHT, 3) as f32;
        let pane = parts.panes[RIGHT].text;
        let x = pane.x + DIFF_TEXT_PAD + 6.3 * app.metrics.cell;
        (x, parts.body.y + (row + 0.5) * app.fonts.line_height)
    };
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(selected(&app), "helper");
    assert_eq!(app.diff_caret_place(), Some((RIGHT, 0)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 转到符号列出光标所在一侧的符号，选中后差异中的光标移到该符号。
#[test]
fn symbols_of_the_caret_side_are_listed_in_a_diff() {
    let dir = sample_folder("diff-navigate-symbols");
    let mut app = main_diff(&dir);
    let names = |app: &App| -> Vec<String> {
        let list = app.overlays.picker.symbols.as_ref().unwrap();
        (app.overlays.picker.hits.iter())
            .map(|&i| list.items[i].name.clone())
            .collect()
    };

    read_caret(&mut app, LEFT, 0, 0);
    app.open_symbols();
    assert_eq!(names(&app), ["main"]);
    app.close_picker();

    read_caret(&mut app, RIGHT, 0, 0);
    app.open_symbols();
    assert_eq!(names(&app), ["helper", "main"]);
    app.overlays.picker.input.set_text("@main");
    app.picker_refresh();
    app.symbols_accept();
    assert_eq!(selected(&app), "main");
    assert_eq!(app.diff_caret_place(), Some((RIGHT, 2)));
    let _ = std::fs::remove_dir_all(&dir);
}
