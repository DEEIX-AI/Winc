//! 「关于」页：产品图标和它逐层出现的动画、链接、检查更新，以及复制版本信息。

use super::*;

impl App {
    /// 返回边长 `size`（物理像素）的产品图标（RGBA），首次用到或缩放改变时从应用图标的 SVG
    /// 渲染并留存。
    pub(crate) fn product_logo(&mut self, size: u32) -> &[u8] {
        const LOGO: &str = crate::app::setup::ICON;
        if self.settings.logo.as_ref().is_none_or(|&(s, _)| s != size) {
            let rgba = winc_preview::svg::load(LOGO, None, None)
                .map(|picture| picture.render(size, size).rgba)
                .unwrap_or_default();
            self.settings.logo = Some((size, rgba));
        }
        self.settings.logo.as_ref().map_or(&[], |(_, rgba)| rgba)
    }

    /// 每帧绘制前调用：「关于」页刚显示出来时播放一次图标逐层出现的动画。
    ///
    /// 设置浮层出现期间画的是开头的快照，动画等浮层出现之后再开始；动态效果关闭时不播放。
    pub(in crate::app) fn track_about_logo(&mut self) {
        if !self.settings.open {
            return;
        }
        let about = self.settings.selected.page() == crate::layout::SettingsPage::About
            && !self.settings_searching();
        if !about {
            self.settings.logo_played = false;
            self.motion.about_logo = None;
        } else if !std::mem::replace(&mut self.settings.logo_played, true) {
            let wait = match &self.settings.motion {
                Some((true, clock)) => super::animation::DIALOG_IN.mul_f32(1.0 - clock.linear()),
                _ => std::time::Duration::ZERO,
            };
            let total = wait + crate::app::setup::LOGO_BUILD;
            let delay = wait.as_secs_f32() / total.as_secs_f32();
            self.motion.about_logo = self.clock(total).map(|clock| (clock, delay));
        }
    }

    /// 返回「关于」页图标逐层出现的进度，0 到 1；没有在播放时为 `None`。
    pub(crate) fn about_logo_build(&self) -> Option<f32> {
        let (clock, delay) = self.motion.about_logo?;
        Some(((clock.linear() - delay) / (1.0 - delay)).clamp(0.0, 1.0))
    }

    /// 是否支持应用内更新：不支持时「关于」页只写明原因，不显示「检查更新」按钮。
    pub(crate) fn updates_supported(&self) -> bool {
        use crate::winc::UpdateState;
        !matches!(*self.link.shared.update_state.borrow(), UpdateState::Off)
    }

    /// 打开「关于」页的链接 `setting`：更新日志在阅读标签中打开，其余的在浏览器中打开，打不开
    /// 时在状态栏说明原因。
    pub(in crate::app) fn settings_open_link(&mut self, setting: Setting) {
        self.settings.selected = setting;
        if setting == Setting::ReleaseNotes {
            return self.settings_open_release_notes();
        }
        let Some(url) = crate::layout::about_link(setting) else {
            return;
        };
        if let Err(e) = crate::system::open_url(&url) {
            self.notify(
                NoticeKind::Error,
                t!("settings-link-open-failed", error = e.to_string()),
            );
        }
    }

    /// 处理「关于」页「检查更新」项的点击：macOS 上由 Sparkle 弹出更新窗口，其他平台在后台
    /// 检查更新，结果显示在该页和状态栏上。
    ///
    /// 当前版本不检查更新，或正在检查、下载时忽略本次点击。
    pub(in crate::app) fn settings_check_updates(&mut self) {
        self.settings.selected = Setting::Updates;
        if self.can_check_updates() {
            #[cfg(target_os = "macos")]
            crate::macos::check_for_updates(true);
            #[cfg(not(target_os = "macos"))]
            crate::updates::check();
        }
    }

    /// 是否可以检查更新：当前版本启用了更新检查，且没有正在检查、下载或已下载完成的更新。
    pub(crate) fn can_check_updates(&self) -> bool {
        use crate::winc::UpdateState;
        !matches!(
            *self.link.shared.update_state.borrow(),
            UpdateState::Off
                | UpdateState::Checking
                | UpdateState::Downloading(..)
                | UpdateState::Ready(_)
        )
    }

    /// 把版本信息（[`crate::system::info::report`]：版本、架构和系统）复制到剪贴板，供问题反馈
    /// 使用，并在状态栏提示；`setting` 是「关于」页的版本号一行。
    pub(in crate::app) fn settings_copy_value(&mut self, setting: Setting) {
        self.settings.selected = setting;
        let report = crate::system::info::report(self.display_protocol());
        self.set_clipboard(report, false);
        self.flash(t!("settings-version-info-copied"));
    }

    /// 窗口所用的显示协议：Linux 上为 `Wayland` 或 `X11`，其他平台和没有窗口时为 `None`。
    fn display_protocol(&self) -> Option<&'static str> {
        #[cfg(target_os = "linux")]
        {
            use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            let window = self.window.handle.as_ref()?;
            match window.display_handle().ok()?.as_raw() {
                RawDisplayHandle::Wayland(_) => Some("Wayland"),
                RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => Some("X11"),
                _ => None,
            }
        }
        #[cfg(not(target_os = "linux"))]
        None
    }
}
