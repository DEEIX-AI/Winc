//! 编辑区滚动与焦点的测试：平滑滚动途中点击的落点，以及窗口未获得焦点时按键恢复光标。

use super::*;
use crate::app::Clock;
use crate::app::animation::SCROLL_GLIDE;
use crate::app::scroll::ScrollGlide;

/// 打开一个 480 行的文件并绘制一帧，返回界面与目录。
///
/// 文件内容是同构的：60 个 8 行的小函数，第 `i` 个从第 `i * 8` 行开始，每行都短于一屏的宽度。
/// 期望的行号可由序号直接算出；480 行远超一屏高度，跳转需要滚过若干屏才能到达。
fn long_file(name: &str) -> (App, PathBuf) {
    let dir = search_folder(name);
    let mut src = String::new();
    for i in 0..60 {
        src.push_str(&format!(
            "fn item_{i}(config: &Config) -> usize {{\n    if config.enabled {{\n        config.value + {i}\n    }} else {{\n        0\n    }}\n}}\n\n"
        ));
    }
    std::fs::write(dir.join("src/long.rs"), src).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/long.rs"));
    paint(&mut app);
    (app, dir)
}

fn scroll(app: &App) -> f64 {
    app.editor.active().unwrap().scroll_line
}

/// 回归：从外部打开文件后窗口持有焦点，但最后收到的焦点事件是失去焦点，按键时不显示光标。
#[test]
fn input_to_an_unfocused_window_brings_back_the_caret() {
    let dir = sample_folder("focus-from-input");
    let path = dir.join("a.txt");
    std::fs::write(&path, "one\ntwo\n").unwrap();
    let mut app = app_with(&path, false);
    // 焦点在别处或窗口不在前台时，编辑区按无焦点绘制（选区变淡、当前行不高亮）。
    app.focus = Focus::Tree;
    app.window.focused = true;
    assert!(!app.editor_focused());
    app.focus = Focus::Editor;
    app.window.focused = false;
    assert!(!app.editor_focused());
    app.notice_focus_from_input();
    assert!(app.window.focused && app.editor_focused());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：跳转的平滑滚动进行中点击编辑区，光标落在屏幕上指针下的行，而不是滚动结束后在该处的行。
#[test]
fn a_click_during_a_glide_lands_on_the_line_under_the_pointer() {
    let (mut app, dir) = long_file("glide-click");
    let target = 300.0;
    app.set_active_scroll(target);
    let glide = ScrollGlide {
        doc: app.editor.active().unwrap().id,
        from: 0.0,
        clock: Clock::frozen(SCROLL_GLIDE / 2, SCROLL_GLIDE),
    };
    let shown = glide.shown(target);
    app.scroll.glide = Some(glide);

    // 点在文本区第 3 个显示行的中间。
    let text = app.layout.text;
    let lh = app.fonts.line_height;
    app.on_mouse_move(text.x + 40.0, text.y + 2.5 * lh);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);

    assert!(app.scroll.glide.is_none());
    assert_eq!(scroll(&app), shown);
    let doc = app.editor.active().unwrap();
    let (line, _) = doc.text().pos_to_line_col(doc.selection.head);
    assert_eq!(line, (shown + 2.5).floor() as usize);
    let _ = std::fs::remove_dir_all(&dir);
}
