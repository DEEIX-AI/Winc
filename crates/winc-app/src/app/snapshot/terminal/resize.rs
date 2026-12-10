use super::*;

fn resize_window(app: &mut App, width: f32, height: f32) {
    app.frame.renderer = Some(offscreen(app, (width, height), SCALE));
    app.relayout();
    app.clamp_scroll();
}

#[test]
fn a_terminal_height_resize_keeps_the_scrolled_line_in_place() {
    let mut app = blank_app(false);
    app.terminal.primary.maximized = true;
    let mut output: String = (0..120).map(|i| format!("line {i}\r\n")).collect();
    output.push_str("\x1b[?25lworking…");
    let mut term = show_terminal(&mut app, &output);
    let tab = app.terminal.tab_mut().unwrap();
    let id = tab.id;
    let anchor = tab.history.1 - 8;
    tab.scroll_to(anchor, 0);
    serve(&mut app, &term);
    let visible = |app: &App| {
        let tab = app.terminal.tab().unwrap();
        assert_eq!(tab.top(), anchor);
        assert_eq!(
            tab.line(tab.top()).unwrap().trimmed(),
            &format!("line {anchor}")
        );
    };
    visible(&app);

    let lh = app.fonts.terminal_line_height;
    for height in [SIZE.1 - 8.0 * lh, SIZE.1] {
        let old_rows = app.terminal.tab().unwrap().rows.len();
        resize_window(&mut app, SIZE.0, height);
        let size = app.terminal_size();
        assert_ne!(usize::from(size.rows), old_rows);
        visible(&app);

        term.resize(size);
        let frame = term.take_frame().unwrap();
        assert!(!frame.full);
        app.terminal_message(FromHelper::Frame { tab: id, frame });
        visible(&app);
    }
}

/// 大小连续变化时（例如拖着窗口边缘）：静止之后的第一次变化立即发，紧接着的变化等大小稳定后
/// 只发最后的尺寸；中途回到已发出的尺寸时不发。
#[test]
fn rapid_size_changes_send_only_the_final_size() {
    let dir = sample_folder("terminal-resize-burst");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    let log = app.attach_recording_helper(&dir);
    let resized = |app: &App| {
        (app.sent_to_helper(&log).iter())
            .filter_map(|m| match m {
                winc_pty::protocol::ToHelper::Resize { size, .. } => Some(size.cols),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    settle_terminal_size(&mut app);
    let start = app.terminal_size().cols;
    let toggle = |app: &mut App| {
        app.toggle_sidebar();
        app.relayout();
        // 上一个尺寸重排好的一帧已经回来。
        app.terminal.tabs[0].resizing = None;
    };
    toggle(&mut app);
    let wide = app.terminal_size().cols;
    assert_ne!(wide, start);
    assert_eq!(resized(&app), [wide]);
    // 紧接着的几次变化：调试构建中两次之间可能超过 `RESIZE_SETTLE`，先把上一次变化记为刚刚发生。
    for _ in 0..3 {
        let tab = &mut app.terminal.tabs[0];
        tab.settling = tab
            .settling
            .map(|(size, _)| (size, std::time::Instant::now()));
        toggle(&mut app);
    }
    assert_eq!(resized(&app), [wide], "仍在变化时不发");
    settle_terminal_size(&mut app);
    assert_eq!(resized(&app), [wide, start]);
    std::fs::remove_dir_all(&dir).unwrap();
}
