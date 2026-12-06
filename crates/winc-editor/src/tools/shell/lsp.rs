//! 语言服务器的命令：解析配置的命令或按语言选取内置服务器，以及设置页检查命令能否运行。
//!
//! 启动服务器（[`Shell::lsp_command`]）与设置页的检查（[`Shell::check_lsp`]）共用同一次解析，
//! 设置页显示的服务器即为启动时使用的服务器。

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use winc_i18n::t;
use winc_lsp::Server;

mod place;

pub use place::{LspPlace, lsp_local_path, lsp_native_path, lsp_path, lsp_uri};

use super::process::{self, Cancel};
use super::{Shell, is_executable, names_a_path};

/// 查询版本的最长等待时间（10 秒）。
///
/// 经 xcrun 转发的程序首次运行要先定位工具链，Node、Python 实现的服务器要先加载解释器和依赖，
/// 都比普通命令行工具慢。取值留出冷启动的余量，避免把启动慢误判为无法运行；超时后按无法运行处理。
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// 设置页中一条语言服务器命令的检查结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspCheck {
    /// 解析出的可执行文件；命令无效或找不到程序时为原因，按当前界面语言写出。
    pub program: Result<PathBuf, String>,
    /// 命令对应的内置服务器：未配置命令时为按顺序选中的服务器，配置的命令与某个内置服务器的
    /// [`Server::command_line`] 相同时为该服务器，其余为 `None`。
    pub server: Option<&'static Server>,
    /// 查询版本的结果。
    pub version: VersionCheck,
}

/// 运行内置服务器的版本参数（[`Server::version`]）的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionCheck {
    /// 未运行：自定义命令、服务器没有版本参数，或找不到程序。
    Skipped,
    /// 以状态 0 退出；附输出中的第一个非空行。
    Passed(Option<String>),
    /// 以非零状态退出、超时或无法启动；附错误输出中的第一个非空行，或失败的原因。
    Failed(String),
}

/// 解析出的服务器命令。
struct Resolved {
    /// 可执行文件。
    program: PathBuf,
    /// 启动参数。
    args: Vec<String>,
    /// 对应的内置服务器，含义同 [`LspCheck::server`]。
    server: Option<&'static Server>,
}

/// 检查配置的服务器命令能否解析，不访问磁盘，可以在界面线程上调用。
///
/// # Errors
///
/// 命令无法拆分、为空，或以相对路径指定程序时返回原因，按当前界面语言写出。
pub fn validate_lsp_command(configured: &str) -> Result<(), String> {
    split_command(configured)
        .map(drop)
        .map_err(|error| error.to_string())
}

/// 将配置的命令拆分为程序名和参数，并拒绝相对路径：相对路径会解析到各个项目自带的程序。
fn split_command(configured: &str) -> std::io::Result<(String, Vec<String>)> {
    split_for_host(configured, None)
}

fn split_for_host(
    configured: &str,
    remote_windows: Option<bool>,
) -> std::io::Result<(String, Vec<String>)> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let args =
        crate::tools::format::command::split(configured, home.as_deref()).map_err(|error| {
            Error::new(
                ErrorKind::InvalidInput,
                t!("lsp-command-invalid", error = error.as_str()),
            )
        })?;
    let mut args = args.into_iter();
    let name = (args.next())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, t!("lsp-command-empty")))?;
    let windows = remote_windows.unwrap_or(cfg!(windows));
    let absolute = match remote_windows {
        Some(true) => {
            winc_backend::host_path::from_windows_text(&name).is_some() || name.starts_with('/')
        }
        Some(false) => name.starts_with('/'),
        None => Path::new(&name).is_absolute(),
    };
    if names_a_path(&name, windows) && !absolute {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            t!("lsp-command-relative"),
        ));
    }
    Ok((name, args.collect()))
}

impl Shell {
    /// 在后台准备语言服务器的命令，使用格式化工具的命令语法和登录环境。
    ///
    /// 未指定命令时，按语言的内置顺序在 `PATH` 中查找参与自动选择的服务器。指定的命令须是绝对
    /// 路径或 `PATH` 中的程序名：相对路径会解析到各个项目自带的可执行文件。
    ///
    /// # Errors
    ///
    /// 根目录无效、命令无法解析或找不到程序时返回错误，错误说明按当前界面语言写出。
    pub fn lsp_command(
        &self,
        language: &str,
        root: &Path,
        configured: Option<&str>,
    ) -> std::io::Result<Command> {
        if !root.is_absolute() || winc_backend::is_remote(root) {
            return Err(Error::new(ErrorKind::InvalidInput, t!("lsp-unavailable")));
        }
        let resolved = self.resolve_lsp(language, configured, false)?;
        let mut command = self.command(&resolved.program);
        command.args(resolved.args);
        Ok(command)
    }

    /// 检查 `language` 的服务器命令能否运行：解析方式与 [`Shell::lsp_command`] 相同，内置服务器
    /// 另外运行其版本参数，配置的其他命令只检查程序是否存在。
    ///
    /// 版本查询在临时目录中运行，不读取项目中的工具链设置，最多等待 10 秒（`VERSION_TIMEOUT`），
    /// 超时后终止整个进程组。会访问磁盘并等待进程结束，应在后台线程调用。
    pub fn check_lsp(&self, language: &str, configured: Option<&str>) -> LspCheck {
        let resolved = match self.resolve_lsp(language, configured, false) {
            Ok(resolved) => resolved,
            Err(error) => {
                let server =
                    configured.and_then(|command| winc_lsp::server_with_command(language, command));
                // 设置页的说明行已写出配置的命令，找不到程序时不在提醒中再写一遍。
                let reason = match (error.kind(), configured) {
                    (ErrorKind::NotFound, Some(_)) => t!("lsp-command-missing").to_owned(),
                    _ => error.to_string(),
                };
                return LspCheck {
                    program: Err(reason),
                    server,
                    version: VersionCheck::Skipped,
                };
            }
        };
        let version = match resolved.server.and_then(|server| server.version) {
            Some(args) => self.query_version(&resolved.program, args),
            None => VersionCheck::Skipped,
        };
        LspCheck {
            program: Ok(resolved.program),
            server: resolved.server,
            version,
        }
    }

    /// 解析 `language` 的服务器命令：`configured` 为配置的命令，`None` 时按内置顺序查找参与自动
    /// 选择的服务器。
    ///
    /// 会在 `PATH` 中查找程序，应在后台线程调用。
    fn resolve_lsp(
        &self,
        language: &str,
        configured: Option<&str>,
        plugin: bool,
    ) -> std::io::Result<Resolved> {
        let Some(configured) = configured else {
            return (winc_lsp::auto_servers(language))
                .find_map(|server| {
                    let program = self.find(server.name)?;
                    let args = server.args.iter().map(|&arg| arg.to_owned()).collect();
                    Some(Resolved {
                        program,
                        args,
                        server: Some(server),
                    })
                })
                .ok_or_else(|| Error::new(ErrorKind::NotFound, t!("lsp-missing")));
        };
        let (mut name, args) = split_command(configured)?;
        if plugin && cfg!(windows) {
            name = winc_config::plugin::windows_program(&name).into_owned();
        }
        let path = Path::new(&name);
        let program = if names_a_path(&name, cfg!(windows)) {
            (!winc_backend::is_remote(path) && is_executable(path)).then(|| path.to_owned())
        } else if plugin && cfg!(windows) {
            self.find_exact(&name)
        } else {
            self.find(&name)
        };
        let program = program.ok_or_else(|| {
            Error::new(
                ErrorKind::NotFound,
                t!("lsp-command-not-found", command = name.as_str()),
            )
        })?;
        Ok(Resolved {
            program,
            args,
            server: winc_lsp::server_with_command(language, configured),
        })
    }

    /// 以 `args` 运行 `program` 查询版本，按退出状态判断能否运行。
    fn query_version(&self, program: &Path, args: &[&str]) -> VersionCheck {
        let mut command = self.command(program);
        command
            .args(args)
            .current_dir(std::env::temp_dir())
            .stderr(Stdio::piped());
        let output = match process::run(
            &mut command,
            Vec::new(),
            VERSION_TIMEOUT,
            &Cancel::default(),
        ) {
            Ok(output) => output,
            Err(error) => return VersionCheck::Failed(error.to_string()),
        };
        let line = |bytes: &[u8]| {
            let text = String::from_utf8_lossy(bytes);
            let line = text.lines().map(str::trim).find(|line| !line.is_empty());
            line.map(str::to_owned)
        };
        if output.status.success() {
            return VersionCheck::Passed(line(&output.stdout).or_else(|| line(&output.stderr)));
        }
        let name = program.file_name().unwrap_or(program.as_os_str());
        let name = name.to_string_lossy();
        let reason =
            (line(&output.stderr).or_else(|| line(&output.stdout))).unwrap_or_else(|| match output
                .status
                .code()
            {
                Some(code) => t!("format-tool-error", tool = name.as_ref(), code = code),
                None => t!("format-tool-exited", tool = name.as_ref()),
            });
        VersionCheck::Failed(reason)
    }
}
