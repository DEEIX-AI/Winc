//! Paint the composer using the host's shared text input and icon controls.

use cpui_render::{Font, Frame, Rect, Stroke};
use winc_theme::{Palette, RADIUS_CARD, RADIUS_ROW};
use winc_ui::textarea::{AreaPaint, TextAreaStyle};

use super::Composer;
use crate::ui::PageLayout;

/// Shared toolbar controls supplied by the application.
pub trait ComposerHost {
    /// Paint a shared button background.
    fn button(&mut self, frame: &mut Frame<'_>, area: Rect, clip: Rect, hovered: bool);
    /// Paint the settings icon.
    fn settings_icon(&mut self, frame: &mut Frame<'_>, area: Rect, hovered: bool);
}

/// Localized composer labels.
pub struct ComposerLabels<'a> {
    /// Empty field hint.
    pub placeholder: &'a str,
    /// Settings button label.
    pub settings: &'a str,
}

/// Theme and interaction state for a paint pass.
pub struct ComposerStyle<'a> {
    /// Active Winc palette.
    pub palette: &'a Palette,
    /// Toolbar label font.
    pub font: Font,
    /// Shared text area rendering context.
    pub textarea: TextAreaStyle<'a>,
    /// UI font ascent in logical pixels.
    pub ascent: f32,
    /// UI font descent in logical pixels.
    pub descent: f32,
    /// Whether the text field has focus.
    pub focused: bool,
    /// Whether the settings button is hovered.
    pub settings_hovered: bool,
    /// Whether the send button is hovered.
    pub send_hovered: bool,
    /// Whether a response is pending.
    pub busy: bool,
}

impl Composer {
    /// Paint the input surface and toolbar and return the caret geometry.
    pub fn paint(
        &mut self,
        frame: &mut Frame<'_>,
        layout: PageLayout,
        style: &ComposerStyle<'_>,
        labels: &ComposerLabels<'_>,
        host: &mut impl ComposerHost,
    ) -> AreaPaint {
        let p = style.palette;
        let outline = if style.focused { p.tab_edge } else { p.border };
        frame.rect_clipped(layout.composer, RADIUS_CARD, outline, layout.composer);
        frame.rect_clipped(
            layout.composer.inset(1.0, 1.0),
            RADIUS_CARD - 1.0,
            p.group_bg,
            layout.composer,
        );
        let field = self.textarea.paint(
            frame,
            layout.input,
            &style.textarea,
            style.focused,
            labels.placeholder,
        );

        host.button(
            frame,
            layout.settings,
            layout.composer,
            style.settings_hovered,
        );
        host.settings_icon(frame, layout.settings, style.settings_hovered);
        if layout.settings.w > 40.0 {
            let r = layout.settings;
            let y = (r.y + (r.h - style.ascent - style.descent) / 2.0 + style.ascent).round();
            frame.text(
                style.font,
                (r.x + 26.0, y),
                labels.settings,
                p.text_muted,
                r,
            );
        }

        let enabled = !style.busy && self.can_send();
        let fill = if enabled { p.accent_fill } else { p.hover };
        frame.rect_clipped(layout.send, RADIUS_ROW, fill, layout.composer);
        let ink = if enabled {
            p.text_on_accent
        } else {
            p.text_dim
        };
        let r = layout.send;
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        frame.stroke(
            &[
                Stroke::Line(x, y + 5.0, x, y - 5.0),
                Stroke::Line(x - 4.0, y - 1.0, x, y - 5.0),
                Stroke::Line(x, y - 5.0, x + 4.0, y - 1.0),
            ],
            1.4,
            if style.send_hovered && enabled {
                p.text
            } else {
                ink
            },
            r,
        );
        field
    }
}
