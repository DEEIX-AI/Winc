use super::*;

fn changed(text: &str, lines: Range<usize>) -> String {
    toggle_tasks(text, lines)
        .into_iter()
        .map(|line| line.text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// 普通行加上未勾选的勾选框，已有的勾选框逐行切换（含大写的 `X`）；列表记号、引用、缩进和
/// 勾选框后的空白不变，空行不变，`\r` 不算入正文。
#[test]
fn each_line_toggles_its_own_checkbox() {
    let text = "你好\n- [ ] 待办\n- [X] 大写\n  8) [x]  完成\n> > +\t[ ]\t你好\n> 普通\n\n  缩进\r";
    assert_eq!(
        changed(text, 0..8),
        "- [ ] 你好\n- [x] 待办\n- [ ] 大写\n  8) [ ]  完成\n> > +\t[x]\t你好\n> - [ ] 普通\n\n  - [ ] 缩进"
    );
    for (text, before, after) in [("中文", 0, 6), ("> 2. 中文", 5, 9), ("- [X]\t中文", 6, 6)]
    {
        let line = &toggle_tasks(text, 0..1)[0];
        assert_eq!((line.old_start, line.new_start), (before, after), "{text}");
        assert_eq!(&text[before..], &line.text[after..]);
    }
}

/// 代码块中的行不变，选区从代码块里开始时也一样；没有闭合的围栏到文末都是代码。
#[test]
fn code_blocks_are_left_alone() {
    for text in [
        "```md\n- [ ] code\n```\n\n正文",
        "> ```md\n> - [ ] code\n> ```\n\n正文",
        "    code\n    - [ ] code\n\n正文",
    ] {
        let expected = text.replacen("正文", "- [ ] 正文", 1);
        assert_eq!(changed(text, 0..text.lines().count()), expected, "{text}");
        assert_eq!(changed(text, 1..2), text.lines().nth(1).unwrap(), "{text}");
    }
    assert_eq!(changed("a\n```\n- [ ] code", 2..3), "- [ ] code");
}
