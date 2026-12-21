//! The Winc window tab bar.

use super::*;
use crate::app::window_tabs::{HEIGHT, Hit};

pub(super) fn draw(app: &App, frame: &mut Frame<'_>) {
    let p = &*app.palette;
    let bar = Rect::new(0.0, 0.0, app.layout.window.w, HEIGHT);
    frame.rect(bar, p.frame_bg);
    let parts = app.window_tab_parts();
    let font = Font::ui(app.fonts.ui);
    for (item, tab) in app.window_tabs.iter().zip(&parts.tabs) {
        if tab.tab.w <= 0.0 {
            continue;
        }
        let hovered = app.pointer.hover == Hover::WindowTab(Hit::Select(tab.key))
            || app.pointer.hover == Hover::WindowTab(Hit::Close(tab.key));
        if item.selected || hovered {
            frame.rect_clipped(
                tab.tab,
                RADIUS_TAB,
                if item.selected { p.tab_fill } else { p.hover },
                bar,
            );
        }
        let end = if tab.close.w > 0.0 {
            tab.close.x - 4.0
        } else {
            tab.tab.right() - 6.0
        };
        let label = Rect::new(
            tab.tab.x + 10.0,
            tab.tab.y,
            (end - tab.tab.x - 10.0).max(0.0),
            tab.tab.h,
        );
        if label.w > 8.0 {
            let title = ellipsize(frame, &item.title, app.fonts.ui, label.w);
            let baseline = baseline_in(label, app.metrics.ui.ascent, app.metrics.ui.descent);
            frame.text(
                font,
                (label.x, baseline),
                &title,
                if item.selected { p.text } else { p.text_muted },
                label,
            );
        }
        if tab.close.w > 0.0 && (item.selected || hovered) {
            let close_hovered = app.pointer.hover == Hover::WindowTab(Hit::Close(tab.key));
            if close_hovered {
                frame.rect_clipped(tab.close, tab.close.h / 2.0, p.tab_edge, tab.tab);
            }
            icons::close(
                frame,
                center(tab.close),
                8.0,
                if close_hovered { p.text } else { p.text_muted },
                tab.tab,
            );
        }
    }
    if parts.new.w > 0.0 {
        draw_button(frame, p, parts.new, bar, false, false);
        icons::plus(frame, center(parts.new), 9.0, p.text_muted, bar);
    }
}
