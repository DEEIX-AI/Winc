use super::*;

#[test]
fn completion_notice_requires_a_running_turn_outside_the_focused_chat() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    let completed = Event::TurnEnded(turn.clone(), TurnStatus::Completed);
    assert!(panel.completion_notice(&completed, true).is_none());
    assert!(
        panel
            .completion_notice(&completed, false)
            .unwrap()
            .contains(panel.session_title().unwrap())
    );
    panel.show_tab(Tab::History);
    assert!(panel.completion_notice(&completed, true).is_some());
    assert!(
        panel
            .completion_notice(&Event::TurnEnded(turn, TurnStatus::Failed), false)
            .is_none()
    );
    panel.event(completed);
    let completed = Event::TurnEnded(
        panel.current().unwrap().finished.clone().unwrap(),
        TurnStatus::Completed,
    );
    assert!(panel.completion_notice(&completed, false).is_none());
}

#[test]
fn sidebar_title_uses_the_first_message_until_the_session_is_named() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.current_mut().unwrap().session.title.clear();
    let entry = |text: &str| Item {
        id: text.into(),
        kind: ItemKind::User,
        text: text.into(),
        output: String::new(),
        status: String::new(),
        files: Vec::new(),
        file_stats: Vec::new(),
    };
    panel.event(Event::Item(
        turn.clone(),
        entry("\n First question\nDetails"),
        true,
    ));
    panel.event(Event::Item(turn.clone(), entry("Follow-up"), true));
    assert_eq!(panel.session_title(), Some("First question"));
    panel.event(Event::SessionTitle(
        turn.session,
        Some("Named session".into()),
    ));
    assert_eq!(panel.session_title(), Some("Named session"));
}

#[test]
fn completed_process_reduces_its_height_without_shrinking_the_summary() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    panel.event(Event::Delta(
        turn.clone(),
        "progress".into(),
        DeltaKind::Commentary,
        "Checking the files".into(),
    ));
    let chat = panel.transcript().unwrap();
    chat.layout_processes(true, true);
    assert_eq!(
        chat.cards[0].display_height(),
        PROCESS_ROW + ESTIMATED_HEIGHT
    );

    panel.event(Event::TurnEnded(turn, TurnStatus::Completed));
    let chat = panel.transcript().unwrap();
    chat.layout_processes(true, true);
    assert!(chat.process_animating);
    chat.cards[0].process_collapse = Some(super::super::animation::Clock::stopped(
        PROCESS_COLLAPSE,
        PROCESS_COLLAPSE / 2,
    ));
    chat.layout_processes(true, true);
    assert_eq!(
        chat.cards[0].display_height(),
        PROCESS_ROW + ESTIMATED_HEIGHT / 2.0
    );

    chat.cards[0].process_collapse = Some(super::super::animation::Clock::stopped(
        PROCESS_COLLAPSE,
        PROCESS_COLLAPSE,
    ));
    chat.layout_processes(true, true);
    assert_eq!(chat.cards[0].display_height(), PROCESS_ROW);
    assert!(!chat.process_animating);
}

#[test]
fn execution_process_collapses_on_completion_and_can_be_reopened() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(false);
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    panel.event(Event::Delta(
        turn.clone(),
        "progress".into(),
        DeltaKind::Commentary,
        "Checking the files".into(),
    ));
    panel.event(Event::Delta(
        turn.clone(),
        "tool".into(),
        DeltaKind::Output,
        "Tool output".into(),
    ));
    let state = |app: &mut App| {
        paint(app);
        let panel = app.agent.as_mut().unwrap();
        let toggle = panel.hits.iter().find_map(|(rect, hit)| {
            matches!(hit, Hit::ToggleProcess(_))
                .then_some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
        });
        let chat = panel.transcript().unwrap();
        let summary = chat.cards[0].process_summary.unwrap();
        assert_eq!(summary.tools, 1);
        assert_eq!(chat.cards[1].display_height() > 0.0, summary.expanded);
        (summary.expanded, toggle.unwrap())
    };
    assert!(state(&mut app).0);
    app.config.agent_expand_process = Some(false);
    let (expanded, (x, y)) = state(&mut app);
    assert!(!expanded);
    assert!(app.agent_click(x, y));
    assert!(state(&mut app).0);

    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::Delta(
        turn.clone(),
        "final".into(),
        DeltaKind::Message,
        "Finished".into(),
    ));
    assert!(state(&mut app).0);
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(turn, TurnStatus::Completed));
    let (expanded, (x, y)) = state(&mut app);
    assert!(!expanded);
    let panel = app.agent.as_mut().unwrap();
    let chat = panel.transcript().unwrap();
    assert!(chat.cards[0].turn_elapsed.is_some());
    assert!(!chat.cards[2].process_hidden);
    assert!(app.agent_click(x, y));
    assert!(state(&mut app).0);
}

#[test]
fn turn_timer_ticks_until_completion_without_restarting_on_duplicate_start() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    assert!(panel.turn_elapsed().is_none());
    panel.event(Event::TurnStarted(None, turn.clone()));
    let start = Instant::now() - Duration::from_secs(7);
    panel.current_mut().unwrap().timing = Some(TurnTiming::Running(start));
    panel.event(Event::TurnStarted(Some(42), turn.clone()));
    assert!(panel.turn_elapsed().unwrap() >= Duration::from_secs(7));
    assert_eq!(
        app.agent_timer_tick(start + Duration::from_secs(7)),
        Some(start + Duration::from_millis(7033))
    );
    assert_eq!(
        app.agent_timer_tick(start + Duration::from_secs(8)),
        Some(start + Duration::from_millis(8033))
    );

    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnEnded(turn, TurnStatus::Completed));
    assert!(matches!(
        panel.current().unwrap().timing,
        Some(TurnTiming::Finished(elapsed)) if elapsed >= Duration::from_secs(7)
    ));
    let quota_refresh = app.agent.as_ref().unwrap().rate_limits_refresh;
    assert_eq!(app.agent_timer_tick(Instant::now()), quota_refresh);
    assert!(app.agent.as_ref().unwrap().timer_wake.is_none());
}

#[test]
fn thinking_stays_visible_until_the_first_message_text() {
    let (mut app, turn) = test_panel(0);
    let panel = app.agent.as_mut().unwrap();
    assert!(!panel.thinking());
    panel.event(Event::TurnStarted(None, turn.clone()));
    assert!(panel.thinking());

    for text in [" ", "Hello"] {
        panel.event(Event::Delta(
            turn.clone(),
            "message".into(),
            DeltaKind::Message,
            text.into(),
        ));
        assert_eq!(panel.thinking(), text.trim().is_empty());
    }

    panel.event(Event::TurnEnded(turn, TurnStatus::Completed));
    assert!(!panel.thinking());
}

#[test]
fn agent_running_layout_keeps_stop_above_the_composer() {
    let (mut app, turn) = test_panel(0);
    app.palette = Palette::for_dark(true);
    let panel = app.agent.as_mut().unwrap();
    panel.catalog.models.push(winc_agent::Model {
        id: "gpt-6.2-sol".into(),
        name: "GPT-6.2-Sol".into(),
        efforts: vec!["low".into()],
        default_effort: Some("low".into()),
        is_default: true,
    });
    panel.event(Event::TurnStarted(None, turn.clone()));
    panel.event(Event::Tokens(turn.clone(), 311_887, 82_938, Some(475_000)));
    let (_, fraction) = panel.token_summary().unwrap();
    assert_eq!(fraction, Some(82_938.0 / 475_000.0));
    for (id, kind, message, done) in [
        ("prompt", ItemKind::User, "整理 Codex 侧边栏的布局", true),
        (
            "response",
            ItemKind::Message,
            "我会调整模型选择、工具卡片和输入框的位置。",
            true,
        ),
        (
            "command",
            ItemKind::Command,
            "cargo test -p winc-app --lib agent",
            true,
        ),
        (
            "file",
            ItemKind::FileChange,
            "crates/winc-app/src/view/agent.rs",
            false,
        ),
    ] {
        let is_file = kind == ItemKind::FileChange;
        panel.event(Event::Item(
            turn.clone(),
            Item {
                id: id.into(),
                kind,
                text: message.into(),
                output: String::new(),
                status: if done { "completed" } else { "inProgress" }.into(),
                files: is_file
                    .then(|| PathBuf::from(message))
                    .into_iter()
                    .collect(),
                file_stats: is_file
                    .then_some(Some(LineChanges {
                        added: 42,
                        removed: 18,
                    }))
                    .into_iter()
                    .collect(),
            },
            done,
        ));
    }
    panel.field.set_text("再确认一下窄侧栏的布局");
    for width in [240.0, 520.0] {
        app.agent.as_mut().unwrap().width = width;
        if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
            crate::app::snapshot::shoot(&mut app, &format!("codex-running-{width}"));
        } else {
            paint(&mut app);
        }
        let panel = app.agent.as_ref().unwrap();
        let stop = panel
            .hits
            .iter()
            .find_map(|(rect, hit)| matches!(hit, Hit::Stop).then_some(rect))
            .unwrap();
        let send = panel
            .hits
            .iter()
            .find_map(|(rect, hit)| matches!(hit, Hit::Send).then_some(rect))
            .unwrap();
        assert!(panel.viewport.bottom() <= stop.y);
        assert!(stop.bottom() < panel.field.view.area.y);
        assert!(send.y >= panel.field.view.area.bottom());
    }
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnEnded(turn, TurnStatus::Completed));
    paint(&mut app);
    let panel = app.agent.as_ref().unwrap();
    assert!(panel.turn_elapsed().is_some());
    assert!(!panel.hits.iter().any(|(_, hit)| matches!(hit, Hit::Stop)));
}

#[test]
fn return_to_bottom_uses_the_rendered_end_of_a_long_message() {
    let (mut app, key) = test_panel(0);
    app.agent.as_mut().unwrap().event(Event::Delta(
        key,
        "long".into(),
        DeltaKind::Message,
        "- A line to scroll\n".repeat(300),
    ));
    paint(&mut app);
    let panel = app.agent.as_mut().unwrap();
    let height = panel.viewport.h;
    let chat = panel.transcript().unwrap();
    let (row, offset) = chat.bottom(height);
    assert_eq!(row, 0);
    assert!(offset > 120.0);
    chat.anchor = Some((chat.first, offset));
    chat.unread = true;
    paint(&mut app);
    let chat = app.agent.as_mut().unwrap().transcript().unwrap();
    assert!(chat.anchor.is_none());
    assert!(!chat.unread);
    let has_button = |app: &App| {
        app.agent
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::Follow))
    };
    assert!(!has_button(&app));

    let area = app.agent.as_ref().unwrap().viewport;
    assert!(app.scroll_agent(area.x + 5.0, area.y + 5.0, -120.0));
    paint(&mut app);
    assert!(has_button(&app));
    assert!(app.scroll_agent(area.x + 5.0, area.y + 5.0, 120.0));
    paint(&mut app);
    assert!(!has_button(&app));
}

#[test]
fn virtual_transcript_keeps_anchors_at_100_1000_and_10000_cards() {
    for size in [100, 1000, 10_000] {
        let (mut app, key) = test_panel(size);
        paint(&mut app);
        let panel = app.agent.as_mut().unwrap();
        let chat = panel.transcript().unwrap();
        assert_eq!(chat.cards.len(), size);
        assert!(
            chat.cards
                .iter()
                .filter(|card| card.layout.is_some())
                .count()
                < 40
        );
        panel.scroll_viewport(-210.0);
        paint(&mut app);
        let anchor = app
            .agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .anchor
            .unwrap();
        let panel = app.agent.as_mut().unwrap();
        panel.event(Event::Delta(
            key,
            "new".into(),
            DeltaKind::Message,
            RICH.into(),
        ));
        paint(&mut app);
        let panel = app.agent.as_mut().unwrap();
        let chat = panel.transcript().unwrap();
        assert_eq!(chat.anchor, Some(anchor));
        assert!(chat.unread);
        for width in [280.0, 400.0, 600.0, 700.0] {
            app.agent.as_mut().unwrap().width = width;
            paint(&mut app);
            let panel = app.agent.as_mut().unwrap();
            assert_eq!(panel.transcript().unwrap().anchor.unwrap().0, anchor.0);
        }
        app.agent.as_mut().unwrap().transcript().unwrap().follow();
        paint(&mut app);
        let panel = app.agent.as_mut().unwrap();
        assert!(!panel.transcript().unwrap().unread);
        assert!(
            panel
                .hits
                .iter()
                .any(|(_, hit)| matches!(hit, Hit::CopyCode(_)))
        );
    }
}

#[test]
fn agent_rich_snapshot_and_selection() {
    let (mut app, key) = test_panel(0);
    app.agent.as_mut().unwrap().event(Event::Delta(
        key,
        "rich".into(),
        DeltaKind::Message,
        RICH.into(),
    ));
    for width in [280.0, 400.0, 600.0, 700.0] {
        app.agent.as_mut().unwrap().width = width;
        let panel = app.agent.as_mut().unwrap();
        panel.transcript().unwrap().anchor = Some((MAX_CARDS, 0.0));
        if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
            crate::app::snapshot::shoot(&mut app, &format!("agent-{width}"));
        } else {
            paint(&mut app);
        }
        let panel = app.agent.as_mut().unwrap();
        let text_hit = panel
            .text_hits
            .iter()
            .find(|hit| hit.point.section == 0)
            .unwrap();
        let point = text_hit.point;
        let point_next = TextPoint {
            offset: point.offset + 2,
            ..point
        };
        let card = panel.transcript().unwrap().cards.front().unwrap();
        let selection = TextSelection {
            card: MAX_CARDS,
            anchor: point,
            head: point_next,
        };
        assert_eq!(
            card.layout.as_ref().unwrap().selected_text(selection),
            "项目"
        );
    }
}

#[test]
fn agent_text_double_and_triple_click_select_word_and_paragraph() {
    let (mut app, key) = test_panel(0);
    app.agent.as_mut().unwrap().event(Event::Delta(
        key,
        "clicks".into(),
        DeltaKind::Message,
        "alpha beta gamma".into(),
    ));
    paint(&mut app);
    let (x, y) = {
        let hit = app
            .agent
            .as_ref()
            .unwrap()
            .text_hits
            .iter()
            .find(|hit| hit.point.section == 0)
            .unwrap();
        let (start, end) = hit
            .words
            .iter()
            .copied()
            .find(|&(start, end)| end - start == 4)
            .unwrap();
        let local = start.saturating_sub(hit.point.offset);
        let length = end - start;
        (
            hit.x
                + hit.advances[..local].iter().sum::<f32>()
                + hit.advances[local..local + length].iter().sum::<f32>() / 2.0,
            hit.rect.y + hit.rect.h / 2.0,
        )
    };
    let selected_text = |app: &mut App| {
        let selection = app.agent.as_ref().unwrap().selection.unwrap();
        let card = app
            .agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .front()
            .unwrap();
        card.layout.as_ref().unwrap().selected_text(selection)
    };

    assert!(app.agent_click(x, y));
    assert!(app.agent_click(x, y));
    assert_eq!(selected_text(&mut app), "beta");

    assert!(app.agent_click(x, y));
    assert_eq!(selected_text(&mut app), "alpha beta gamma");
}

#[test]
#[ignore = "Release performance measurement"]
fn agent_transcript_release_benchmark() {
    fn rss() -> u64 {
        let output = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap_or_default()
    }
    fn cpu_seconds() -> f64 {
        let output = std::process::Command::new("ps")
            .args(["-o", "time=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .split(':')
            .fold(0.0, |elapsed, field| {
                elapsed * 60.0 + field.parse().unwrap_or(0.0)
            })
    }
    fn median_ms(mut times: Vec<std::time::Duration>) -> f64 {
        times.sort_unstable();
        times[times.len() / 2].as_secs_f64() * 1000.0
    }
    let sizes = std::env::var("WINC_AGENT_BENCH_SIZE")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or_else(|| vec![100, 1000, 10_000], |size| vec![size]);
    for size in sizes {
        let idle = rss();
        let start = std::time::Instant::now();
        let (mut app, key) = test_panel(size);
        paint(&mut app);
        let setup = start.elapsed().as_secs_f64() * 1000.0;
        let visible_rss = rss();
        let mut scroll = Vec::new();
        let mut resize = Vec::new();
        let mut stream = Vec::new();
        for i in 0..60 {
            let start = std::time::Instant::now();
            app.agent.as_mut().unwrap().scroll_viewport(-32.0);
            paint(&mut app);
            scroll.push(start.elapsed());
            let start = std::time::Instant::now();
            app.agent.as_mut().unwrap().width = [280.0, 400.0, 600.0][i % 3];
            paint(&mut app);
            resize.push(start.elapsed());
        }
        app.agent.as_mut().unwrap().transcript().unwrap().follow();
        let cpu_start = cpu_seconds();
        let stream_start = std::time::Instant::now();
        for _ in 0..60 {
            let start = std::time::Instant::now();
            app.agent.as_mut().unwrap().event(Event::Delta(
                key.clone(),
                "stream".into(),
                DeltaKind::Message,
                format!("{RICH}\n\n"),
            ));
            paint(&mut app);
            stream.push(start.elapsed());
        }
        let cpu_ms = (cpu_seconds() - cpu_start) * 1000.0;
        let stream_wall_ms = stream_start.elapsed().as_secs_f64() * 1000.0;
        let retained = app
            .agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .len();
        println!(
            "agent size={size} retained={retained} setup_ms={setup:.3} idle_kib={idle} visible_kib={visible_rss} scroll_ms={:.3} resize_ms={:.3} stream_ms={:.3} stream_cpu_ms={cpu_ms:.3} stream_wall_ms={stream_wall_ms:.3} end_kib={}",
            median_ms(scroll),
            median_ms(resize),
            median_ms(stream),
            rss()
        );
    }
}

#[test]
fn large_stream_burst_buffers_and_drains_smoothly_preserving_copy_and_reconciliation() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(true);
    let panel = app.agent.as_mut().unwrap();
    panel.event(Event::TurnStarted(None, turn.clone()));
    assert!(panel.thinking());

    let burst = "这是一段一次性大批量输出的中文与 English 文本。\n".repeat(40);
    panel.ingest_event(
        Event::Delta(turn.clone(), "m1".into(), DeltaKind::Message, burst.clone()),
        true,
    );
    // Thinking indicator hides immediately even before the first tick drains text.
    assert!(!panel.thinking());
    assert!(app.agent_animating());

    // First tick releases only a small slice, not the whole burst.
    let t0 = Instant::now();
    app.advance_agent_stream(t0);
    let revealed_1 = app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .cards
        .front()
        .unwrap()
        .item
        .text
        .len();
    assert!(revealed_1 > 0 && revealed_1 < burst.len() / 5);
    assert!(app.agent_animating());

    // Copying mid-stream still yields the complete received text.
    {
        let chat = app.agent.as_mut().unwrap().transcript().unwrap();
        let card = chat.cards.front().unwrap();
        assert_eq!(chat.full_card_text(card), burst);
    }

    // Codex-style final Item completion reconciles without dumping the remaining buffer.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Item(
            turn.clone(),
            Item {
                id: "m1".into(),
                kind: ItemKind::Message,
                text: burst.clone(),
                output: String::new(),
                status: "completed".into(),
                files: Vec::new(),
                file_stats: Vec::new(),
            },
            true,
        ),
        true,
    );
    let after_item_len = app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .cards
        .front()
        .unwrap()
        .item
        .text
        .len();
    assert_eq!(after_item_len, revealed_1);

    // TurnEnded lets the final Message keep draining smoothly.
    app.agent
        .as_mut()
        .unwrap()
        .ingest_event(Event::TurnEnded(turn, TurnStatus::Completed), true);
    assert!(app.agent_animating());

    // Advance frame by frame until completely drained.
    let mut now = t0;
    let mut ticks = 0;
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
        ticks += 1;
        assert!(ticks < 1200, "stream buffer should finish in bounded time");
    }
    assert!(ticks > 5, "burst should span multiple frames, got {ticks}");
    let final_text = &app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .cards
        .front()
        .unwrap()
        .item
        .text;
    assert_eq!(final_text, &burst);
    assert!(!app.agent_animating());
}

#[test]
fn markdown_link_holds_across_deltas_and_releases_atomically_without_stalling_on_unclosed() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(true);
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnStarted(None, turn.clone()));

    let card_text = |app: &mut App| {
        app.agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .front()
            .map(|c| c.item.text.clone())
            .unwrap_or_default()
    };

    // 1. Prefix releases cleanly while incomplete link `[agent` is held.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            "请查看 [agent".into(),
        ),
        true,
    );
    let mut now = Instant::now();
    for _ in 0..5 {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert_eq!(card_text(&mut app), "请查看 ");

    // 2. Partial link target continues holding.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            ".rs](file:///C:/repo/agent".into(),
        ),
        true,
    );
    now += Duration::from_millis(16);
    app.advance_agent_stream(now);
    assert_eq!(card_text(&mut app), "请查看 ");

    // 3. Closing `)` arrives: entire `[agent.rs](file:///C:/repo/agent.rs)` releases in one tick.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            ".rs) 的改动".into(),
        ),
        true,
    );
    let mut saw_atomic_link = false;
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
        let revealed = card_text(&mut app);
        if revealed.len() > "请查看 ".len() {
            assert!(
                revealed.starts_with("请查看 [agent.rs](file:///C:/repo/agent.rs)"),
                "partial link leaked to UI: {revealed:?}"
            );
            saw_atomic_link = true;
            break;
        }
    }
    assert!(saw_atomic_link);
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert_eq!(
        card_text(&mut app),
        "请查看 [agent.rs](file:///C:/repo/agent.rs) 的改动"
    );

    // 4. Unclosed `[unclosed` falls back cleanly after STREAM_HOLD_IDLE_TIMEOUT.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(turn, "m1".into(), DeltaKind::Message, " [unclosed".into()),
        true,
    );
    now += Duration::from_millis(16);
    app.advance_agent_stream(now);
    assert_eq!(
        card_text(&mut app),
        "请查看 [agent.rs](file:///C:/repo/agent.rs) 的改动 "
    );

    for _ in 0..40 {
        if !app
            .agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .has_stream_pending()
        {
            break;
        }
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert!(
        !app.agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .has_stream_pending()
    );
    assert_eq!(
        card_text(&mut app),
        "请查看 [agent.rs](file:///C:/repo/agent.rs) 的改动 [unclosed"
    );
}

#[test]
fn multiline_markdown_structures_hold_across_deltas_before_reflowing() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(true);
    app.agent
        .as_mut()
        .unwrap()
        .event(Event::TurnStarted(None, turn.clone()));

    let card_text = |app: &mut App| {
        app.agent
            .as_mut()
            .unwrap()
            .transcript()
            .unwrap()
            .cards
            .front()
            .map(|card| card.item.text.clone())
            .unwrap_or_default()
    };
    let table = "| Name | Value |\n| --- | --- |\n| one | 1 |\n";
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(turn.clone(), "m1".into(), DeltaKind::Message, table.into()),
        true,
    );
    let mut now = Instant::now();
    for _ in 0..5 {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert_eq!(card_text(&mut app), "");

    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            "\nDone.".into(),
        ),
        true,
    );
    let mut saw_atomic_table = false;
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
        let revealed = card_text(&mut app);
        if !revealed.is_empty() {
            assert!(
                revealed.starts_with(table),
                "partial table leaked to UI: {revealed:?}"
            );
            saw_atomic_table = true;
        }
    }
    assert!(saw_atomic_table);
    assert_eq!(card_text(&mut app), format!("{table}\nDone."));

    let styled = "**first line\nsecond line**";
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn.clone(),
            "m1".into(),
            DeltaKind::Message,
            "**first line\n".into(),
        ),
        true,
    );
    now += Duration::from_millis(16);
    app.advance_agent_stream(now);
    assert!(
        !card_text(&mut app).contains("**first line"),
        "partial multiline emphasis leaked to UI"
    );
    app.agent.as_mut().unwrap().ingest_event(
        Event::Delta(
            turn,
            "m1".into(),
            DeltaKind::Message,
            "second line** done.".into(),
        ),
        true,
    );
    while app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .has_stream_pending()
    {
        now += Duration::from_millis(16);
        app.advance_agent_stream(now);
    }
    assert!(card_text(&mut app).contains(styled));
}

#[test]
fn smooth_follow_glides_toward_bottom_and_detaches_without_jump_on_scroll_up() {
    let (mut app, turn) = test_panel(0);
    app.config.ui_animations = Some(true);
    app.agent.as_mut().unwrap().event(Event::Delta(
        turn.clone(),
        "base".into(),
        DeltaKind::Message,
        "Seed line\n".repeat(40),
    ));
    paint(&mut app);
    let initial_pos = app
        .agent
        .as_mut()
        .unwrap()
        .transcript()
        .unwrap()
        .follow_pos
        .unwrap();

    // Append a large chunk via smooth path (e.g. a completed item) so target moves down.
    app.agent.as_mut().unwrap().ingest_event(
        Event::Item(
            turn,
            Item {
                id: "extra".into(),
                kind: ItemKind::Message,
                text: "More content line\n".repeat(30),
                output: String::new(),
                status: "completed".into(),
                files: Vec::new(),
                file_stats: Vec::new(),
            },
            true,
        ),
        true,
    );
    paint(&mut app);
    let mid_pos = {
        let chat = app.agent.as_mut().unwrap().transcript().unwrap();
        assert!(chat.anchor.is_none());
        assert!(chat.follow_animating);
        chat.follow_pos.unwrap()
    };
    assert!(app.agent_animating());
    // Should have advanced smoothly past initial_pos without snapping all the way to bottom.
    assert!(mid_pos.0 > initial_pos.0 || mid_pos.1 > initial_pos.1);
    let bottom = {
        let panel = app.agent.as_mut().unwrap();
        let h = panel.viewport.h;
        let chat = panel.transcript().unwrap();
        let (row, off) = chat.bottom(h);
        (chat.first + row, off)
    };
    assert!(mid_pos.0 < bottom.0 || (mid_pos.0 == bottom.0 && mid_pos.1 < bottom.1));

    // Scrolling up mid-glide anchors relative to the visual mid_pos instead of jumping to bottom.
    let area = app.agent.as_ref().unwrap().viewport;
    assert!(app.scroll_agent(area.x + 5.0, area.y + 5.0, -40.0));
    let chat = app.agent.as_mut().unwrap().transcript().unwrap();
    assert!(!chat.follow_animating);
    let anchor = chat.anchor.unwrap();
    assert!(anchor.0 < bottom.0 || (anchor.0 == bottom.0 && anchor.1 < bottom.1 - 40.0));
}
