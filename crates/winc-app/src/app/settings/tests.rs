//! 设置的测试：按语言取格式化页上显示的行的辅助函数，以及「软件更新」按钮随更新状态的变化。

use super::*;

impl SettingsState {
    /// 返回语言 `id` 的格式化命令设置项；测试用（只有 Unix 上的格式化测试用到）。
    #[cfg(unix)]
    pub fn format_row(&self, id: &'static str) -> Option<&FormatRow> {
        self.tool_row(Setting::FormatCommand(id))
    }
}

/// 「软件更新」的按钮（见 `UpdateAction`）：应用能自己更新时，找到新版本后接着更新、显示下载、
/// 重新启动和重试；由别处更新的安装找到新版本后仍是检查更新。
#[test]
fn the_update_button_follows_the_update() {
    use crate::app::UpdateAction;
    use crate::winc::UpdateState;
    let found = UpdateState::Found("1.0".into());
    for (state, installs, action) in [
        (UpdateState::Checking, true, UpdateAction::Busy),
        (found.clone(), true, UpdateAction::Install),
        (found, false, UpdateAction::Check),
        (
            UpdateState::Downloading("1.0".into(), 40),
            true,
            UpdateAction::Downloading,
        ),
        (
            UpdateState::Ready("1.0".into()),
            true,
            UpdateAction::Restart,
        ),
        (
            UpdateState::InstallFailed("x".into()),
            true,
            UpdateAction::Retry,
        ),
    ] {
        assert_eq!(UpdateAction::of(&state, installs), action, "{state:?}");
    }
}
