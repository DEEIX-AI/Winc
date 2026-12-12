//! Preserve native window corners while keeping panel corners square.

use super::*;

impl App {
    /// 按系统窗口更新 `WindowState::corner_radii`；全屏时窗口没有圆角。
    ///
    /// 在窗口创建、大小改变（含最大化、贴靠与全屏的切换）和窗口装饰改变时调用。
    pub(in crate::app) fn sync_window_corners(&mut self) {
        self.window.corner_radii = match &self.window.handle {
            Some(_) if self.window.fullscreen => [0.0; 4],
            #[cfg(windows)]
            Some(window) => {
                [crate::windows::corner_radius(window, self.window.corners_supported); 4]
            }
            #[cfg(target_os = "macos")]
            Some(window) => crate::macos::window_corner_radii(window),
            _ => [0.0; 4],
        };
    }

    /// Main panels remain square, including near native window corners.
    pub(crate) fn island_corners(&self, _card: Rect) -> [f32; 4] {
        [if self.config.ui_cards == Some(true) {
            10.0
        } else {
            RADIUS_ISLAND
        }; 4]
    }
}
