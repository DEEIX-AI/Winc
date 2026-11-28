use super::*;

impl App {
    pub(crate) fn swap_agent_panes(&mut self) {
        if let (Some(active), Some(peer)) = (&mut self.agent, &mut self.agent_peer) {
            peer.rects = active.rects;
            peer.shown = active.shown;
            peer.width = active.width;
            peer.maximized = active.maximized;
        }
        std::mem::swap(&mut self.agent, &mut self.agent_peer);
        self.agent_focus_right = !self.agent_focus_right;
    }

    pub(crate) fn toggle_agent_split(&mut self) {
        if self.agent_split
            && let Some(panel) = &mut self.agent
        {
            panel.width = ((panel.rects.body.w - 1.0) * 0.5).max(0.0).round();
            panel.maximized = false;
        }
        if self.agent_peer.is_none() {
            let mut peer = Box::new(Panel::new());
            if let Some(active) = &self.agent {
                peer.permissions = active.permissions;
                peer.backend = active.backend;
            }
            peer.workspace_prompt_required = true;
            peer.apply_saved_preferences(&self.state);
            self.agent_peer = Some(peer);
            self.swap_agent_panes();
            self.connect_agent();
            self.swap_agent_panes();
        }
        self.agent_split = !self.agent_split;
        self.relayout();
        self.request_redraw();
    }

    pub(crate) fn focus_agent_pane_at(&mut self, x: f32, y: f32) {
        let body = self.agent_rects().body;
        if self.agent_split
            && body.contains(x, y)
            && (x >= body.x + body.w * 0.5) != self.agent_focus_right
        {
            self.swap_agent_panes();
            self.focus = Focus::Agent;
            self.request_redraw();
        }
    }

    pub(in crate::app) fn scroll_agent(&mut self, x: f32, y: f32, pixels: f32) -> bool {
        self.focus_agent_pane_at(x, y);
        if !self.agent_rects().body.contains(x, y) {
            return false;
        }
        let animations_on = self.animations_on();
        if let Some(panel) = &mut self.agent {
            if panel.workspace_prompt_open() {
                panel.scroll_workspace_prompt(pixels);
                self.request_redraw();
                return true;
            }
            if panel.queue_viewport.contains(x, y) {
                panel.queue_scroll = (panel.queue_scroll + pixels).max(0.0);
            } else if panel.field.view.area.contains(x, y) {
                panel.field.wheel_scroll(pixels);
            } else if panel.viewport.contains(x, y) {
                panel.scroll_viewport(pixels);
                if pixels != 0.0 {
                    panel.reveal_scrollbar(Instant::now(), animations_on);
                }
            }
            self.request_redraw();
        }
        true
    }
}
