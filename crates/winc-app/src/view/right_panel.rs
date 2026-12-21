//! Empty right dock shown when no panels are available on that side.

use super::*;
use crate::app::terminal::Dock;

pub(super) fn draw(app: &App, frame: &mut Frame<'_>) {
    let dock = if app.terminal_right() {
        Dock::Primary
    } else {
        Dock::Other
    };
    let card = app.terminal_dock_card(dock);
    if card.w < 100.0 || card.h < 50.0 {
        return;
    }
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui);
    let label = t!("right-panel-empty");
    let width = frame.measure(font, label).min(card.w - 16.0);
    let row = Rect::new(
        card.x + (card.w - width) / 2.0,
        card.y + (card.h - 24.0) / 2.0,
        width,
        24.0,
    );
    let baseline = baseline_in(row, app.metrics.ui.ascent, app.metrics.ui.descent);
    frame.text(font, (row.x, baseline), label, p.text_muted, card);
}
