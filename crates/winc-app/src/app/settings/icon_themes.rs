//! 「外观」页的文件图标主题：选择、从 VS Code 或 `.vsix` 文件导入。
//!
//! 读取、安装都在后台进行，完成后发送 [`UserEvent::IconThemeReady`]，由
//! [`App::finish_icon_work`] 取回结果。关闭设置后仍会装完并换上刚装的主题，只是不再弹出菜单。

use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use super::*;
use crate::icon_theme::store::{self, Available, Folder, Installed, Vsix};

/// 后台工作的结果。
#[derive(Debug)]
pub(crate) enum IconWork {
    /// VS Code 已安装的扩展中的图标主题，以及读取中的错误。
    VsCode(Vec<Available>, Vec<String>),
    /// 安装的结果；第二项是要换用的主题 id，为空时用装好的第一个。
    Installed(Result<Vec<Installed>, String>, Option<String>),
}

impl App {
    /// 图标主题目录：配置文件所在目录下的 `icon-themes`；没有配置文件时为 `None`。
    pub(in crate::app) fn icon_themes_dir(&self) -> Option<PathBuf> {
        let config = self.store.config_path.as_deref()?;
        Some(config.parent()?.join("icon-themes"))
    }

    /// 重新列出安装好的图标主题（设置中的菜单和当前选择的名字用它）。
    pub(in crate::app) fn refresh_icon_themes(&mut self) {
        self.settings.icons.themes = self
            .icon_themes_dir()
            .map(|dir| store::installed(&dir))
            .unwrap_or_default();
    }

    /// 按配置换用图标主题；找不到或读不出时改用自带的图标并提示原因。
    pub(in crate::app) fn apply_icon_theme(&mut self) {
        let dir = self.icon_themes_dir();
        let id = self.config.icon_theme.clone();
        if let Err(error) = crate::icon_theme::apply(dir.as_deref(), id.as_deref()) {
            self.notify(NoticeKind::Warning, error);
        }
        self.request_redraw();
    }

    /// 「图标主题」一行显示的名字：当前主题的名字，自带的图标为「Winc」。
    pub(crate) fn icon_theme_label(&self) -> String {
        match &self.config.icon_theme {
            None => t!("settings-icon-theme-winc").to_owned(),
            Some(id) => self
                .settings
                .icons
                .themes
                .iter()
                .find(|theme| &theme.id == id)
                .map_or_else(|| id.clone(), |theme| theme.label.clone()),
        }
    }

    /// 换用第 `index` 个图标主题：0 是自带的图标，其余是 [`SettingsState::icon_themes`] 中的
    /// 第 `index - 1` 个。
    pub(in crate::app) fn set_icon_theme(&mut self, index: usize) {
        let id = match index {
            0 => None,
            i => match self.settings.icons.themes.get(i - 1) {
                Some(theme) => Some(theme.id.clone()),
                None => return,
            },
        };
        if self.config.icon_theme != id {
            self.config.icon_theme = id;
            self.save_config();
        }
        self.apply_icon_theme();
    }

    /// 删除当前图标主题所在的扩展，改回自带的图标。
    pub(in crate::app) fn remove_icon_theme(&mut self) {
        let Some(id) = self.config.icon_theme.clone() else {
            return;
        };
        let (Some(dir), Some(theme)) = (
            self.icon_themes_dir(),
            self.settings
                .icons
                .themes
                .iter()
                .find(|t| t.id == id)
                .cloned(),
        ) else {
            return;
        };
        if let Err(error) = store::remove(&dir, &theme.extension) {
            let message = t!("icon-theme-remove-failed", error = error.to_string());
            return self.notify(NoticeKind::Error, message);
        }
        self.config.icon_theme = None;
        self.save_config();
        self.apply_icon_theme();
        self.refresh_icon_themes();
        self.notify(
            NoticeKind::Done,
            t!("icon-theme-removed", name = theme.label.as_str()),
        );
    }

    /// 在后台执行 `job`，完成后由 [`App::finish_icon_work`] 取回结果。
    fn icon_work(&mut self, job: impl FnOnce() -> IconWork + Send + 'static) {
        let (send, receive) = channel();
        self.settings.icons.work.push(receive);
        self.spawn_blocking_then(UserEvent::IconThemeReady, move || {
            let _ = send.send(job());
        });
    }

    /// 列出 VS Code 已安装的扩展中的图标主题，读完后弹出导入菜单。
    pub(in crate::app) fn discover_icon_imports(&mut self) {
        let root = std::env::var_os("VSCODE_EXTENSIONS")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|p| p.join(".vscode/extensions")));
        self.icon_work(move || {
            let (themes, errors) = root.as_deref().map(store::vscode).unwrap_or_default();
            IconWork::VsCode(themes, errors)
        });
    }

    /// 安装本地的 `.vsix` 文件 `path`。
    pub(in crate::app) fn install_icon_vsix(&mut self, path: &Path) {
        let Some(dir) = self.icon_themes_dir() else {
            return;
        };
        let path = path.to_owned();
        self.icon_work(move || {
            #[allow(clippy::disallowed_methods, reason = "读取用户选择的本机 .vsix 文件")]
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()));
            let installed = bytes.and_then(|bytes| {
                let vsix = Vsix::open(&bytes)?;
                store::install(&vsix, &dir)
            });
            IconWork::Installed(installed, None)
        });
    }

    /// 导入 VS Code 已安装的扩展中的第 `index` 个图标主题。
    pub(in crate::app) fn import_vscode_icon_theme(&mut self, index: usize) {
        let (Some(theme), Some(dir)) = (
            self.settings.icons.imports.get(index).cloned(),
            self.icon_themes_dir(),
        ) else {
            return;
        };
        self.icon_work(move || {
            let installed = store::install(&Folder(theme.folder), &dir);
            IconWork::Installed(installed, Some(theme.id))
        });
    }

    /// 取回后台工作的结果：弹出搜索结果、导入来源的菜单，或者换上刚装好的主题。
    pub(in crate::app) fn finish_icon_work(&mut self) {
        let mut done = Vec::new();
        self.settings
            .icons
            .work
            .retain(|receiver| match receiver.try_recv() {
                Ok(work) => {
                    done.push(work);
                    false
                }
                Err(TryRecvError::Empty) => true,
                Err(TryRecvError::Disconnected) => false,
            });
        for work in done {
            self.finish_one_icon_work(work);
        }
    }

    fn finish_one_icon_work(&mut self, work: IconWork) {
        match work {
            IconWork::VsCode(found, errors) => {
                self.settings.icons.imports = found;
                if !errors.is_empty() {
                    self.notify(NoticeKind::Warning, errors.join("\n"));
                }
                self.open_icon_menu(Setting::ImportIconTheme, MenuTarget::ImportIconTheme);
            }
            IconWork::Installed(Ok(themes), preferred) => {
                self.refresh_icon_themes();
                let chosen = preferred
                    .and_then(|id| themes.iter().find(|t| t.id == id))
                    .or(themes.first());
                let Some(theme) = chosen.cloned() else {
                    return;
                };
                if self.config.icon_theme.as_deref() != Some(theme.id.as_str()) {
                    self.config.icon_theme = Some(theme.id.clone());
                    self.save_config();
                }
                // 重新安装同一个主题时文件已换过，按新文件重新读入。
                let dir = self.icon_themes_dir();
                if let Err(error) = crate::icon_theme::reload(dir.as_deref(), &theme.id) {
                    self.notify(NoticeKind::Warning, error);
                } else {
                    self.notify(
                        NoticeKind::Done,
                        t!("icon-theme-installed", name = theme.label.as_str()),
                    );
                }
                self.request_redraw();
            }
            IconWork::Installed(Err(error), _) => self.notify(
                NoticeKind::Error,
                t!("icon-theme-install-failed", error = error.as_str()),
            ),
        }
    }

    /// 在设置行 `setting` 下方弹出菜单 `target`；设置已关闭或换了页时不弹出。
    fn open_icon_menu(&mut self, setting: Setting, target: MenuTarget) {
        if !self.settings.open || self.settings.selected.page() != setting.page() {
            return;
        }
        self.settings.selected = setting;
        self.settings_scroll_into_view();
        if let Some(row) = self.settings_layout().row(setting) {
            let anchor = menu_below(row.row.inset(4.0, 4.0));
            self.open_context_menu(target, anchor);
        }
    }

    /// 打开「图标主题」的菜单：先重新列出安装好的主题。
    pub(in crate::app) fn open_icon_theme_menu(&mut self) {
        self.refresh_icon_themes();
        self.settings.selected = Setting::IconTheme;
        let Some(row) = self.settings_layout().row(Setting::IconTheme).copied() else {
            return;
        };
        let (_, y) = menu_below(row.control);
        self.open_context_menu(MenuTarget::IconTheme, (row.control.right(), y));
    }
}

/// 设置中「文件图标」一组的状态。
#[derive(Debug, Default)]
pub(crate) struct IconState {
    /// 安装好的图标主题，打开设置、打开菜单和安装、删除后重新列出。
    pub(crate) themes: Vec<Installed>,
    /// 上次在 VS Code 已安装的扩展中找到的图标主题。
    pub(crate) imports: Vec<Available>,
    /// 正在后台进行的读取、安装，各项互不影响；关闭设置后照常完成。
    work: Vec<Receiver<IconWork>>,
}
