//! 多光标与列选择的测试：键位表中的快捷键、`⌥` 单击、`⇧⌥` 拖动与中键拖动、多光标的复制粘贴。

use super::*;
use crate::app::snapshot::editor::navigation::press;
use crate::keymap::{Action, KeyCode, Os};
use winit::keyboard::ModifiersState;

/// 测试样本：6 行长短不一的 Rust 代码，用于区分列位置与行尾。
const CODE: &str = "fn main() {\n    let alpha = 1;\n    let beta = 2;\n    let gamma = 3;\n    println!(\"{alpha} {beta} {gamma}\");\n}\n";

/// 打开内容为 [`CODE`] 的 `src/main.rs` 并绘制一帧，返回界面与目录。
fn cursors_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    std::fs::write(dir.join("src/main.rs"), CODE).unwrap();
    let mut app = app_with(&dir.join("src/main.rs"), dark);
    app.focus = Focus::Editor;
    paint(&mut app);
    (app, dir)
}

/// 返回第 `line` 行第 `col` 列（均从 0 起）的窗口坐标：该格的左边缘、行的垂直中心。
fn point(app: &App, line: usize, col: usize) -> (f32, f32) {
    let t = app.layout.text;
    let doc = app.editor.active().unwrap();
    (
        t.x + TEXT_PAD - doc.scroll_x + col as f32 * app.metrics.cell,
        t.y + ((line as f64 - doc.scroll_line) as f32 + 0.5) * app.fonts.line_height,
    )
}

fn text(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    doc.text_range(0, usize::MAX).unwrap()
}

/// 返回各选区（按位置排序）的（行，列）两端：（起点，光标端）。
fn carets(app: &App) -> Vec<((usize, usize), (usize, usize))> {
    let doc = app.editor.active().unwrap();
    let at = |pos| doc.text().pos_to_line_col(pos);
    doc.selections()
        .0
        .iter()
        .map(|s| (at(s.anchor), at(s.head)))
        .collect()
}

/// 位置 `pos`（行，列）处的光标，起点与终点相同。
fn caret(pos: (usize, usize)) -> ((usize, usize), (usize, usize)) {
    (pos, pos)
}

#[test]
fn copy_and_paste_with_several_cursors() {
    let (mut app, dir) = cursors_app("cursor-clipboard", false);
    let doc = app.editor.active_mut().unwrap();
    let start = |line| doc.text().line_start(line);
    let all = vec![
        Selection::new(start(1) + 8, start(1) + 13),
        Selection::new(start(2) + 8, start(2) + 12),
        Selection::new(start(3) + 8, start(3) + 13),
    ];
    doc.set_selections(all, 2);

    // 复制：各选区的文字以换行符连接。粘贴到三个光标处时，每个光标各得一行。
    app.copy(false);
    assert_eq!(app.clipboard.copied.as_deref(), Some("alpha\nbeta\ngamma"));
    app.run(Command::LineEnd { extend: false });
    app.paste();
    assert!(
        text(&app).contains("let alpha = 1;alpha\n    let beta = 2;beta\n    let gamma = 3;gamma")
    );
    app.run(Command::Undo);

    // 剪切只删除选中的文字；光标处没有选区时复制整行。
    app.run(Command::LineStart { extend: true });
    app.copy(true);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("let alpha = 1;\nlet beta = 2;\nlet gamma = 3;")
    );
    assert!(text(&app).contains("{\n    \n    \n    \n    println!"));
    app.run(Command::Undo);
    app.run(Command::LineEnd { extend: false });
    app.copy(false);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("    let alpha = 1;\n    let beta = 2;\n    let gamma = 3;\n")
    );
    // 整行粘贴：剪贴板的行数与光标数相同，每个光标所在行的上方各插入一行。
    app.paste();
    assert!(
        text(&app).contains(
            "    let alpha = 1;\n    let alpha = 1;\n    let beta = 2;\n    let beta = 2;"
        )
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn line_ends_cursor_undo_and_keyboard_columns() {
    crate::app::snapshot::use_vscode_keys();
    let (mut app, dir) = cursors_app("cursor-more", false);
    let start = |app: &App, line| app.editor.active().unwrap().text().line_start(line);

    // ⇧⌥I：选中第 1 到第 3 行，每一行行尾各一个光标，同时插入注释。
    let (a, b) = (start(&app, 1), start(&app, 3) + 18);
    app.select(a, b);
    assert!(press(&mut app, &["shift", "alt"], KeyCode::Char('i')));
    assert_eq!(
        carets(&app),
        [caret((1, 18)), caret((2, 17)), caret((3, 18))]
    );

    // ⌘U 恢复添加光标之前的选区，「光标重做」重做该操作。
    assert!(press(&mut app, &["cmd"], KeyCode::Char('u')));
    assert_eq!(carets(&app), [((1, 0), (3, 18))]);
    assert!(app.run_action(crate::keymap::Action::CursorRedo));
    assert_eq!(carets(&app).len(), 3);
    app.run(Command::Insert(" //".into()));
    assert!(text(&app).contains("let alpha = 1; //\n    let beta = 2; //\n    let gamma = 3; //"));
    app.run(Command::Undo);

    // ⇧⌥⌘↓ 两次、⇧⌥⌘→ 三次：从光标处框出三行三列。Linux 上这些组合键用于复制行，
    // 该命令没有默认快捷键。
    if Os::CURRENT != Os::Linux {
        let column: &[&str] = if Os::CURRENT == Os::Mac {
            &["cmd", "shift", "alt"]
        } else {
            &["ctrl", "shift", "alt"]
        };
        let at = start(&app, 1) + 8;
        app.select(at, at);
        assert!(press(&mut app, column, KeyCode::Down));
        press(&mut app, column, KeyCode::Down);
        for _ in 0..3 {
            press(&mut app, column, KeyCode::Right);
        }
        assert_eq!(
            carets(&app),
            [((1, 8), (1, 11)), ((2, 8), (2, 11)), ((3, 8), (3, 11))]
        );
    }

    // ⌥ 拖动：在已有选区之外再添加一个选区。
    app.select(start(&app, 1) + 8, start(&app, 1) + 13);
    app.pointer.modifiers = ModifiersState::ALT;
    let (x, y) = point(&app, 3, 8);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    let (x, y) = point(&app, 3, 13);
    app.on_mouse_move(x, y);
    app.on_mouse_up(MouseButton::Left);
    app.pointer.modifiers = ModifiersState::empty();
    assert_eq!(carets(&app), [((1, 8), (1, 13)), ((3, 8), (3, 13))]);

    // 查找条打开时 ⌥↩ 把全部查找结果变成选区，焦点回到编辑区。
    app.run_action(Action::Find);
    app.bars.find.input.set_text("let");
    app.bars.search.query = "let".into();
    app.search_changed();
    assert!(press(&mut app, &["alt"], KeyCode::Enter));
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(
        carets(&app),
        [((1, 4), (1, 7)), ((2, 4), (2, 7)), ((3, 4), (3, 7))]
    );
    app.close_search();
    assert!(!press(&mut app, &["alt"], KeyCode::Enter));

    let _ = std::fs::remove_dir_all(&dir);
}
