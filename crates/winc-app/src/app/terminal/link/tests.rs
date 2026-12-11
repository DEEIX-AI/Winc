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

/// 路径末尾的 `:行[:列]` 和片段中的行号锚点是位置，查询不属于路径；编码过的 `#`、`:`，以及
/// 编译器输出才有的 `(行)` 仍是文件名。
#[test]
fn file_urls_become_paths_and_positions() {
    for (url, path, line, col) in [
        (
            "file://host/Users/a%20b/x.rs",
            "/Users/a b/x.rs",
            None,
            None,
        ),
        ("file:///w/a.rs:42:5", "/w/a.rs", Some(42), Some(5)),
        ("file:///C:/w/a.rs:42", "/C:/w/a.rs", Some(42), None),
        ("file:///w/a.rs#L42C5", "/w/a.rs", Some(42), Some(5)),
        ("file:///w/a.rs#42", "/w/a.rs", Some(42), None),
        ("file:///w/a.rs?raw=1#top", "/w/a.rs", None, None),
        ("file:///w/a%23L4%3A5.rs", "/w/a#L4:5.rs", None, None),
        ("file:///w/report(2)", "/w/report(2)", None, None),
    ] {
        let (found, pos) = file_url(url).unwrap();
        assert_eq!(
            (found, line_col(pos)),
            (PathBuf::from(path), (line, col)),
            "{url}"
        );
    }
    assert_eq!(file_url("https://x"), None);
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

/// 不带分隔符的词（目录、没有扩展名的文件）按是否存在认，只在按住修饰键时；开头的 `~` 是主目录。
#[test]
fn plain_names_link_only_while_held_and_tilde_is_the_home_directory() {
    let tab = terminal("ls: src ~/work ok");
    let exists = |path: &Path, _: bool| path.ends_with("src") || path.ends_with("work");
    let root = Some(Path::new("/w"));
    let at = |col, held| link_at(&tab, 0, col, root, held, &exists);
    assert_eq!(at(5, false), None, "不按键时不查词");
    let Some((start, end, Target::File { path, .. })) = at(5, true) else {
        panic!("按住修饰键时 `src` 是链接");
    };
    assert_eq!((start, end), (4, 7));
    assert_eq!(path, Path::new("/w/src"));
    assert_eq!(at(0, true), None, "不存在的词不是链接");

    let home = crate::app::workspace::picker::home_dir().unwrap();
    let Some((.., Target::File { path, .. })) = at(10, false) else {
        panic!("`~/work` 不按键也是链接");
    };
    assert_eq!(path, home.join("work"));
    assert_eq!(expand_home(None, "~"), Some(home));
    assert_eq!(expand_home(None, "~user/x"), None);
}
