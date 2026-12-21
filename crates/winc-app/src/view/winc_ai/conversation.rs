//! Conversation messages, empty state and response status.

use super::*;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, body: Rect, p: &winc_theme::Palette) {
    if body.w <= 0.0 || body.h <= 0.0 {
        return;
    }
    let font = Font::ui(app.fonts.ui);
    let small = Font::ui(app.fonts.ui_small);
    if app.winc_ai.messages().is_empty() {
        app.winc_ai.content_height = 0.0;
        return;
    }

    let mut blocks = Vec::new();
    for message in app.winc_ai.messages() {
        let user = message.role == ::winc_ai::Role::User;
        let width = (body.w - if user { 20.0 } else { 4.0 }).max(1.0);
        let lines: Vec<String> = message
            .text
            .split('\n')
            .flat_map(|line| winc_layout::wrap_text(line, width, |s| frame.measure(font, s)))
            .map(str::to_owned)
            .collect();
        blocks.push((user, lines));
    }
    let line_h = 22.0;
    let extra = if app.winc_ai.busy() || app.winc_ai.error.is_some() {
        30.0
    } else {
        0.0
    };
    let height = blocks
        .iter()
        .map(|(user, lines)| 26.0 + lines.len() as f32 * line_h + if *user { 20.0 } else { 8.0 })
        .sum::<f32>()
        + extra;
    app.winc_ai.content_height = height;
    let max_scroll = app.winc_ai_max_scroll();
    let scroll = app
        .winc_ai
        .scroll
        .unwrap_or(max_scroll)
        .clamp(0.0, max_scroll);
    let mut y = body.y - scroll;
    for (user, lines) in blocks {
        let h = 26.0 + lines.len() as f32 * line_h + if user { 20.0 } else { 8.0 };
        let block = Rect::new(body.x, y, body.w, h - 5.0);
        if block.bottom() > body.y && block.y < body.bottom() {
            if user {
                frame.rect_clipped(block, RADIUS_CARD, p.group_bg, body);
            }
            let inset = if user { 10.0 } else { 2.0 };
            let label = if user {
                winc_i18n::t!("winc-ai-you")
            } else {
                winc_i18n::t!("winc-ai-assistant")
            };
            let label_row = Rect::new(body.x + inset, y + 4.0, body.w - 2.0 * inset, 22.0);
            let baseline = baseline_in(label_row, app.metrics.ui.ascent, app.metrics.ui.descent);
            frame.text(
                small,
                (label_row.x, baseline),
                label,
                if user { p.text_muted } else { p.accent },
                body,
            );
            for (i, line) in lines.iter().enumerate() {
                let row = Rect::new(
                    label_row.x,
                    y + 26.0 + i as f32 * line_h,
                    label_row.w,
                    line_h,
                );
                if row.bottom() > body.y && row.y < body.bottom() {
                    let baseline = baseline_in(row, app.metrics.ui.ascent, app.metrics.ui.descent);
                    frame.text(font, (row.x, baseline), line, p.text, body);
                }
            }
        }
        y += h;
    }
    if app.winc_ai.busy() || app.winc_ai.error.is_some() {
        let row = Rect::new(body.x + 2.0, y, body.w - 4.0, 24.0);
        let label = app
            .winc_ai
            .error
            .as_deref()
            .unwrap_or_else(|| winc_i18n::t!("winc-ai-waiting"));
        let baseline = baseline_in(row, app.metrics.ui.ascent, app.metrics.ui.descent);
        frame.text(
            small,
            (row.x, baseline),
            label,
            if app.winc_ai.error.is_some() {
                p.error
            } else {
                p.text_muted
            },
            body,
        );
    }
}
