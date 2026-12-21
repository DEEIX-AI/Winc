//! The Winc AI composer and its multiline message input.

mod paint;
mod textarea;

pub use paint::{ComposerHost, ComposerLabels, ComposerStyle};
pub use textarea::TextArea;

/// The message input and its toolbar.
#[derive(Debug, Clone, Default)]
pub struct Composer {
    /// Editable multiline message.
    pub textarea: TextArea,
}

impl Composer {
    /// Clear the draft and restore the initial height.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Number of visible input rows.
    pub fn rows(&self) -> usize {
        self.textarea.rows()
    }

    /// Whether the draft contains a message.
    pub fn can_send(&self) -> bool {
        !self.textarea.field.text().trim().is_empty()
    }
}
