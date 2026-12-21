//! Winc AI page, rendered in the shared auxiliary panel.

mod composer;
mod conversation;
mod header;

use super::*;
use crate::app::Focus;

pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let parts = app.winc_ai_parts();
    if parts.composer.w < 32.0 || parts.composer.h < 24.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    header::draw(app, frame, parts, &palette);
    conversation::draw(app, frame, parts.body, &palette);
    composer::draw(app, frame, parts, &palette);
}
