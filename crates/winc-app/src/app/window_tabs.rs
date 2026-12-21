//! Winc's window tab bar and its shared hit geometry.

use super::*;
use crate::winc::{WindowKey, WindowTabCommand};
use cpui_render::Rect;

pub(crate) const HEIGHT: f32 = 46.0;
const GAP: f32 = 6.0;
const MAX_WIDTH: f32 = 220.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowTab {
    pub key: WindowKey,
    pub title: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    Select(WindowKey),
    Close(WindowKey),
    New,
}

pub(crate) struct TabParts {
    pub key: WindowKey,
    pub tab: Rect,
    pub close: Rect,
}

pub(crate) struct Parts {
    pub tabs: Vec<TabParts>,
    pub new: Rect,
}

impl Parts {
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        for tab in &self.tabs {
            if tab.close.contains(x, y) {
                return Some(Hit::Close(tab.key));
            }
            if tab.tab.contains(x, y) {
                return Some(Hit::Select(tab.key));
            }
        }
        self.new.contains(x, y).then_some(Hit::New)
    }
}

impl App {
    pub(crate) fn window_tabs_enabled(&self) -> bool {
        #[cfg(target_os = "macos")]
        return crate::macos::window_tabs_enabled() && !self.is_settings_window();
        #[cfg(not(target_os = "macos"))]
        false
    }

    pub(crate) fn window_tabs_visible(&self) -> bool {
        self.window_tabs_enabled() && self.window_tabs.len() > 1
    }

    pub(in crate::app) fn run_window_tab_action(&mut self, action: winc_keymap::Action) {
        use winc_keymap::Action;
        if !self.window_tabs_enabled() {
            return;
        }
        let Some(key) = self.link.key else { return };
        let command = match action {
            Action::NewWindowTab => WindowTabCommand::New(key),
            Action::CloseWindowTab => WindowTabCommand::Close(key),
            Action::CloseOtherWindowTabs => WindowTabCommand::CloseOthers(key),
            Action::PreviousWindowTab => WindowTabCommand::Previous(key),
            Action::NextWindowTab => WindowTabCommand::Next(key),
            Action::MoveWindowTabToNewWindow => WindowTabCommand::MoveToWindow(key),
            Action::MergeAllWindows => WindowTabCommand::MergeAll,
            _ => return,
        };
        self.link
            .shared
            .request(crate::winc::Request::WindowTab(command));
    }

    pub(crate) fn window_tab_parts(&self) -> Parts {
        let start = self.traffic_lights_end() + GAP;
        let available = (self.layout.window.w - start - BUTTON - 3.0 * GAP).max(0.0);
        let count = self.window_tabs.len();
        let width = if count == 0 {
            0.0
        } else {
            ((available - GAP * (count - 1) as f32) / count as f32).clamp(0.0, MAX_WIDTH)
        };
        let mut x = start;
        let mut tabs = Vec::with_capacity(count);
        for item in &self.window_tabs {
            let tab = Rect::new(x, 6.0, width, HEIGHT - 12.0);
            let close = if width >= 60.0 {
                Rect::new(tab.right() - 24.0, tab.y + (tab.h - 20.0) / 2.0, 20.0, 20.0)
            } else {
                Rect::default()
            };
            tabs.push(TabParts {
                key: item.key,
                tab,
                close,
            });
            x += width + GAP;
        }
        Parts {
            tabs,
            new: Rect::new(
                x,
                (HEIGHT - BUTTON) / 2.0,
                BUTTON.min((self.layout.window.w - x).max(0.0)),
                BUTTON,
            ),
        }
    }

    pub(crate) fn press_window_tab(&mut self, hit: Hit) {
        let command = match hit {
            Hit::Select(key) => WindowTabCommand::Select(key),
            Hit::Close(key) => WindowTabCommand::Close(key),
            Hit::New => {
                let Some(key) = self.link.key else { return };
                WindowTabCommand::New(key)
            }
        };
        self.link
            .shared
            .request(crate::winc::Request::WindowTab(command));
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn update_window_tabs(&mut self, tabs: Vec<WindowTab>) {
        if self.window_tabs != tabs {
            let was_visible = self.window_tabs_visible();
            self.window_tabs = tabs;
            if was_visible != self.window_tabs_visible() {
                if let Some(lights) = &self.link.traffic_lights {
                    let height = if self.window_tabs_visible() {
                        HEIGHT
                    } else {
                        2.0 * winc_theme::ISLAND_MARGIN + winc_theme::TOP_BAR
                    };
                    lights.set_bar_height(f64::from(height));
                }
                self.relayout();
                self.place_traffic_lights();
            }
            self.request_redraw();
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn window_tab_title(&self) -> String {
        self.window_title()
            .unwrap_or_else(|| winc_layout::PRODUCT_NAME.to_owned())
    }
}
