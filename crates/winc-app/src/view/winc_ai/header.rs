//! Conversation heading and new conversation action.

use super::*;

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    parts: ::winc_ai::ui::PageLayout,
    p: &winc_theme::Palette,
) {
    let font = Font::ui(app.fonts.ui);
    let header_y = baseline_in(parts.header, app.metrics.ui.ascent, app.metrics.ui.descent);
    let error = app
        .winc_ai
        .messages()
        .is_empty()
        .then_some(app.winc_ai.error.as_deref())
        .flatten();
    let title = if app.winc_ai.loading_store() {
        winc_i18n::t!("winc-ai-opening")
    } else {
        error.unwrap_or_else(|| {
            app.winc_ai.thread.as_ref().map_or_else(
                || winc_i18n::t!("winc-ai-conversation"),
                |thread| thread.summary.title.as_str(),
            )
        })
    };
    let label = Rect::new(
        parts.header.x + 2.0,
        parts.header.y,
        (parts.new.x - parts.header.x - 8.0).max(0.0),
        parts.header.h,
    );
    let title = ellipsize(frame, title, app.fonts.ui, label.w);
    frame.text(
        font,
        (label.x, header_y),
        &title,
        if error.is_some() { p.error } else { p.text },
        label,
    );
    let new_hover = app.pointer.hover == Hover::WincAiButton(false);
    draw_button(frame, p, parts.new, parts.header, new_hover, false);
    icons::plus(
        frame,
        center(parts.new),
        11.0,
        if new_hover { p.text } else { p.text_muted },
        parts.header,
    );
    frame.rect(
        Rect::new(
            parts.header.x,
            parts.header.bottom() - 1.0,
            parts.header.w,
            1.0,
        ),
        p.border,
    );
}
