//! 终端中查找的测试：查找条、匹配的高亮与跳转。

use super::*;

/// 软换行的内容拼接后查找，匹配可以跨两行；查找条打开期间的新输出也会被查找，当前匹配保持不变。
#[test]
fn find_covers_wrapped_lines_and_new_output() {
    let mut app = blank_app(true);
    show_terminal(&mut app, "");
    let cols = usize::from(app.terminal_size().cols);
    // 「needle」跨在第一行行尾和第二行行首。
    let wrapped = format!("{}needle\r\n", "x".repeat(cols - 3));
    let mut term = add_tab(&mut app, "zsh", &wrapped);
    assert!(press(&mut app, &["term"], Char('f')));
    app.terminal.find.as_mut().unwrap().loaded = true;
    app.edit_field(|field| {
        field.set_text("needle");
        true
    });
    let find = app.terminal.find.as_ref().unwrap();
    assert_eq!(find.matches.len(), 1);
    let (from, to) = find.matches[0];
    assert_eq!((to.line - from.line, from.col, to.col), (1, cols - 3, 3));
    paint(&mut app);

    // 新输出：重新查找后结果增加，当前匹配保持原位置。
    term.feed(b"needle again\r\n");
    let id = app.terminal.tab().unwrap().id;
    app.terminal_message(FromHelper::Frame {
        tab: id,
        frame: term.take_frame().unwrap(),
    });
    app.terminal_find_tick();
    let find = app.terminal.find.as_ref().unwrap();
    assert_eq!(find.matches.len(), 2);
    assert_eq!(find.matches[find.current.unwrap()], (from, to));

    // 间隔内再次输出：暂不查找，也不逐帧重绘，间隔到期时唤醒一次。
    term.feed(b"needle more\r\n");
    app.terminal_message(FromHelper::Frame {
        tab: id,
        frame: term.take_frame().unwrap(),
    });
    assert!(!app.terminal_find_tick());
    assert_eq!(app.terminal.find.as_ref().unwrap().matches.len(), 2);
    let now = std::time::Instant::now();
    let due = app.terminal_find_wake(now).expect("等到间隔结束");
    assert!(due > now && due <= now + std::time::Duration::from_millis(250));
    assert_eq!(
        app.terminal_find_wake(due),
        None,
        "到期后请求重绘，不再等待"
    );
}
