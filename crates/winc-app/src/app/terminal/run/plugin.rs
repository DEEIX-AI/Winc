//! 使用运行配置启动插件命令。

use winc_config::plugin::{ContextVariable, Platform, Reference, relative_path, substitute};
use winc_core::Lines;

use super::super::helper::{bytes_path, terminal_ssh_args};
use crate::app::plugins::{PluginCommand, matches_platform, program_platform};

mod variables;
mod windows;
use super::*;

impl App {
    pub(in crate::app) fn run_plugin_command(&mut self, index: usize) -> bool {
        let Some(command) = self.plugin_command(index) else {
            return false;
        };
        let at = self.plugin_command_context();
        if !at.available(command) {
            return false;
        }
        let folder = at
            .folder
            .map(Path::to_path_buf)
            .or_else(std::env::home_dir)
            .unwrap_or_default();
        let terminal = command.command.terminal && self.terminal_enabled();
        let shell = self.config.terminal_shell.as_deref();
        let kind = plugin_shell(&folder, shell);
        if !command.broad
            && matches!(kind, ShellKind::Posix | ShellKind::Wsl)
            && winc_config::plugin::plain_program(&command.command.run.command)
                .is_some_and(|program| program.contains('\\'))
        {
            return false;
        }
        let Some(mut config) = variables::resolve(
            &command.command.run,
            &folder,
            kind,
            |reference| match reference {
                Reference::Setting(key) => command.values.get(key).cloned(),
                Reference::Context(variable) => at.value(variable),
                Reference::Unknown(_) => None,
            },
            at.file.and_then(Path::parent),
            at.root,
        ) else {
            self.notify(
                NoticeKind::Error,
                t!("settings-plugin-command-values").to_owned(),
            );
            return false;
        };
        if at.platform == Some(Platform::Windows) {
            let approved = (!command.broad)
                .then(|| winc_config::plugin::plain_program(&command.command.run.command))
                .flatten();
            let Some(line) = windows::command(&config.command, kind, approved.as_deref()) else {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-plugin-command-values").to_owned(),
                );
                return false;
            };
            config.command = line;
        }
        let entry = RunEntry {
            folder,
            config,
            detected: false,
            plugin: Some(Box::new(command.clone())),
        };
        if terminal {
            self.start_run(entry);
        } else {
            self.run_plugin_in_background(entry);
        }
        true
    }

    pub(in crate::app) fn discard_inactive_plugin_runs(&mut self) {
        if self
            .terminal
            .run_queue
            .iter()
            .all(|start| start.entry.plugin.is_none())
        {
            return;
        }
        let mut queue = std::mem::take(&mut self.terminal.run_queue);
        queue.retain(|start| {
            start
                .entry
                .plugin
                .as_deref()
                .is_none_or(|command| self.plugin_run_available(command, &start.entry.folder))
        });
        self.terminal.run_queue = queue;
    }

    fn run_plugin_in_background(&mut self, entry: RunEntry) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let shell = self.config.terminal_shell.clone();
        winc_editor::background::spawn_blocking(move || {
            let (launch, env) = run_launch_mode(
                &entry.config,
                &entry.folder,
                plugin_local_shell(&entry.folder, shell.as_deref()).as_deref(),
                cfg!(windows),
                Vec::new(),
                false,
                true,
            );
            let program = launch
                .program
                .as_deref()
                .map(bytes_path)
                .or_else(|| {
                    if cfg!(windows) {
                        Some(PathBuf::from("powershell.exe"))
                    } else {
                        std::env::var_os("SHELL")
                            .filter(|shell| !shell.is_empty())
                            .map(PathBuf::from)
                    }
                })
                .unwrap_or_else(|| PathBuf::from("/bin/sh"));
            let mut process = std::process::Command::new(program);
            #[cfg(windows)]
            if let [args @ .., marker, line] = &launch.args[..]
                && marker == winc_pty::protocol::RAW_CMD_TAIL
            {
                use std::os::windows::process::CommandExt;
                process
                    .args(args.iter().map(|arg| bytes_path(arg)))
                    .raw_arg(bytes_path(line));
            } else {
                process.args(launch.args.iter().map(|arg| bytes_path(arg)));
            }
            #[cfg(not(windows))]
            process.args(launch.args.iter().map(|arg| bytes_path(arg)));
            process.envs(
                env.iter()
                    .map(|(key, value)| (bytes_path(key), bytes_path(value))),
            );
            if !launch.cwd.is_empty() {
                process.current_dir(bytes_path(&launch.cwd));
            }
            if let Some(failure) = winc_editor::shell::background_failure(&mut process) {
                let message = t!(
                    "settings-plugin-command-failed",
                    title = entry.config.name.as_str(),
                    detail = failure
                );
                let _ = proxy.send_event(UserEvent::PluginCommandFailed(message));
            }
        });
    }
}

pub(in crate::app) struct PluginCommandContext<'a> {
    root: Option<&'a Path>,
    folder: Option<&'a Path>,
    file: Option<&'a Path>,
    document: Option<&'a winc_editor::Document>,
    platform: Option<Platform>,
}

impl PluginCommandContext<'_> {
    pub(in crate::app) fn available(&self, command: &PluginCommand) -> bool {
        (!command.needs_file || self.file.is_some())
            && (!command.needs_root || self.root.is_some())
            && matches_platform(command.platforms, self.platform)
    }

    fn value(&self, variable: ContextVariable) -> Option<String> {
        let path = || native_path(self.file?);
        match variable {
            ContextVariable::ProjectRoot => native_path(self.root?),
            ContextVariable::FilePath => path(),
            ContextVariable::FileDir => native_path(self.file?.parent()?),
            ContextVariable::FileName => Some(winc_editor::file_name(self.file?)?.into_owned()),
            ContextVariable::FileStem => {
                let name = winc_editor::file_name(self.file?)?;
                let stem = name
                    .rsplit_once('.')
                    .filter(|(stem, _)| !stem.is_empty())
                    .map_or(name.as_ref(), |(stem, _)| stem);
                Some(stem.to_owned())
            }
            ContextVariable::FileLine => {
                self.file?;
                let doc = self.document?;
                Some((1 + doc.text().line_of(doc.selection.head)).to_string())
            }
        }
    }
}

impl App {
    pub(in crate::app) fn plugin_command_context(&self) -> PluginCommandContext<'_> {
        let root = self.editor.root();
        let active = self.editor.active();
        let path = active.and_then(|doc| doc.path.as_deref());
        let folder = root.or_else(|| path.and_then(Path::parent));
        let file = active
            .filter(|doc| !doc.is_new_file() && !doc.is_pending())
            .and(path)
            .filter(|path| {
                (path.is_absolute() || winc_backend::is_remote(path))
                    && folder.is_some_and(|folder| same_host(path, folder))
            });
        PluginCommandContext {
            root,
            folder,
            file,
            document: active,
            platform: program_platform(folder),
        }
    }
}

fn same_host(path: &Path, folder: &Path) -> bool {
    match (winc_backend::locate(path), winc_backend::locate(folder)) {
        (Some(file), Some(folder)) => file.target == folder.target,
        (None, None) => winc_editor::wsl::same_system(path, folder),
        _ => false,
    }
}

fn native_path(path: &Path) -> Option<String> {
    if let Some(at) = winc_backend::locate(path) {
        if winc_backend::remote::host(&at.target).is_some_and(|host| host.is_windows()) {
            return winc_backend::host_path::windows_text(&at.path);
        }
        return String::from_utf8(at.path).ok();
    }
    if let Some(at) = winc_editor::wsl::locate_here(path) {
        return Some(at.path);
    }
    path.to_str().map(str::to_owned)
}

pub(super) fn plugin_local_shell(folder: &Path, configured: Option<&str>) -> Option<String> {
    if configured.is_some() || cfg!(windows) || winc_backend::is_remote(folder) {
        return configured.map(str::to_owned);
    }
    std::env::var("SHELL")
        .ok()
        .filter(|name| !name.is_empty())
        .or_else(|| Some("/bin/sh".to_owned()))
}

fn plugin_shell(folder: &Path, shell: Option<&str>) -> ShellKind {
    if let Some(at) = winc_backend::locate(folder) {
        return remote_shell(&at);
    }
    let dir = os_bytes(folder.as_os_str());
    let shell = plugin_local_shell(folder, shell);
    let shell = shell
        .as_deref()
        .filter(|_| default_shell_applies(&dir, cfg!(windows)));
    launch_kind(
        &launch(shell, dir, cfg!(windows), Integration::Off),
        cfg!(windows),
    )
}

fn remote_shell(at: &winc_backend::Location) -> ShellKind {
    if winc_backend::remote::host(&at.target).is_some_and(|host| host.is_windows()) {
        ShellKind::PowerShell
    } else {
        ShellKind::Posix
    }
}

fn quoted(text: &str, kind: ShellKind) -> String {
    match kind {
        ShellKind::PowerShell => format!("'{}'", variables::powershell_single(text)),
        _ => format!("'{}'", text.replace('\'', r"'\''")),
    }
}

pub(super) fn remote_run_launch(
    at: &winc_backend::Location,
    config: &RunConfig,
    terminal: bool,
) -> Launch {
    let host = winc_backend::remote::host(&at.target);
    let settings_shell = remote_shell(at) == ShellKind::PowerShell;
    let dir = host
        .filter(|host| host.is_windows())
        .and_then(|_| winc_backend::host_path::windows_text(&at.path))
        .unwrap_or_else(|| String::from_utf8_lossy(&at.path).into_owned());
    let mut args = terminal_ssh_args(at);
    if !terminal {
        args[0] = "-T".to_owned();
    }
    let line = if settings_shell {
        let kind = ShellKind::PowerShell;
        let mut script = format!(
            "Set-Location -ErrorAction Stop -LiteralPath {}\n",
            quoted(&dir, kind)
        );
        for (key, value) in &config.env {
            script.push_str(&format!(
                "[Environment]::SetEnvironmentVariable({}, {})\n",
                quoted(key, kind),
                quoted(value, kind)
            ));
        }
        script.push_str(&command_line(config, kind));
        script.push_str(
            "\nif ($null -ne $LASTEXITCODE) { exit $LASTEXITCODE }\nif (-not $?) { exit 1 }",
        );
        let script = winc_backend::remote::encode_powershell(&script);
        format!("powershell.exe -NoLogo -EncodedCommand {script}")
    } else {
        let kind = ShellKind::Posix;
        let mut run = format!("cd {} && exec env --", quoted(&dir, kind));
        for (key, value) in &config.env {
            run.push(' ');
            run.push_str(&quoted(&format!("{key}={value}"), kind));
        }
        let command = quoted(&command_line(config, kind), kind);
        let flags = if terminal { "-lic" } else { "-lc" };
        run.push_str(&format!(" \"${{SHELL:-/bin/sh}}\" {flags} {command}"));
        run
    };
    args.push(line);
    Launch {
        program: Some(b"ssh".to_vec()),
        args: args.into_iter().map(String::into_bytes).collect(),
        login: false,
        cwd: Vec::new(),
    }
}
