//! 新终端的启动目录：打开的目录，没有打开目录时按设置（`terminal.startFolder`）。

use std::path::{Path, PathBuf};

use super::*;

impl App {
    /// 是否开着终端，且都没有输入过内容、没有运行配置。
    pub(in crate::app) fn terminals_untouched(&self) -> bool {
        let t = &self.terminal;
        let mut panes = t.all_tabs().flat_map(TermTab::panes);
        t.tab_count() > 0 && panes.all(|tab| !tab.typed && tab.run.is_none())
    }

    /// 打开的目录。没有打开目录时为空，表示用户主目录（辅助进程按空路径处理）。
    pub(super) fn terminal_cwd(&self) -> Vec<u8> {
        self.editor
            .root()
            .map(|root| os_bytes(root.as_os_str()))
            .unwrap_or_default()
    }

    /// 没有指定目录的新终端从哪里启动：打开的目录，没有时是设置中的启动目录。设置为空、写法
    /// 不符或目录不存在时为空，从用户主目录启动。
    pub(super) fn terminal_start_dir(&self) -> Vec<u8> {
        if self.editor.root().is_some() {
            return self.terminal_cwd();
        }
        let home = crate::app::workspace::picker::home_dir();
        (self.config.terminal_start_folder.as_deref())
            .and_then(|text| start_folder(text, home.as_deref()))
            .filter(|dir| winc_backend::fs::is_dir(dir))
            .map(|dir| os_bytes(dir.as_os_str()))
            .unwrap_or_default()
    }
}

/// 展开设置中的启动目录 `text`：`~` 和 `~/` 开头的路径相对于用户主目录 `home`（Windows 上也接受
/// `~\`），其余须是绝对路径。写法不符或需要主目录而 `home` 为 `None` 时返回 `None`。
fn start_folder(text: &str, home: Option<&Path>) -> Option<PathBuf> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('~') {
        let separator = |c: char| c == '/' || (cfg!(windows) && c == '\\');
        if !rest.is_empty() && !rest.starts_with(separator) {
            return None;
        }
        let rest = rest.trim_start_matches(separator);
        return home.map(|home| match rest.is_empty() {
            true => home.to_path_buf(),
            false => home.join(rest),
        });
    }
    let path = PathBuf::from(text);
    path.is_absolute().then_some(path)
}
