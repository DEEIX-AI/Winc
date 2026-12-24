//! 终端链接的测试：`file://` 地址换成路径和位置，OSC 8 链接的范围和位置，Windows 盘符路径按
//! 打开的目录所在的主机解析。

use super::*;

/// 把输出喂给终端仿真，返回显示它的标签（带上 OSC 8 链接的地址）。
fn terminal(output: &str) -> TermTab {
    let mut term = winc_pty::Terminal::new(80, 2, 0);
    term.feed(output.as_bytes());
    let frame = term.take_frame().unwrap();
    let mut tab = TermTab::new(
        1,
        winc_pty::protocol::Size {
            cols: frame.cols,
            rows: frame.rows,
            ..Default::default()
        },
    );
    tab.apply(frame);
    for event in term.take_events() {
        if let winc_pty::protocol::Event::Link(id, uri) = event {
            tab.set_link(id, uri);
        }
    }
    tab
}

/// 网址紧挨正文时，外层右括号不属于链接，后一个网址仍指向自己的地址。
#[test]
fn adjacent_terminal_links_open_only_their_own_urls() {
    let first = "https://example.org/a_(b)";
    let second = "http://[::1]/指南";
    let text = format!("[a]({first})见{second}，继续");
    let tab = terminal(&text);
    let at = |part: &str| {
        let col = col_at(&text, text.find(part).unwrap());
        link_at(&tab, 0, col, None, true, &|_, _| false).map(|(_, _, target)| target)
    };
    assert_eq!(at(first), Some(Target::Url(first.into())));
    assert_eq!(at(")见"), None);
    assert_eq!(at("指南"), Some(Target::Url(second.into())));
}

/// 括号里的文件路径和行号锚点指向同一位置，查找文件时只用路径。
#[test]
fn plain_file_links_include_the_line_anchor_in_the_click_target() {
    let root = std::env::temp_dir();
    let path = root.join("router").join("relay.go");
    let tab = terminal("(router/relay.go#L74)");
    let at = |col| link_at(&tab, 0, col, Some(&root), true, &|p, _| p == path);
    let end = "(router/relay.go#L74".len();
    let target = Target::File {
        path: path.clone(),
        line: Some(74),
        col: None,
    };
    assert_eq!(at(1), Some((1, end, target.clone())));
    assert_eq!(at(end - 1), Some((1, end, target)));
    assert_eq!(at(end), None);
}

/// OSC 8 链接：编号相同的样式段合成一段，止于最后一个字，宽字符、组合字符按格计；地址里没有位置
/// 时取显示文字里跟在文件名后的，或紧跟在链接后面的（算作链接），不从下一个链接里取；网址后面的
/// 不算。
#[test]
fn osc8_links_span_their_text_and_take_the_nearby_position() {
    let at = |tab: &TermTab, col| link_at(tab, 0, col, None, false, &|_, _| false);
    let file = |path: &str, line, col| Target::File {
        path: PathBuf::from(path),
        line,
        col,
    };
    let tab = terminal("\x1b]8;;file:///w/a.rs\x07文e\u{301}\x1b[31m.rs\x1b]8;;\x07:42:5 x");
    for col in 0..11 {
        assert_eq!(
            at(&tab, col),
            Some((0, 11, file("/w/a.rs", Some(42), Some(5))))
        );
    }
    assert_eq!(at(&tab, 11), None);

    let tab = terminal("\x1b]8;;file:///w/a.rs\x07a.rs(42,5)\x1b]8;;\x07");
    assert_eq!(
        at(&tab, 0),
        Some((0, 10, file("/w/a.rs", Some(42), Some(5))))
    );
    let tab = terminal("\x1b]8;;file:///w/a.rs#L7\x07a.rs:42\x1b]8;;\x07");
    assert_eq!(at(&tab, 0), Some((0, 7, file("/w/a.rs", Some(7), None))));
    let tab = terminal("\x1b]8;;file:///w/notes%3A3\x07notes:3\x1b]8;;\x07");
    assert_eq!(at(&tab, 0), Some((0, 7, file("/w/notes:3", None, None))));

    let tab = terminal("\x1b]8;;file:///w/a.rs\x07a.rs\x1b]8;;file:///w/b.rs\x07:42\x1b]8;;\x07");
    assert_eq!(at(&tab, 0), Some((0, 4, file("/w/a.rs", None, None))));
    assert_eq!(at(&tab, 4), Some((4, 7, file("/w/b.rs", None, None))));

    let tab = terminal("\x1b]8;;https://example.com/\x07site\x1b]8;;\x07:42");
    let url = Target::Url("https://example.com/".into());
    assert_eq!(at(&tab, 0), Some((0, 4, url)));
    assert_eq!(at(&tab, 5), None);
}
