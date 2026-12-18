//! 终端和运行按钮使用的 Python 环境：用户为项目选择的解释器（命令「选择 Python 解释器」，见
//! [`picker`]），没有选择时按项目目录自动选择。
//!
//! 选择按打开的这组目录记在现场里（[`winc_config::Session::python`]）。运行按钮用选择的解释器
//! 运行脚本；新建的终端加载解释器所在的环境，选择的是不在环境中的解释器时不加载环境。远端的
//! 目录记的是那台主机上的路径，由那里的 shell 集成脚本加载环境。用户亲自
//! 选择的环境不再询问；自动找到的启动目录中的环境要先同意（见 [`App::python_choices`]）。

pub(crate) mod found;
pub(crate) mod picker;

use std::path::{Path, PathBuf};

use super::*;
use crate::app::terminal::helper::{bytes_path, default_shell_applies};

/// 新建的终端怎样加载 Python 环境。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TermPython {
    /// 不加载。
    Off,
    /// 加载启动目录中的 `.venv`、`venv`（有的话）。
    Found,
    /// 加载用户为项目选择的环境，值是环境的目录。
    Chosen(PathBuf),
}

impl TermPython {
    /// 远端的集成脚本接收的写法：`0` 不加载，`1` 加载启动目录中的，其他是环境的目录。
    pub(super) fn remote_arg(&self) -> &str {
        match self {
            TermPython::Off => "0",
            TermPython::Found => "1",
            TermPython::Chosen(root) => root.to_str().unwrap_or("0"),
        }
    }
}

/// 主机上的解释器 `python` 所在的环境的目录：解释器在 `bin` 中时是它的上一级，否则为 `None`。
fn host_env_root(python: &Path) -> Option<PathBuf> {
    let bin = python.parent().filter(|dir| dir.ends_with("bin"))?;
    bin.parent().map(Path::to_path_buf)
}

impl App {
    /// 用户为打开的这组目录选择的解释器；没有选择（自动）时为 `None`。
    pub(crate) fn chosen_python(&self) -> Option<PathBuf> {
        self.current_session()?.python.clone()
    }

    /// 为打开的这组目录选择解释器 `python`，`None` 表示自动选择；写入现场。
    pub(in crate::app) fn choose_python(&mut self, python: Option<PathBuf>) {
        let Some(key) = self.session_key() else {
            return;
        };
        self.update_state(
            move |state| match state.sessions.iter_mut().find(|s| s.folder == key) {
                Some(session) => session.python = python,
                None => state.set_session(winc_config::Session {
                    folder: key,
                    python,
                    ..Default::default()
                }),
            },
        );
    }

    /// 在目录 `dir` 新建的终端是否加载用户选择的环境：`dir` 是打开的某个目录或其中的目录，与
    /// 第一个目录在同一台机器上，且选择过解释器时返回加载方式，否则为 `None`。
    ///
    /// 远端的选择是那台主机上的路径，环境的目录按路径写法取得，不访问那台主机。
    fn chosen_term_python(&self, dir: &Path) -> Option<TermPython> {
        let python = self.chosen_python()?;
        let root = self.editor.root()?.to_path_buf();
        let host = |path: &Path| winc_backend::locate(path).map(|at| at.target);
        let remote = host(dir).is_some();
        let local_shell = default_shell_applies(&os_bytes(dir.as_os_str()), cfg!(windows));
        if host(&root) != host(dir) || !(remote || local_shell) {
            return None;
        }
        let mut folders = std::iter::once(root).chain(self.extra_folders());
        if !folders.any(|folder| dir.starts_with(folder)) {
            return None;
        }
        let env = match remote {
            true => host_env_root(&python),
            false => found::env_of(&python, cfg!(windows))
                .root()
                .map(Path::to_path_buf),
        };
        Some(env.map_or(TermPython::Off, TermPython::Chosen))
    }

    /// 返回各个待建标签怎样加载 Python 环境；有环境尚未询问过时弹出提示并返回 `None`，回答之后
    /// 再建。
    ///
    /// 用户为项目选择过解释器时，打开的目录中的终端加载它所在的环境，不再询问。否则按
    /// `terminal.detectVenv` 处理启动目录中的 `.venv`、`venv`：环境里的程序排在 `PATH` 最前，
    /// 会先于系统中的同名命令运行，默认首次询问并按环境的目录记住加载或不加载（见
    /// [`App::answered_python_environment`]）。没有窗口（测试）时无法询问，按同意处理。
    pub(in crate::app) fn python_choices(&mut self) -> Option<Vec<TermPython>> {
        let count = self.terminal.want.len();
        if self.config.terminal_shell_integration == Some(false) {
            return Some(vec![TermPython::Off; count]);
        }
        if self.terminal.python_asking.is_some() {
            return None;
        }
        let mode = self.config.terminal_detect_venv.unwrap_or_default();
        let root = self.terminal_cwd();
        let mut choices = Vec::with_capacity(count);
        for want in &self.terminal.want {
            let dir = bytes_path(if want.is_empty() { &root } else { want });
            // 没有打开目录时终端从用户的家目录启动，那里的环境是用户自己的，不询问。
            if dir.as_os_str().is_empty() {
                choices.push(match mode {
                    winc_config::TerminalPythonEnv::Off => TermPython::Off,
                    winc_config::TerminalPythonEnv::Ask
                    | winc_config::TerminalPythonEnv::Always => TermPython::Found,
                });
                continue;
            }
            if let Some(chosen) = self.chosen_term_python(&dir) {
                choices.push(chosen);
                continue;
            }
            match mode {
                winc_config::TerminalPythonEnv::Off => {
                    choices.push(TermPython::Off);
                    continue;
                }
                winc_config::TerminalPythonEnv::Always => {
                    choices.push(TermPython::Found);
                    continue;
                }
                winc_config::TerminalPythonEnv::Ask => {}
            }
            let candidates = [".venv", "venv"].map(|name| dir.join(name));
            // 远端的目录不能在界面线程上查询：按文件树上看得到的目录判断，看不到时不加载，
            // 不会在没有询问的情况下加载远端的环境。
            let venv = if winc_backend::is_remote(&dir) {
                let listed = |venv: &PathBuf| self.known_folder(venv) == Some(true);
                match candidates.into_iter().find(listed) {
                    Some(venv) => Some(venv),
                    None => {
                        choices.push(TermPython::Off);
                        continue;
                    }
                }
            } else {
                let found = |venv: &PathBuf| winc_backend::fs::is_file(venv.join("pyvenv.cfg"));
                candidates.into_iter().find(found)
            };
            let Some(venv) = venv else {
                choices.push(TermPython::Found);
                continue;
            };
            match self.state.python_env(&venv) {
                Some(true) => choices.push(TermPython::Found),
                Some(false) => choices.push(TermPython::Off),
                None if self.window.handle.is_none() => choices.push(TermPython::Found),
                None => {
                    self.ask_python_environment(venv);
                    return None;
                }
            }
        }
        Some(choices)
    }

    /// 询问是否为终端加载 Python 环境 `venv`。
    fn ask_python_environment(&mut self, venv: PathBuf) {
        let message = winc_i18n::t!("terminal-python-confirm");
        let path = venv.display().to_string();
        let detail = winc_i18n::t!("terminal-python-confirm-detail", path = path);
        use crate::app::lifecycle::alert::AlertButton;
        let buttons = vec![
            AlertButton::new(winc_i18n::t!("terminal-python-confirm-action")),
            AlertButton::cancel(winc_i18n::t!("terminal-python-confirm-decline")),
        ];
        let asked = venv.clone();
        let shown = self.show_alert(message, &detail, buttons, None, move |index, _| {
            Some(UserEvent::PythonEnvironment(asked.clone(), index == 0))
        });
        // 提示框暂时无法弹出（已有别的提示框）时不记录，下一次排版再问。
        if shown {
            self.terminal.python_asking = Some(venv);
        }
    }

    /// 提示框中回答了是否加载 Python 环境 `venv`，然后建等着的标签。
    ///
    /// 加载与不加载均持久记录，同一个环境不再重复询问，可在设置中撤销。
    pub(crate) fn answered_python_environment(&mut self, venv: PathBuf, load: bool) {
        self.update_state(move |state| state.remember_python_env(&venv, load));
        self.sync_settings_listed();
        self.terminal.python_asking = None;
        self.relayout();
        self.request_redraw();
    }

    /// 撤销设置页中第 `index` 条已记住的 Python 环境，并同步通知所有窗口立即失效。
    pub(in crate::app) fn forget_python_env(&mut self, index: usize) {
        if let Some((root, _)) = self.state.python_envs().get(index).cloned() {
            self.revoke_python_env(Some(root));
        }
    }

    /// 清除全部已记住的 Python 环境，并同步通知所有窗口立即失效。
    pub(in crate::app) fn clear_python_envs(&mut self) {
        if !self.state.python_envs().is_empty() {
            self.revoke_python_env(None);
        }
    }

    /// 持久化撤销 `root`（`None` 表示全部）的 Python 环境记录，并同步通知所有编辑窗口。
    fn revoke_python_env(&mut self, root: Option<PathBuf>) {
        let target = root.clone();
        self.update_state(move |state| match target.as_deref() {
            Some(path) => state.forget_python_env(path),
            None => state.clear_python_envs(),
        });
        self.apply_python_env_forget(root.as_deref());
        if self.is_settings_window() {
            self.link
                .shared
                .request(crate::winc::Request::PythonEnvForget(root));
        }
    }

    /// 在本窗口中撤销 `root`（`None` 表示全部）的 Python 环境记录并刷新设置页列表。
    pub(crate) fn apply_python_env_forget(&mut self, root: Option<&Path>) {
        match root {
            Some(path) => self.state.forget_python_env(path),
            None => self.state.clear_python_envs(),
        }
        self.sync_settings_listed();
        self.request_redraw();
    }
}
