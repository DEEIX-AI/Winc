//! Agent panel header and session actions.

use super::*;

pub(super) fn draw_session_actions(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    new: Rect,
    history: Rect,
) {
    let p = app.palette;
    let project_matches = app.agent_matches_workspace(panel);
    let action = if !project_matches && panel.root.is_some() {
        Hit::SwitchProject
    } else if panel.connection == Connection::Ready {
        Hit::New
    } else {
        Hit::Retry
    };
    let enabled = panel.connection == Connection::Ready
        || (panel.connection != Connection::Connecting && !panel.any_active());
    let (x, y) = app.mouse();
    for (button, hit, active) in [
        (new, action, enabled),
        (
            history,
            Hit::Show(Tab::History),
            panel.connection == Connection::Ready,
        ),
    ] {
        if button.w <= 0.0 || button.h <= 0.0 {
            continue;
        }
        draw_button_rounded(
            frame,
            p,
            button,
            button,
            active && button.contains(x, y),
            false,
            RADIUS_BAR,
        );
        let color = if active { p.text_muted } else { p.text_dim };
        match hit {
            Hit::New => icons::new_conversation(frame, center(button), color, button),
            Hit::Show(_) => icons::history(frame, center(button), color, button),
            _ => icons::refresh(frame, center(button), color, button),
        }
        if active {
            panel.hits.push((button, hit));
        }
    }
}

pub(super) fn draw_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    area: Rect,
    body: Rect,
) -> (Rect, bool) {
    let p = app.palette;
    let (x, y) = app.mouse();
    let caption = app.layout.top_bar;
    let overlaps_caption = |rect: Rect| rect.y < caption.bottom() && rect.bottom() > caption.y;
    // Like the terminal, keep the sidebar toggle and the window buttons clear.
    // The sidebar toggle is already positioned beyond the native traffic lights.
    let toggle = app.layout.sidebar_button;
    let start = if overlaps_caption(toggle) {
        body.x.max(toggle.right() + TAB_GAP)
    } else {
        body.x
    };
    let controls = app.layout.controls;
    let end = if controls.w > 0.0 && overlaps_caption(controls) {
        (controls.x - TAB_GAP).min(body.right())
    } else {
        body.right()
    };
    let header = Rect::new(start, caption.y, (end - start).max(0.0), caption.h);
    let button_y = header.y + (header.h - BUTTON) / 2.0;
    let separator_width = 1.0;
    let title_space = 32.0;
    let gap = if header.w >= title_space + 5.0 * BUTTON + 6.0 * TAB_GAP + separator_width {
        TAB_GAP
    } else {
        BUTTON_GAP
    };
    let header_button_width = ((header.w - title_space - 6.0 * gap - separator_width) / 5.0)
        .floor()
        .clamp(18.0, BUTTON);
    let step = header_button_width + gap;
    let button = |right| {
        Rect::new(
            right - header_button_width,
            button_y,
            header_button_width,
            BUTTON,
        )
    };
    let close = button(header.right());
    let split = button(header.right() - step);
    let maximize = button(header.right() - 2.0 * step);
    let separator = Rect::new(
        maximize.x - gap - separator_width,
        button_y + 7.0,
        separator_width,
        BUTTON - 14.0,
    );
    let history = button(separator.x - gap);
    let new = button(history.x - gap);
    let title = Rect::new(
        header.x,
        button_y,
        (new.x - gap - header.x).max(0.0),
        BUTTON,
    );
    let project_matches = app.agent_matches_workspace(panel);
    let title = if title.w >= BUTTON_SMALL + TAB_GAP + title_space {
        let icon = Rect::new(title.x, button_y, BUTTON_SMALL, BUTTON);
        frame.rect_clipped_compat(icon.inset(0.0, 2.0), p.selected, RADIUS_ROW, header);
        icons::codex(frame, center(icon), p.accent, icon);
        let x = icon.right() + TAB_GAP;
        Rect::new(x, title.y, title.right() - x, title.h)
    } else {
        title
    };
    if title.w > 0.0 {
        let backend = panel.backend.name();
        let width =
            (frame.measure_compat(AgentFont::Ui, app.fonts.ui, backend) + 30.0).min(title.w);
        let button = Rect::new(title.x, title.y, width, title.h);
        draw_button(
            frame,
            p,
            button,
            header,
            button.contains(x, y),
            panel.tab == Tab::Backends,
        );
        let label = ellipsize(frame, backend, app.fonts.ui, (button.w - 28.0).max(0.0));
        ui_text(frame, app, button.x + 8.0, button, &label, p.text, button);
        icons::chevron(
            frame,
            (button.right() - 10.0, center(button).1),
            6.0,
            icons::Direction::Down,
            p.text_muted,
            button,
        );
        panel.hits.push((button, Hit::Show(Tab::Backends)));
        if let Some(session) = panel.session_title() {
            let session_area = Rect::new(
                button.right() + TAB_GAP,
                title.y,
                (title.right() - button.right() - TAB_GAP).max(0.0),
                title.h,
            );
            let label = ellipsize(frame, session, app.fonts.ui, session_area.w);
            ui_text(
                frame,
                app,
                session_area.x,
                session_area,
                &label,
                p.text_muted,
                session_area,
            );
        }
    }
    draw_session_actions(
        app,
        frame,
        panel,
        new.intersect(header),
        history.intersect(header),
    );
    frame.rect(separator.intersect(header), p.border);
    let maximize = maximize.intersect(header);
    let split = split.intersect(header);
    let close = close.intersect(header);
    draw_button(frame, p, maximize, area, maximize.contains(x, y), false);
    if panel.maximized {
        icons::shrink(frame, center(maximize), p.text_muted, maximize);
    } else {
        icons::expand(frame, center(maximize), p.text_muted, maximize);
    }
    if maximize.w > 0.0 {
        panel.hits.push((maximize, Hit::Maximize));
    }
    draw_button(frame, p, split, area, split.contains(x, y), app.agent_split);
    icons::split(frame, center(split), p.text_muted, split);
    if split.w > 0.0 {
        panel.hits.push((split, Hit::Split));
    }
    draw_button(frame, p, close, area, close.contains(x, y), false);
    icons::collapse(
        frame,
        center(close),
        icons::Direction::Right,
        p.text_muted,
        close,
    );
    if close.w > 0.0 {
        panel.hits.push((close, Hit::Close));
    }

    (header, project_matches)
}
