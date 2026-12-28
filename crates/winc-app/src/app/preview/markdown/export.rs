//! 导出 Markdown 预览中的图：把 ASCII 图的 SVG 源码写入选定的文件。

// 导出位置由本机的保存对话框选定，只访问本机。
#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：导出位置由本机的保存对话框选定"
)]

use super::*;
use crate::app::NoticeKind;

impl App {
    /// 把 ASCII 图的 SVG 源码 `svg` 写入 `to`，在状态栏提示已保存；失败时提示原因。
    pub(in crate::app) fn save_svg(&mut self, svg: &str, to: &Path) {
        match std::fs::write(to, svg) {
            Ok(()) => {
                let name = winc_editor::display_name(to);
                self.flash(t!("preview-markdown-ascii-saved", name = name));
            }
            Err(e) => self.notify(
                NoticeKind::Error,
                t!("preview-markdown-ascii-save-failed", error = e.to_string()),
            ),
        }
    }
}
