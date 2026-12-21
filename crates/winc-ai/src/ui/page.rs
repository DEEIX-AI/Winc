//! Layout shared by the Winc AI header, conversation and composer.

use cpui_render::Rect;

/// Logical coordinates within the panel.
#[derive(Debug, Clone, Copy)]
pub struct PageLayout {
    /// Scrollable conversation area.
    pub body: Rect,
    /// Input surface and toolbar.
    pub composer: Rect,
    /// Editable text area.
    pub input: Rect,
    /// Send button.
    pub send: Rect,
    /// New conversation button.
    pub new: Rect,
    /// AI settings button.
    pub settings: Rect,
    /// Conversation heading.
    pub header: Rect,
}

impl PageLayout {
    /// Center the content in wide panels. The first draft fills the page.
    pub fn new(card: Rect, panel_header: f32, rows: usize, empty: bool) -> Self {
        let top = card.y + panel_header;
        let padding = 12.0;
        let width = (card.w - 2.0 * padding).clamp(0.0, 760.0);
        let x = card.x + (card.w - width) / 2.0;
        let header = Rect::new(x, top + 6.0, width, 34.0);
        let action = 28.0_f32.min(width);
        let new = Rect::new(header.right() - action, header.y + 3.0, action, 28.0);
        let desired = 12.0 + rows.clamp(3, 7) as f32 * 20.0 + 36.0;
        let available = (card.bottom() - padding - header.bottom() - 8.0).max(0.0);
        let height = if empty {
            available
        } else {
            desired.min(available)
        };
        let composer = Rect::new(x, card.bottom() - padding - height, width, height);
        let input = Rect::new(
            x + 12.0,
            composer.y + 8.0,
            (width - 24.0).max(0.0),
            (height - 44.0).max(0.0),
        );
        let footer_y = composer.bottom() - 34.0;
        let settings = Rect::new(
            x + 8.0,
            footer_y,
            if width >= 220.0 { 100.0 } else { 28.0 },
            26.0,
        );
        let send = Rect::new(composer.right() - 36.0, footer_y, 28.0, 26.0);
        let body = Rect::new(
            x,
            header.bottom() + 8.0,
            width,
            (composer.y - header.bottom() - 20.0).max(0.0),
        );
        Self {
            body,
            composer,
            input,
            send,
            new,
            settings,
            header,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_panels_center_the_page() {
        let card = Rect::new(100.0, 20.0, 1200.0, 700.0);
        let layout = PageLayout::new(card, 40.0, 3, false);
        assert_eq!(layout.composer.w, 760.0);
        assert_eq!(
            layout.composer.x - card.x,
            card.right() - layout.composer.right()
        );
        assert!(layout.body.bottom() < layout.composer.y);
    }

    #[test]
    fn input_grows_until_seven_rows() {
        let card = Rect::new(0.0, 0.0, 350.0, 600.0);
        let compact = PageLayout::new(card, 40.0, 3, false);
        let expanded = PageLayout::new(card, 40.0, 7, false);
        let capped = PageLayout::new(card, 40.0, 50, false);
        assert!(expanded.input.h > compact.input.h);
        assert_eq!(expanded.input.h, capped.input.h);
    }

    #[test]
    fn first_message_fills_the_space_below_the_header() {
        let card = Rect::new(0.0, 0.0, 350.0, 600.0);
        let empty = PageLayout::new(card, 40.0, 3, true);
        let active = PageLayout::new(card, 40.0, 3, false);
        assert_eq!(empty.body.h, 0.0);
        assert!(empty.input.y > empty.header.bottom());
        assert!(empty.input.h > active.input.h);
        assert_eq!(empty.composer.bottom(), card.bottom() - 12.0);
    }
}
