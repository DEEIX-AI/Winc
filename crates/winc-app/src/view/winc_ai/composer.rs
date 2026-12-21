//! Connect the Winc AI composer to Winc's shared text editing and icons.

use ::winc_ai::ui::{ComposerHost, ComposerLabels, ComposerStyle, PageLayout};

use super::*;

struct Host<'a> {
    app: &'a App,
}

impl ComposerHost for Host<'_> {
    fn button(&mut self, frame: &mut Frame<'_>, area: Rect, clip: Rect, hovered: bool) {
        draw_button(frame, &self.app.palette, area, clip, hovered, false);
    }

    fn settings_icon(&mut self, frame: &mut Frame<'_>, area: Rect, hovered: bool) {
        let p = &*self.app.palette;
        icons::sliders(
            frame,
            (area.x + 14.0, area.y + area.h / 2.0),
            if hovered { p.text } else { p.text_muted },
            area,
        );
    }
}

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    layout: PageLayout,
    p: &winc_theme::Palette,
) {
    let mut composer = std::mem::take(&mut app.winc_ai.composer);
    let old_rows = composer.rows();
    let style = ComposerStyle {
        palette: p,
        font: Font::ui(app.fonts.ui_small),
        textarea: textarea_style(app),
        ascent: app.metrics.ui.ascent,
        descent: app.metrics.ui.descent,
        focused: app.focus == Focus::WincAi,
        settings_hovered: app.pointer.hover == Hover::WincAiSettings,
        send_hovered: app.pointer.hover == Hover::WincAiButton(true),
        busy: app.winc_ai.busy(),
    };
    let labels = ComposerLabels {
        placeholder: winc_i18n::t!("winc-ai-placeholder"),
        settings: winc_i18n::t!("winc-ai-settings"),
    };
    let painted = composer.paint(frame, layout, &style, &labels, &mut Host { app });
    let changed = old_rows != composer.rows();
    app.winc_ai.composer = composer;
    if changed {
        app.request_redraw();
    }
    if let Some(rect) = painted.blink {
        app.note_blink_rect(rect);
    }
    if painted.caret.is_some() {
        app.ime.cursor = painted.caret;
    }
}
