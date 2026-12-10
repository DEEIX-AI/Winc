//! `swatches` 模块的测试：哪些写法认作颜色。

use super::*;
use crate::document::DocumentId;

/// 每个用例为（文件名，一行文字，按出现顺序的颜色）。
#[test]
fn colors_are_recognised_by_form_and_position() {
    let red = [255, 0, 0, 255];
    let cases: &[(&str, &str, &[[u8; 4]])] = &[
        (
            "a.css",
            "a { color: #f00; background: #FF000080 }",
            &[red, [255, 0, 0, 128]],
        ),
        (
            "a.css",
            "b { color: rgb(255 0 0 / 50%); fill: hsl(0, 100%, 50%) }",
            &[[255, 0, 0, 128], red],
        ),
        ("a.css", "#add { }  /* #ff0000 rgb(1, 2, 3) */", &[]),
        (
            "a.js",
            "const c = \"#ff0000\"; this.#abc = 1; // #fff",
            &[red],
        ),
        ("a.md", "见 #123 与 &#169;，rgb(var(--x))", &[]),
        ("a.txt", "#12345 xrgb(1, 2, 3) rgb(1, 2)", &[]),
    ];
    for (name, line, colors) in cases {
        let mut doc = Document::from_text(DocumentId(1), line);
        doc.set_language(name);
        let first = 0..1;
        doc.update_swatches(std::slice::from_ref(&first), true);
        let found: Vec<_> = doc.swatches_on(0).map(|(_, color)| color).collect();
        assert_eq!(&found, colors, "{name}: {line}");
    }
}
