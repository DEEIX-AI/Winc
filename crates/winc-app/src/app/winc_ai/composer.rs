//! Place the Winc AI page in the shared panel.

use crate::app::{App, AuxTab};

pub(crate) use winc_ai::ui::PageLayout as WincAiParts;

impl App {
    pub(crate) fn winc_ai_parts(&self) -> WincAiParts {
        let card = self.terminal_dock_card(self.aux_tab_dock(AuxTab::WincAi));
        WincAiParts::new(
            card,
            crate::app::terminal::header_height(card),
            self.winc_ai.composer.rows(),
            self.winc_ai.messages().is_empty(),
        )
    }

    pub(crate) fn winc_ai_max_scroll(&self) -> f32 {
        (self.winc_ai.content_height - self.winc_ai_parts().body.h).max(0.0)
    }
}
