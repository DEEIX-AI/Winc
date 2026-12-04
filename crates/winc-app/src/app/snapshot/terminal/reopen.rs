use std::time::Duration;

use super::*;
use crate::app::{StatusItem, animation::Clock, animation::SIDEBAR_ANIMATION};
use winc_pty::protocol::ToHelper;

#[test]
fn reopening_the_right_terminal_at_the_live_bottom_preserves_the_view() {
    let dir = sample_folder("terminal-reopen-right-live");
    let mut app = blank_app(false);
    app.config.terminal_right = Some(true);
    let mut term = show_terminal(&mut app, "\x1b[?25l");
    let size = app.terminal_size();
    let id = app.terminal.tab().unwrap().id;
    let screen = |label: &str| {
        (0..size.rows)
            .map(|row| format!("{label} {row}"))
            .collect::<Vec<_>>()
            .join("\r\n")
    };
    let log = app.attach_recording_helper(&dir);
    let mut seen = 0;
    let mut credit = true;
    let mut deliver = |app: &mut App, term: &mut winc_pty::Terminal| {
        let messages = app.sent_to_helper(&log);
        for message in &messages[seen..] {
            match message {
                ToHelper::Credit { tab } if *tab == id => credit = true,
                ToHelper::Resize { tab, size } if *tab == id => term.resize(*size),
                _ => {}
            }
        }
        seen = messages.len();
        if credit && let Some(frame) = term.take_frame() {
            credit = false;
            app.terminal_message(FromHelper::Frame { tab: id, frame });
            return true;
        }
        false
    };
    let step = |app: &mut App, millis| {
        let elapsed = Duration::from_millis(millis);
        app.terminal.frozen = Some(elapsed);
        if let Some(motion) = &mut app.terminal.primary.motion {
            motion.clock = Clock::stopped(SIDEBAR_ANIMATION, elapsed);
        }
        app.prepare_frame();
        let mut renderer = app.frame.renderer.take().unwrap();
        app.declare_base(&mut renderer);
        assert!(app.draw_scrolled(&mut renderer));
        app.frame.renderer = Some(renderer);
        app.after_terminal_frame();
    };
    let button = |app: &App| {
        let (pill, _) = *app
            .hits
            .status
            .iter()
            .find(|(_, item)| *item == StatusItem::Terminal)
            .unwrap();
        (pill.x + pill.w / 2.0, pill.y + pill.h / 2.0)
    };

    term.feed(screen("old").as_bytes());
    assert!(deliver(&mut app, &mut term));
    step(&mut app, 200);
    deliver(&mut app, &mut term);
    let at = button(&app);
    app.terminal.frozen = Some(Duration::ZERO);
    click(&mut app, at);
    assert!(!app.terminal.primary.open);
    for millis in [0, 40, 100, 200] {
        step(&mut app, millis);
        deliver(&mut app, &mut term);
    }
    assert_eq!(app.layout.terminal, Rect::default());
    term.feed(format!("\r\x1b[{}A\x1b[J{}", size.rows - 1, screen("new")).as_bytes());
    assert!(deliver(&mut app, &mut term));
    term.feed(format!("\r\x1b[{}A\x1b[J{}", size.rows - 1, screen("latest")).as_bytes());
    assert!(!deliver(&mut app, &mut term));

    // 面板滑入期间保留原网格：不按动画中途的尺寸缩小，也不重启标签。
    let at = button(&app);
    app.terminal.frozen = Some(Duration::ZERO);
    click(&mut app, at);
    assert!(app.terminal.primary.open);
    assert_eq!(app.layout.terminal, Rect::default());
    let opening_rows = app.terminal.tab().unwrap().grid_rows();
    for millis in [0, 10, 40, 100, 160, 200] {
        step(&mut app, millis);
        assert_eq!(deliver(&mut app, &mut term), millis == 0);
        assert_eq!(app.terminal.tab().unwrap().scroll_position().0, 0.0);
    }
    assert_eq!(opening_rows, usize::from(size.rows));
    assert!(
        app.terminal
            .tab()
            .unwrap()
            .rows
            .iter()
            .all(|line| line.trimmed().starts_with("latest"))
    );
    assert!(
        !app.sent_to_helper(&log)
            .iter()
            .any(|message| matches!(message, ToHelper::Resize { .. } | ToHelper::Spawn { .. }))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
