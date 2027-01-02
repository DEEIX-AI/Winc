//! `winc-web`：浏览器访问远端主机的在线编辑器网关。
//!
//! 子命令：默认 `serve` 启动服务；`passwd` 设置登录密码；`doctor` 检查配置与依赖；
//! `init-config` 写出配置模板；`manifest` 为代理资产目录生成 `manifest.json`。

mod agents;
mod auth;
mod config;
mod error;
mod files;
mod format;
mod git;
mod http;
mod limit;
mod lsp;
mod paths;
mod prefs;
mod preview;
mod protocol;
mod remote;
mod search;
mod state;
mod terminal;
mod themes;
mod util;
mod watch;
mod ws;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use state::AppState;

const USAGE: &str = "\
winc-web — 浏览器访问远端主机的在线编辑器网关

用法:
  winc-web [serve] --config <配置文件> [--listen <IP:端口>] [--base-path <前缀>] [--auth password|none] [--allow-insecure-bind]
  winc-web passwd [--config <配置文件>]
  winc-web doctor [--config <配置文件>]
  winc-web init-config [配置文件路径]
  winc-web manifest <代理资产目录>
  winc-web --version

子命令:
  serve          启动网关（默认），监听地址默认 127.0.0.1:8080
  passwd         从标准输入读取新密码（两行）并写入 config 的 auth.password_hash
  doctor         检查配置、ssh、代理资产与主机定义
  init-config    写出配置模板（默认 ~/.config/winc-web/config.toml）
  manifest       扫描目录中的 winc-server-* 资产并写出 manifest.json

选项:
  --config, -c   配置文件路径（默认 WINC_WEB_CONFIG、/etc/winc-web/config.toml 或 ~/.config/winc-web/config.toml）
  --listen       覆盖配置里的监听地址
  --base-path    覆盖配置里的访问路径前缀（如 /code-server；留空表示根路径）
  --auth         认证方式：password（默认）或 none（仅用于已由反向代理认证、且只监听回环地址时）
  --allow-insecure-bind  允许 --auth none 监听非回环地址（危险，仅测试用）
";

struct ServeArgs {
    config: PathBuf,
    listen: Option<String>,
    base_path: Option<String>,
    auth_none: bool,
    allow_insecure_bind: bool,
}

enum Command {
    Serve(ServeArgs),
    Passwd { config: PathBuf },
    Doctor { config: PathBuf },
    InitConfig { path: PathBuf },
    Manifest { dir: PathBuf },
    Version,
    Help,
}

fn main() -> ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).and_then(|arg| arg.to_str()) == Some("__watch") {
        return watch_helper(&args[2..]);
    }
    match run() {
        Ok(code) => code,
        Err(message) => {
            eprintln!("winc-web: {message}");
            ExitCode::FAILURE
        }
    }
}

/// 隐藏子命令：本机目录监视子进程（供 `watch.rs` 启动，协议同 `winc-server watch`）。
fn watch_helper(args: &[std::ffi::OsString]) -> ExitCode {
    let mut shallow = false;
    let mut root: Option<std::ffi::OsString> = None;
    for arg in args {
        if arg == "--shallow" {
            shallow = true;
        } else if root.is_none() {
            root = Some(arg.clone());
        }
    }
    let Some(root) = root else {
        eprintln!("winc-web __watch: 需要目录参数");
        return ExitCode::FAILURE;
    };
    let root = std::path::PathBuf::from(root);
    let result = if shallow {
        winc_watch::run_shallow(&root)
    } else {
        winc_watch::run(&root)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("winc-web __watch: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, String> {
    match parse_args()? {
        Command::Version => {
            println!("winc-web {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        Command::Help => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Command::InitConfig { path } => cmd_init_config(&path),
        Command::Passwd { config } => cmd_passwd(&config),
        Command::Doctor { config } => cmd_doctor(&config),
        Command::Manifest { dir } => cmd_manifest(&dir),
        Command::Serve(args) => cmd_serve(args),
    }
}

fn parse_args() -> Result<Command, String> {
    let mut args = std::env::args().skip(1);
    let mut config_path: Option<PathBuf> = None;
    let mut listen: Option<String> = None;
    let mut base_path: Option<String> = None;
    let mut auth_none = false;
    let mut allow_insecure_bind = false;
    let mut subcommand: Option<String> = None;
    let mut positional: Vec<String> = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" | "-V" => return Ok(Command::Version),
            "--help" | "-h" => return Ok(Command::Help),
            "--config" | "-c" => {
                let value = args.next().ok_or("--config 需要配置文件路径")?;
                config_path = Some(PathBuf::from(value));
            }
            "--listen" => {
                let value = args.next().ok_or("--listen 需要地址参数")?;
                listen = Some(value);
            }
            "--base-path" => {
                let value = args
                    .next()
                    .ok_or("--base-path 需要前缀参数（如 /code-server）")?;
                base_path = Some(value);
            }
            "--auth" => {
                let value = args.next().ok_or("--auth 需要参数（password 或 none）")?;
                match value.as_str() {
                    "none" => auth_none = true,
                    "password" => auth_none = false,
                    other => return Err(format!("--auth 只支持 password 或 none：{other}")),
                }
            }
            "--allow-insecure-bind" => allow_insecure_bind = true,
            "--init-config" if subcommand.is_none() => subcommand = Some("init-config".to_owned()),
            "serve" | "passwd" | "doctor" | "init-config" | "manifest" if subcommand.is_none() => {
                subcommand = Some(arg);
            }
            other if other.starts_with('-') => return Err(format!("未知选项：{other}")),
            other => positional.push(other.to_owned()),
        }
    }
    let config_or_default = || {
        config_path
            .clone()
            .unwrap_or_else(config::default_config_path)
    };
    match subcommand.as_deref() {
        Some("passwd") => Ok(Command::Passwd {
            config: config_or_default(),
        }),
        Some("doctor") => Ok(Command::Doctor {
            config: config_or_default(),
        }),
        Some("init-config") => {
            let path = positional
                .first()
                .map(PathBuf::from)
                .or_else(|| config_path.clone())
                .unwrap_or_else(config::default_config_path);
            Ok(Command::InitConfig { path })
        }
        Some("manifest") => {
            let dir = positional
                .first()
                .map(PathBuf::from)
                .ok_or("manifest 需要代理资产目录参数")?;
            Ok(Command::Manifest { dir })
        }
        Some("serve") | None => Ok(Command::Serve(ServeArgs {
            config: config_or_default(),
            listen,
            base_path,
            auth_none,
            allow_insecure_bind,
        })),
        Some(other) => Err(format!("未知子命令：{other}")),
    }
}

fn cmd_init_config(path: &Path) -> Result<ExitCode, String> {
    if path.exists() {
        return Err(format!("{} 已存在，不覆盖", path.display()));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("无法创建目录 {}：{error}", parent.display()))?;
    }
    std::fs::write(path, config::CONFIG_TEMPLATE)
        .map_err(|error| format!("无法写入 {}：{error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    println!("已写出配置模板：{}", path.display());
    Ok(ExitCode::SUCCESS)
}

fn read_password_line(prompt: &str) -> Result<String, String> {
    use std::io::Write;
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    let read = std::io::stdin()
        .read_line(&mut line)
        .map_err(|error| format!("读取密码失败：{error}"))?;
    if read == 0 {
        return Err("未从标准输入读到密码".to_owned());
    }
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    Ok(line)
}

fn cmd_passwd(config_path: &Path) -> Result<ExitCode, String> {
    let first = read_password_line("New password: ")?;
    if first.is_empty() {
        return Err("密码不能为空".to_owned());
    }
    let second = read_password_line("Confirm password: ")?;
    if first != second {
        return Err("两次输入的密码不一致".to_owned());
    }
    let hash = auth::hash_password(&first)?;
    config::write_password_hash(config_path, &hash)?;
    // 写回后立刻校验一次，避免写出无法加载的配置。
    config::load(config_path)?;
    println!("已更新 {}", config_path.display());
    Ok(ExitCode::SUCCESS)
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
}

fn cmd_doctor(config_path: &Path) -> Result<ExitCode, String> {
    let mut problems = 0usize;
    let config = match config::load(config_path) {
        Ok(config) => {
            println!("配置 {}: 有效", config_path.display());
            config
        }
        Err(error) => {
            println!("配置 {}: 错误 - {error}", config_path.display());
            println!("问题数: 1");
            return Ok(ExitCode::FAILURE);
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(config_path) {
            let mode = meta.permissions().mode() & 0o777;
            if config.auth.password_hash.is_some() && mode & 0o007 != 0 {
                println!("配置文件权限: {mode:o}（其他用户可读，建议 0600 或 root:服务组 0640）");
            }
        }
    }
    match &config.auth.password_hash {
        Some(_) => println!("登录密码: 已设置（需要登录）"),
        None => println!("登录密码: 未设置（默认免密登录；运行 winc-web passwd 后启用密码登录）"),
    }
    match &config.local {
        local if local.enabled => {
            println!("本机主机: 已启用（id=local，默认根目录 {}）", local.root)
        }
        _ => println!("本机主机: 已禁用"),
    }
    match find_in_path("ssh") {
        Some(path) => println!("ssh: {}", path.display()),
        None => {
            println!("ssh: 未在 PATH 中找到（需要 openssh-client）");
            problems += 1;
        }
    }
    if let Err(error) = config::parse_listen(&config.listen) {
        println!("监听地址: 错误 - {error}");
        problems += 1;
    } else {
        println!("监听地址: {}", config.listen);
    }
    let agents_dir = config::resolve_agents_dir(&config, config_path);
    match agents::load_programs(&agents_dir) {
        Ok(programs) => {
            let systems: Vec<&str> = programs.iter().map(|p| p.system.as_str()).collect();
            println!(
                "代理资产: {} 个（{}）：{}",
                programs.len(),
                agents_dir.display(),
                systems.join(", ")
            );
            let missing = agents::missing_known_systems(&programs);
            if !missing.is_empty() {
                println!("  未提供: {}", missing.join(", "));
            }
        }
        Err(error) => {
            println!("代理资产: {error}");
            problems += 1;
        }
    }
    for host in &config.hosts {
        match config::host_target(host) {
            Ok((target, root)) => println!(
                "主机 {}: target={} root={}",
                host.id,
                target.as_str(),
                String::from_utf8_lossy(&root)
            ),
            Err(error) => {
                println!("主机 {}: {error}", host.id);
                problems += 1;
            }
        }
    }
    println!("问题数: {problems}");
    Ok(if problems == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn cmd_manifest(dir: &Path) -> Result<ExitCode, String> {
    let path = agents::write_manifest(dir)?;
    println!("已写出 {}", path.display());
    Ok(ExitCode::SUCCESS)
}

fn cmd_serve(args: ServeArgs) -> Result<ExitCode, String> {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();

    let mut config = config::load(&args.config)?;
    if let Some(listen) = &args.listen {
        config.listen = listen.clone();
    }
    if let Some(base_path) = &args.base_path {
        config.base_path = base_path.clone();
    }
    config.base_path = config::normalize_base_path(&config.base_path)?;
    config::validate(&config)?;
    let addr = config::parse_listen(&config.listen)?;
    if !config.base_path.is_empty() {
        tracing::info!(base_path = %config.base_path, "serving under base path prefix");
    }

    // 默认免密登录：未设置密码哈希（或显式 --auth none）时不要求登录。
    let auth_none = args.auth_none || config.auth.password_hash.is_none();
    if auth_none {
        if !addr.ip().is_loopback() {
            if !args.allow_insecure_bind {
                return Err(format!(
                    "免密登录只允许监听回环地址（当前 {addr}）；请先运行 winc-web passwd 设置密码，或显式加 --allow-insecure-bind"
                ));
            }
            tracing::warn!(%addr, "免密登录监听在非回环地址，任何能访问该地址的人都可以操作主机文件与终端");
        } else {
            tracing::info!("未设置登录密码：当前为免密登录（仅监听回环地址）");
        }
    }

    let agents_dir = config::resolve_agents_dir(&config, &args.config);
    tracing::info!(agents_dir = %agents_dir.display(), "agents directory");
    let hosts = Arc::new(remote::HostManager::new(&config, agents_dir)?);
    let auth_state = auth::AuthState::new(
        config.auth.password_hash.clone(),
        auth_none,
        config.auth.cookie_secure,
    )
    .with_cookie_path(&config.base_path);
    let ttl = Duration::from_secs(config.limits.version_ttl_secs);
    let versions = files::VersionTable::new(ttl, files::VERSION_TABLE_CAPACITY);
    let searches = Arc::new(limit::Limiter::new(config.limits.max_searches_per_host));
    let terminal_limiter = Arc::new(limit::Limiter::new(config.limits.max_terminals));
    let terminals = terminal::TerminalRegistry::new(Arc::clone(&terminal_limiter));
    let lsp_limiter = Arc::new(limit::Limiter::new(config.limits.max_lsp_per_host));
    let debounce = Duration::from_millis(config.limits.watch_debounce_ms.clamp(50, 2000));
    let watches = Arc::new(watch::WatchManager::new(debounce));
    let prefs_path = prefs::PrefsStore::path_for_config(&args.config);
    let prefs = Arc::new(prefs::PrefsStore::load(Some(prefs_path)));
    let git = Arc::new(git::GitService::default());
    let state = Arc::new(AppState {
        config,
        auth: auth_state,
        hosts,
        versions,
        prefs,
        git,
        searches,
        terminals,
        lsp: lsp_limiter,
        watches,
    });
    let app = http::router(Arc::clone(&state));

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("无法启动 tokio 运行时：{error}"))?;
    let result = runtime.block_on(serve(addr, app));
    tracing::info!("disconnecting remote hosts");
    winc_backend::remote::disconnect_all();
    drop(runtime);
    result.map(|()| ExitCode::SUCCESS)
}

async fn serve(addr: SocketAddr, app: Router) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|error| format!("无法监听 {addr}：{error}"))?;
    tracing::info!(%addr, "winc-web listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|error| format!("服务异常退出：{error}"))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutdown signal received");
}
