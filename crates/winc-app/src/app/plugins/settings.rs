//! 设置页中的插件开关。

use super::*;

impl App {
    /// 该插件是否显示开关。
    pub(crate) fn plugin_has_switch(&self, index: usize) -> bool {
        self.plugins
            .as_ref()
            .and_then(|plugins| plugins.on.get(index))
            .is_some_and(|status| {
                matches!(
                    status,
                    PluginStatus::On | PluginStatus::Off | PluginStatus::ProjectOff
                )
            })
    }
}
