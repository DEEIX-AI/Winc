use super::*;

fn changed(text: &str, lines: Range<usize>) -> String {
    toggle_tasks(text, lines)
        .into_iter()
        .map(|line| line.text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn task_states_toggle_individually_without_removing_the_checkbox() {
    let text = "你好\n- [ ] 待办\n- [x] 完成\n- [X] 大写\n- [ ]\n- [x]\n";
    assert_eq!(
        changed(text, 0..7),
        "- [ ] 你好\n- [x] 待办\n- [ ] 完成\n- [ ] 大写\n- [x]\n- [ ]\n"
    );
}

#[test]
fn tasks_keep_list_markers_quotes_indentation_and_whitespace() {
    let text = "  7) 正文\n  8) [X]  完成\n\n> > +\t[ ]\t你好\n> * 待办\n> 普通\n\n  缩进";
    assert_eq!(
        changed(text, 0..8),
        "  7) [ ] 正文\n  8) [ ]  完成\n\n> > +\t[x]\t你好\n> * [ ] 待办\n> - [ ] 普通\n\n  - [ ] 缩进"
    );
}

#[test]
fn code_is_protected_even_when_the_selection_starts_inside_it() {
    for text in [
        "```md\n- [ ] code\n```\n\n正文",
        "~~~~md\n- [ ] code\n~~~~\n\n正文",
        "> ```md\n> - [ ] code\n> ```\n\n正文",
        "- item\n\n      - [ ] code\n\n正文",
        "    code\n    - [ ] code\n\n正文",
    ] {
        let total = text.lines().count();
        let expected = text
            .replacen("正文", "- [ ] 正文", 1)
            .replacen("- item", "- [ ] item", 1);
        assert_eq!(changed(text, 0..total), expected, "{text}");
        assert_eq!(changed(text, 1..2), text.lines().nth(1).unwrap(), "{text}");
    }
    let unclosed = "before\n```\n- [ ] code\n- [x] code";
    assert_eq!(changed(unclosed, 2..4), "- [ ] code\n- [x] code");
}

#[test]
fn blank_lines_and_crlf_are_not_added_to_task_content() {
    let text = "\r\n  \r\n\t\r\n- [ ] hello\r\n";
    assert_eq!(changed(text, 0..5), "\n  \n\t\n- [x] hello\n");
}

#[test]
fn content_offsets_follow_new_prefixes_and_preserve_existing_task_spacing() {
    for (text, before, after) in [
        ("中文", 0, 6),
        ("> 2. 中文", 5, 9),
        ("- [ ]  中文", 7, 7),
        ("- [X]\t中文", 6, 6),
    ] {
        let line = &toggle_tasks(text, 0..1)[0];
        assert_eq!(line.old_start, before, "{text}");
        assert_eq!(line.new_start, after, "{text}");
        assert_eq!(&text[before..], &line.text[after..]);
    }
}
