//! Multiline message input for the Winc AI composer.

use cpui_render::{Frame, Rect};
use winc_ui::field::TextField;
use winc_ui::textarea::{AreaPaint, TextAreaStyle, draw_area_field, wrap_area_field};

/// Editable message input and its visible height.
#[derive(Debug, Clone)]
pub struct TextArea {
    /// Shared text editing state, including selection and undo.
    pub field: TextField,
    rows: usize,
}

impl Default for TextArea {
    fn default() -> Self {
        Self {
            field: TextField::multiline(),
            rows: 3,
        }
    }
}

impl TextArea {
    /// Number of visible input rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Paint the message input using the shared text editor.
    pub(super) fn paint(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        style: &TextAreaStyle<'_>,
        focused: bool,
        placeholder: &str,
    ) -> AreaPaint {
        let wrap = wrap_area_field(style, frame, area.w, &mut self.field, focused);
        self.rows = wrap.lines().clamp(3, 7);
        draw_area_field(
            style,
            frame,
            area,
            &mut self.field,
            wrap,
            placeholder,
            focused,
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::Composer;

    #[test]
    fn draft_is_multiline_and_reset_clears_it() {
        let mut composer = Composer::default();
        composer.textarea.field.insert("first\nsecond");
        assert_eq!(composer.textarea.field.text(), "first\nsecond");
        assert!(composer.can_send());
        composer.reset();
        assert!(!composer.can_send());
        assert_eq!(composer.rows(), 3);
    }
}
