//! 文本截短的测试：`fit` 保留的字数与宽度上限，以及路径截短后保留文件名；说明卡片放在所在行的
//! 哪一侧。

use cpui_render::{Font, Renderer};

use super::*;

/// 返回鼠标所在元素的提示（提示所依附的区域与文字）；见 `workspace::panel::tooltip`。
#[cfg(unix)]
pub(crate) fn tooltip(app: &App) -> Option<(Rect, String)> {
    workspace::panel::tooltip(app)
}

/// 回归：`fit` 按字符截，带肤色的 emoji、旗帜会被切开，留下半个。
#[test]
fn fit_never_splits_a_grapheme() {
    let mut renderer =
        Renderer::offscreen(10.0, 10.0, 2.0, Color::hex(0)).expect("测试机上有系统字体");
    renderer.draw(|frame| {
        let size = 13.0;
        let text = "👍🏽👍🏽👍🏽👍🏽e\u{301}e\u{301}e\u{301}";
        let full = frame.measure(Font::ui(size), text);
        for step in 1..20 {
            let max = full * step as f32 / 20.0;
            for middle in [false, true] {
                let out = fit(frame, text, size, max, middle).into_owned();
                let (head, tail) = out.split_once('…').unwrap_or((&out, ""));
                // 截下的两段都是整个字素：开头在原文的字素边界上结束，结尾从字素边界开始。
                let bounds: Vec<usize> = text
                    .grapheme_indices(true)
                    .map(|(i, _)| i)
                    .chain([text.len()])
                    .collect();
                assert!(bounds.contains(&head.len()), "{out:?}");
                assert!(bounds.contains(&(text.len() - tail.len())), "{out:?}");
            }
        }
    });
}

/// 说明卡片放在要求的一侧；那一侧放不下时改放另一侧，不要求优先上方时下方放得下就放下方。
#[test]
fn a_card_prefers_the_requested_side_and_flips_when_it_does_not_fit() {
    let mut app = App::for_test(winc_editor::Editor::default(), Default::default());
    app.layout.window = Rect::new(0.0, 0.0, 800.0, 600.0);
    app.layout.text = Rect::new(0.0, 40.0, 800.0, 500.0);
    let size = (200.0, 80.0);
    let line = |y| Rect::new(100.0, y, 8.0, 20.0);
    let rect = |anchor, above| tooltip::language_rect(&app, anchor, above, size);

    // 行在中部，两侧都放得下。
    let middle = line(300.0);
    assert!(rect(middle, true).bottom() <= middle.y);
    assert!(rect(middle, false).y >= middle.bottom());
    // 首行：上方放不下，要求优先上方时也放在下方。
    let first = line(40.0);
    assert!(rect(first, true).y >= first.bottom());
    // 末行：下方放不下，不要求优先上方时改放上方。
    let last = line(520.0);
    assert!(rect(last, false).bottom() <= last.y);
}
