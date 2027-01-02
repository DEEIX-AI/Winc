//! 网关配置：TOML 文件的解析、校验与模板。

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use winc_backend::Target;

/// 默认监听地址。
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8080";
/// 默认单文件大小上限（字节，5 MiB）。
pub const DEFAULT_MAX_FILE_BYTES: usize = 5 * 1024 * 1024;
/// 默认目录列表条数上限。
pub const DEFAULT_MAX_LIST_ENTRIES: usize = 2000;
/// 默认版本 token 有效期（秒，12 小时）。
pub const DEFAULT_VERSION_TTL_SECS: u64 = 12 * 60 * 60;
/// 默认搜索匹配数上限（服务端硬上限）。
pub const DEFAULT_MAX_SEARCH_MATCHES: usize = 5000;
/// 默认每台主机并发搜索数上限。
pub const DEFAULT_MAX_SEARCHES_PER_HOST: usize = 2;
/// 默认并发终端数上限。
pub const DEFAULT_MAX_TERMINALS: usize = 8;
/// 默认每台主机并发 LSP 进程数上限。
pub const DEFAULT_MAX_LSP_PER_HOST: usize = 8;
/// 默认目录监视去抖时间（毫秒）。
pub const DEFAULT_WATCH_DEBOUNCE_MS: u64 = 150;
/// 默认快速打开最多收录的文件数。
pub const DEFAULT_MAX_QUICK_OPEN_FILES: usize = 20000;

/// 网关配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// 监听地址，默认 `127.0.0.1:8080`。
    #[serde(default = "default_listen")]
    pub listen: String,
    /// 可选访问路径前缀（如 `"/code-server"`；留空或 `"/"` 表示挂在根路径）。
    #[serde(default)]
    pub base_path: String,
    /// 对外访问的来源（如 `https://ide.example.com`），用于校验 WebSocket 与写请求的 Origin。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_origin: Option<String>,
    /// `winc-server-*` 代理资产所在目录；为空时按 [`resolve_agents_dir`] 的顺序查找。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_dir: Option<String>,
    /// 认证配置。
    #[serde(default)]
    pub auth: AuthConfig,
    /// 请求与资源限制。
    #[serde(default)]
    pub limits: Limits,
    /// 允许访问的远端主机白名单。
    #[serde(default)]
    pub hosts: Vec<HostConfig>,
    /// 内置本机主机（直接访问网关所在服务器的文件系统，类似 code-server）。
    #[serde(default)]
    pub local: LocalConfig,
}

/// 内置本机主机的配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalConfig {
    /// 是否启用内置本机主机（默认启用，id 固定为 `local`）。
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 默认根目录；`~` 或 `~/...` 相对当前用户主目录（默认 `~`）。
    #[serde(default = "default_local_root")]
    pub root: String,
    /// 终端使用的本地 shell（默认 `$SHELL` 或 bash/sh）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// 本机语言服务器白名单：语言 id → 命令。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lsp: BTreeMap<String, LspCommand>,
}

fn default_true() -> bool {
    true
}

fn default_local_root() -> String {
    "~".to_owned()
}

impl Default for LocalConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            root: default_local_root(),
            shell: None,
            lsp: BTreeMap::new(),
        }
    }
}

/// 认证配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthConfig {
    /// Argon2id 密码哈希（PHC 字符串），由 `winc-web passwd` 生成。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_hash: Option<String>,
    /// Session Cookie 是否带 `Secure` 属性（经 HTTPS 反代访问时打开）。
    #[serde(default)]
    pub cookie_secure: bool,
}

/// 请求与资源限制。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// 可编辑文件的最大字节数。
    #[serde(default = "default_max_file_bytes")]
    pub max_file_bytes: usize,
    /// 目录列表最多返回的条目数。
    #[serde(default = "default_max_list_entries")]
    pub max_list_entries: usize,
    /// 版本 token 的有效期（秒）。
    #[serde(default = "default_version_ttl_secs")]
    pub version_ttl_secs: u64,
    /// 单次搜索最多返回的匹配处数（服务端硬上限）。
    #[serde(default = "default_max_search_matches")]
    pub max_search_matches: usize,
    /// 每台主机并发搜索任务上限。
    #[serde(default = "default_max_searches_per_host")]
    pub max_searches_per_host: usize,
    /// 全局并发终端会话上限。
    #[serde(default = "default_max_terminals")]
    pub max_terminals: usize,
    /// 每台主机并发 LSP 进程上限。
    #[serde(default = "default_max_lsp_per_host")]
    pub max_lsp_per_host: usize,
    /// 目录监视去抖时间（毫秒，50–2000 之间取值，超出按边界截断）。
    #[serde(default = "default_watch_debounce_ms")]
    pub watch_debounce_ms: u64,
    /// 快速打开最多收录的文件数。
    #[serde(default = "default_max_quick_open_files")]
    pub max_quick_open_files: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_list_entries: DEFAULT_MAX_LIST_ENTRIES,
            version_ttl_secs: DEFAULT_VERSION_TTL_SECS,
            max_search_matches: DEFAULT_MAX_SEARCH_MATCHES,
            max_searches_per_host: DEFAULT_MAX_SEARCHES_PER_HOST,
            max_terminals: DEFAULT_MAX_TERMINALS,
            max_lsp_per_host: DEFAULT_MAX_LSP_PER_HOST,
            watch_debounce_ms: DEFAULT_WATCH_DEBOUNCE_MS,
            max_quick_open_files: DEFAULT_MAX_QUICK_OPEN_FILES,
        }
    }
}

impl Limits {
    /// HTTP 请求体上限：按 JSON 转义最坏倍数（6×）取，且至少 32 MiB。
    pub fn max_body_bytes(&self) -> usize {
        self.max_file_bytes.saturating_mul(6).max(32 * 1024 * 1024)
    }
}

/// 一台允许访问的远端主机。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostConfig {
    /// 主机标识，用于 API 与界面。
    pub id: String,
    /// 显示名称，未设置时用 id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// SSH 目标（`user@host`、`user@host:port` 或 `~/.ssh/config` 中的别名）。
    pub target: String,
    /// 远端根目录（wire 写法，如 `/srv/app` 或 `/C:/work`）。
    pub root: String,
    /// `winc-server` 在远端的安装目录；空表示 `~/.winc-server`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_dir: Option<String>,
    /// 是否经 SSH 协商逐帧压缩。
    #[serde(default)]
    pub compression: bool,
    /// 为这台主机登记的 `ssh -i` 私钥路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    /// 启动远端命令与终端时附加的环境变量。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// 是否启用目录监视（阶段 2；未设置时启用）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<bool>,
    /// 终端使用的 shell 路径（远端绝对路径或 PATH 中的程序名；未设置时用用户登录 shell）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// 允许启动的语言服务器白名单：语言 id → 命令。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lsp: BTreeMap<String, LspCommand>,
    /// 连上主机后自动建立的端口转发。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forward_ports: Vec<ForwardPortConfig>,
}

/// 一台主机上一个语言的 LSP 启动命令（白名单，不能由浏览器指定）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LspCommand {
    /// 远端主机上的程序（绝对路径或在 PATH 中查找）。
    pub program: String,
    /// 参数。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// 附加环境变量。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

/// 一条端口转发配置（远端 `host:port` → 网关本机回环端口）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForwardPortConfig {
    /// 远端一侧的主机：回环地址，或远端主机能连到的其他主机；默认 `localhost`。
    #[serde(default = "default_forward_host")]
    pub host: String,
    /// 远端端口。
    pub port: u16,
    /// 本机端口；未设置时与远端相同，被占用时另选。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<u16>,
}

fn default_forward_host() -> String {
    "localhost".to_owned()
}

impl HostConfig {
    /// 显示名称。
    pub fn display_label(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.id)
    }
}

fn default_listen() -> String {
    DEFAULT_LISTEN.to_owned()
}

fn default_max_file_bytes() -> usize {
    DEFAULT_MAX_FILE_BYTES
}

fn default_max_list_entries() -> usize {
    DEFAULT_MAX_LIST_ENTRIES
}

fn default_version_ttl_secs() -> u64 {
    DEFAULT_VERSION_TTL_SECS
}

fn default_max_search_matches() -> usize {
    DEFAULT_MAX_SEARCH_MATCHES
}

fn default_max_searches_per_host() -> usize {
    DEFAULT_MAX_SEARCHES_PER_HOST
}

fn default_max_terminals() -> usize {
    DEFAULT_MAX_TERMINALS
}

fn default_max_lsp_per_host() -> usize {
    DEFAULT_MAX_LSP_PER_HOST
}

fn default_watch_debounce_ms() -> u64 {
    DEFAULT_WATCH_DEBOUNCE_MS
}

fn default_max_quick_open_files() -> usize {
    DEFAULT_MAX_QUICK_OPEN_FILES
}

/// 配置模板（`winc-web init-config` 写出）。
pub const CONFIG_TEMPLATE: &str = r#"# winc-web 配置文件
# 默认免密登录（仅监听 127.0.0.1）；运行 `winc-web passwd --config <本文件>` 设置密码后需要登录。

listen = "127.0.0.1:8080"
# 可选访问路径前缀（类似 code-server 反代前缀，如 "/code-server"；留空表示根路径 "/"）：
# base_path = "/code-server"
# 经反向代理对外提供服务时设置，写请求与 WebSocket 会校验 Origin：
# public_origin = "https://ide.example.com"
# winc-server-* 代理资产目录，默认 /usr/lib/winc-web/agents 或可执行文件旁的 agents/
# agents_dir = "/usr/lib/winc-web/agents"

[auth]
# password_hash = "$argon2id$..."   # 由 winc-web passwd 生成
cookie_secure = false

[limits]
max_file_bytes = 5242880          # 5 MiB
max_list_entries = 2000
version_ttl_secs = 43200          # 12 小时
max_search_matches = 5000
max_searches_per_host = 2
max_terminals = 8
max_lsp_per_host = 8
watch_debounce_ms = 150
max_quick_open_files = 20000

# 内置本机主机（直接编辑网关所在服务器的文件系统；默认启用，免密登录时可直接通过 URL 路径打开目录）
# [local]
# enabled = true
# root = "~"                      # 默认根目录；~ 表示用户主目录
# shell = "/bin/bash"             # 可选，终端使用的本地 shell
# [local.lsp.python]
# program = "pyright-langserver"
# args = ["--stdio"]

# 远端主机白名单（v1 只支持 SSH 目标）
# [[hosts]]
# id = "devbox"
# label = "开发机"
# target = "dev@example.com"      # user@host、user@host:port 或 ~/.ssh/config 别名
# root = "/srv/app"               # 远端根目录（wire 写法，如 /srv/app 或 /C:/work）
# server_dir = "~/.winc-server"   # 可选，空表示 ~/.winc-server
# compression = false
# identity_file = "~/.ssh/id_ed25519"  # 可选
# watch = true                    # 可选，是否启用目录监视
# shell = "/bin/bash"             # 可选，终端使用的 shell（默认用户登录 shell）
# [hosts.env]
# TERM = "xterm-256color"
# 语言服务器白名单（阶段 3；语言 id → 命令）：
# [hosts.lsp.python]
# program = "pyright-langserver"
# args = ["--stdio"]
# [hosts.lsp.python.env]
# PYTHONPATH = "/srv/app"
# 端口转发（阶段 3）：
# [[hosts.forward_ports]]
# host = "localhost"              # 远端一侧主机，默认 localhost
# port = 3000
# local = 3000                    # 可选，本机端口；默认与远端相同
"#;

/// 从字符串解析配置。
///
/// # Errors
///
/// TOML 语法或字段类型错误时返回说明。
pub fn parse(text: &str) -> Result<Config, String> {
    toml::from_str::<Config>(text).map_err(|error| format!("配置解析失败：{error}"))
}

/// 读取并校验配置文件。
///
/// # Errors
///
/// 读取失败、解析失败或校验不通过时返回说明。
pub fn load(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("无法读取配置文件 {}：{error}", path.display()))?;
    let config = parse(&text)?;
    validate(&config)?;
    Ok(config)
}

/// 校验配置内容。
///
/// # Errors
///
/// 监听地址无效、主机配置非法、目标不是 SSH 或根目录不是绝对路径时返回说明。
pub fn validate(config: &Config) -> Result<(), String> {
    parse_listen(&config.listen)?;
    normalize_base_path(&config.base_path)?;
    if let Some(hash) = &config.auth.password_hash {
        argon2::PasswordHash::new(hash)
            .map_err(|error| format!("auth.password_hash 不是有效的 Argon2 PHC 字符串：{error}"))?;
    }
    if config.limits.max_file_bytes == 0 {
        return Err("limits.max_file_bytes 必须大于 0".to_owned());
    }
    if config.limits.max_file_bytes > 64 * 1024 * 1024 {
        return Err("limits.max_file_bytes 不能超过 64 MiB".to_owned());
    }
    if config.limits.max_list_entries == 0 {
        return Err("limits.max_list_entries 必须大于 0".to_owned());
    }
    if config.limits.version_ttl_secs == 0 {
        return Err("limits.version_ttl_secs 必须大于 0".to_owned());
    }
    if config.limits.max_search_matches == 0 || config.limits.max_search_matches > 1_000_000 {
        return Err("limits.max_search_matches 必须在 1 到 1000000 之间".to_owned());
    }
    if config.limits.max_searches_per_host == 0 {
        return Err("limits.max_searches_per_host 必须大于 0".to_owned());
    }
    if config.limits.max_terminals == 0 {
        return Err("limits.max_terminals 必须大于 0".to_owned());
    }
    if config.limits.max_lsp_per_host == 0 {
        return Err("limits.max_lsp_per_host 必须大于 0".to_owned());
    }
    if config.limits.max_quick_open_files == 0 {
        return Err("limits.max_quick_open_files 必须大于 0".to_owned());
    }
    validate_local(&config.local)?;
    let mut seen = std::collections::HashSet::new();
    for host in &config.hosts {
        if config.local.enabled && host.id == "local" {
            return Err(
                "主机 id「local」是内置本机主机的保留 id（可在 [local] 中设置 enabled = false）"
                    .to_owned(),
            );
        }
        validate_host(host)?;
        if !seen.insert(host.id.as_str()) {
            return Err(format!("主机 id 重复：{}", host.id));
        }
    }
    Ok(())
}

fn validate_local(local: &LocalConfig) -> Result<(), String> {
    if local.root.trim().is_empty() || local.root.contains('\0') {
        return Err("local.root 无效".to_owned());
    }
    if let Some(shell) = &local.shell
        && (shell.trim().is_empty() || shell.contains('\0'))
    {
        return Err("local.shell 无效".to_owned());
    }
    validate_lsp_map(&local.lsp, "local")?;
    Ok(())
}

fn validate_lsp_map(lsp: &BTreeMap<String, LspCommand>, owner: &str) -> Result<(), String> {
    for (language, command) in lsp {
        if language.is_empty()
            || !language
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '+')
        {
            return Err(format!("{owner} 的语言 id「{language}」无效"));
        }
        if command.program.trim().is_empty() || command.program.contains('\0') {
            return Err(format!("{owner} 的 lsp.{language}.program 无效"));
        }
        if command.args.iter().any(|arg| arg.contains('\0')) {
            return Err(format!("{owner} 的 lsp.{language}.args 含 NUL"));
        }
        for (name, value) in &command.env {
            if name.is_empty() || name.contains('=') || name.contains('\0') {
                return Err(format!(
                    "{owner} 的 lsp.{language} 环境变量名「{name}」无效"
                ));
            }
            if value.contains('\0') {
                return Err(format!(
                    "{owner} 的 lsp.{language} 环境变量「{name}」的值含 NUL"
                ));
            }
        }
    }
    Ok(())
}

/// 把 `~`/`~/...` 展开为当前用户主目录；其他写法原样返回。
pub fn expand_home(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed == "~" {
        return std::env::var("HOME").unwrap_or_else(|_| "/".to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        return format!("{}/{}", home.trim_end_matches('/'), rest);
    }
    trimmed.to_owned()
}

fn validate_host(host: &HostConfig) -> Result<(), String> {
    if host.id.is_empty()
        || !host
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "主机 id「{}」无效：只能包含字母、数字、- 和 _",
            host.id
        ));
    }
    let target = Target::new(&host.target)
        .ok_or_else(|| format!("主机 {} 的 target「{}」无效", host.id, host.target))?;
    if !target.is_ssh() {
        return Err(format!(
            "主机 {} 的目标「{}」不是 SSH 目标（v1 只支持 SSH）",
            host.id, host.target
        ));
    }
    let root = host.root.trim();
    if !root.starts_with('/') || root.contains('\0') {
        return Err(format!(
            "主机 {} 的 root「{}」必须是远端绝对路径（以 / 开头，如 /srv/app）",
            host.id, host.root
        ));
    }
    if let Some(dir) = &host.server_dir
        && dir.contains('\0')
    {
        return Err(format!("主机 {} 的 server_dir 含 NUL", host.id));
    }
    if let Some(identity) = &host.identity_file
        && (identity.is_empty() || identity.contains('\0'))
    {
        return Err(format!("主机 {} 的 identity_file 无效", host.id));
    }
    for (name, value) in &host.env {
        if name.is_empty() || name.contains('=') || name.contains('\0') {
            return Err(format!("主机 {} 的环境变量名「{name}」无效", host.id));
        }
        if value.contains('\0') {
            return Err(format!("主机 {} 的环境变量「{name}」的值含 NUL", host.id));
        }
    }
    if let Some(shell) = &host.shell
        && (shell.trim().is_empty() || shell.contains('\0'))
    {
        return Err(format!("主机 {} 的 shell 无效", host.id));
    }
    validate_lsp_map(&host.lsp, &format!("主机 {}", host.id))?;
    for forward in &host.forward_ports {
        if forward.port == 0 {
            return Err(format!("主机 {} 的端口转发端口必须大于 0", host.id));
        }
        if forward.local == Some(0) {
            return Err(format!("主机 {} 的端口转发本机端口必须大于 0", host.id));
        }
        if forward.host.trim().is_empty()
            || forward
                .host
                .contains(|c: char| c.is_whitespace() || matches!(c, '/' | '@' | '\0'))
        {
            return Err(format!(
                "主机 {} 的端口转发主机「{}」无效",
                host.id, forward.host
            ));
        }
    }
    Ok(())
}

/// 规范化访问路径前缀：`""` 或 `"/"` 返回空串，其他返回以 `/` 开头、不以 `/` 结尾的前缀（如 `"/code-server"`）。
///
/// # Errors
///
/// 不以 `/` 开头、含非法字符、`//` 或 `..` 路径段时返回说明。
pub fn normalize_base_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return Ok(String::new());
    }
    if !trimmed.starts_with('/') {
        return Err(format!(
            "base_path「{raw}」必须以 / 开头（例如 /code-server）"
        ));
    }
    let clean = trimmed.trim_end_matches('/');
    if clean.is_empty() {
        return Ok(String::new());
    }
    if clean.contains("//") {
        return Err(format!("base_path「{raw}」不能包含连续的 //"));
    }
    if !clean
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'~'))
    {
        return Err(format!(
            "base_path「{raw}」只能包含字母、数字、-、_、.、~ 和 /"
        ));
    }
    if clean
        .split('/')
        .skip(1)
        .any(|seg| seg == ".." || seg == ".")
    {
        return Err(format!("base_path「{raw}」不能包含 . 或 .. 路径段"));
    }
    Ok(clean.to_owned())
}

/// 解析监听地址。
///
/// # Errors
///
/// 不是 `IP:端口` 形式时返回说明。
pub fn parse_listen(text: &str) -> Result<SocketAddr, String> {
    text.parse::<SocketAddr>()
        .map_err(|error| format!("listen「{text}」不是有效的监听地址：{error}"))
}

/// 解析后的主机目标与规范化后的根目录 wire 字节。
pub fn host_target(host: &HostConfig) -> Result<(Target, Vec<u8>), String> {
    let target =
        Target::new(&host.target).ok_or_else(|| format!("主机 {} 的 target 无效", host.id))?;
    let root = normalize_root_wire(&host.root)?;
    Ok((target, root))
}

/// 规范化根目录的 wire 写法：去掉首尾空白与末尾多余的 `/`（根 `/` 保留）。
pub fn normalize_root_wire(root: &str) -> Result<Vec<u8>, String> {
    let trimmed = root.trim();
    if !trimmed.starts_with('/') || trimmed.contains('\0') {
        return Err(format!("根目录「{root}」不是远端绝对路径"));
    }
    let mut text = trimmed.to_owned();
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    Ok(text.into_bytes())
}

/// 默认配置文件路径：`WINC_WEB_CONFIG` → `/etc/winc-web/config.toml`（存在时）→
/// `~/.config/winc-web/config.toml`。
pub fn default_config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("WINC_WEB_CONFIG") {
        return PathBuf::from(path);
    }
    let system = PathBuf::from("/etc/winc-web/config.toml");
    if system.exists() {
        return system;
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config/winc-web/config.toml")
}

/// 确定代理资产目录：配置的 `agents_dir` → `WINC_WEB_AGENTS_DIR` → 可执行文件旁的 `agents/` →
/// `/usr/lib/winc-web/agents` → 开发树中的 `crates/winc-web/assets/agents`。
pub fn resolve_agents_dir(config: &Config, config_path: &Path) -> PathBuf {
    if let Some(dir) = &config.agents_dir {
        let path = PathBuf::from(dir);
        if path.is_absolute() {
            return path;
        }
        if let Some(parent) = config_path.parent() {
            return parent.join(path);
        }
        return path;
    }
    if let Some(dir) = std::env::var_os("WINC_WEB_AGENTS_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("agents"));
        candidates.push(dir.join("../lib/winc-web/agents"));
        // 开发树：target/<profile>/winc-web → 仓库根/crates/winc-web/assets/agents
        if let Some(repo) = dir.parent().and_then(|p| p.parent()) {
            candidates.push(repo.join("crates/winc-web/assets/agents"));
        }
    }
    candidates.push(PathBuf::from("/usr/lib/winc-web/agents"));
    for candidate in &candidates {
        if candidate.is_dir() {
            return candidate.clone();
        }
    }
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("/usr/lib/winc-web/agents"))
}

/// 将 `auth.password_hash` 写入配置文件（不存在时按模板创建）。
///
/// # Errors
///
/// 读写或解析 TOML 失败时返回说明。
pub fn write_password_hash(path: &Path, hash: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("无法创建目录 {}：{error}", parent.display()))?;
    }
    let existed = path.exists();
    let text = if existed {
        std::fs::read_to_string(path)
            .map_err(|error| format!("无法读取 {}：{error}", path.display()))?
    } else {
        CONFIG_TEMPLATE.to_owned()
    };
    let mut table: toml::Table =
        toml::from_str(&text).map_err(|error| format!("配置文件解析失败：{error}"))?;
    let auth = table
        .entry("auth".to_owned())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    let auth_table = auth
        .as_table_mut()
        .ok_or_else(|| "配置中的 auth 不是表".to_owned())?;
    auth_table.insert(
        "password_hash".to_owned(),
        toml::Value::String(hash.to_owned()),
    );
    let output =
        toml::to_string_pretty(&table).map_err(|error| format!("配置序列化失败：{error}"))?;
    std::fs::write(path, output)
        .map_err(|error| format!("无法写入 {}：{error}", path.display()))?;
    if !existed {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses_and_validates() {
        let config = parse(CONFIG_TEMPLATE).unwrap();
        validate(&config).unwrap();
        assert_eq!(config.listen, DEFAULT_LISTEN);
        assert!(config.hosts.is_empty());
        assert_eq!(config.limits.max_file_bytes, DEFAULT_MAX_FILE_BYTES);
    }

    #[test]
    fn host_must_be_ssh_and_abs_root() {
        let text = r#"
[[hosts]]
id = "devbox"
target = "dev@example.com"
root = "/srv/app"
"#;
        let config = parse(text).unwrap();
        validate(&config).unwrap();
        let (_, root) = host_target(&config.hosts[0]).unwrap();
        assert_eq!(root, b"/srv/app");

        let bad_root = r#"
[[hosts]]
id = "devbox"
target = "dev@example.com"
root = "relative/path"
"#;
        let config = parse(bad_root).unwrap();
        assert!(validate(&config).is_err());

        let duplicate = r#"
[[hosts]]
id = "a"
target = "dev@example.com"
root = "/a"
[[hosts]]
id = "a"
target = "dev@example.com"
root = "/b"
"#;
        let config = parse(duplicate).unwrap();
        assert!(validate(&config).is_err());
    }

    #[test]
    fn base_path_normalization_and_validation() {
        assert_eq!(normalize_base_path("").unwrap(), "");
        assert_eq!(normalize_base_path("  /  ").unwrap(), "");
        assert_eq!(normalize_base_path("/code-server").unwrap(), "/code-server");
        assert_eq!(
            normalize_base_path("/code-server/").unwrap(),
            "/code-server"
        );
        assert_eq!(normalize_base_path("/ide/winc-1/").unwrap(), "/ide/winc-1");
        assert!(normalize_base_path("code-server").is_err());
        assert!(normalize_base_path("/a//b").is_err());
        assert!(normalize_base_path("/a/../b").is_err());
        assert!(normalize_base_path("/a?b").is_err());
        assert!(normalize_base_path("/a\"b").is_err());
    }

    #[test]
    fn body_limit_covers_json_escape_worst_case() {
        let limits = Limits::default();
        assert!(limits.max_body_bytes() >= limits.max_file_bytes * 6);
    }

    #[test]
    fn watch_shell_lsp_and_forward_ports_parse() {
        let text = r#"
[[hosts]]
id = "devbox"
target = "dev@example.com"
root = "/srv/app"
watch = false
shell = "/bin/bash"
[hosts.lsp.python]
program = "pyright-langserver"
args = ["--stdio"]
[hosts.lsp.python.env]
PYTHONPATH = "/srv/app"
[[hosts.forward_ports]]
port = 3000
local = 13000
"#;
        let config = parse(text).unwrap();
        validate(&config).unwrap();
        let host = &config.hosts[0];
        assert_eq!(host.watch, Some(false));
        assert_eq!(host.shell.as_deref(), Some("/bin/bash"));
        assert_eq!(host.lsp["python"].program, "pyright-langserver");
        assert_eq!(host.lsp["python"].args, ["--stdio"]);
        assert_eq!(host.forward_ports[0].host, "localhost");
        assert_eq!(host.forward_ports[0].port, 3000);
        assert_eq!(host.forward_ports[0].local, Some(13000));

        let bad = r#"
[[hosts]]
id = "devbox"
target = "dev@example.com"
root = "/srv/app"
[hosts.lsp.python]
program = ""
"#;
        let config = parse(bad).unwrap();
        assert!(validate(&config).is_err());
    }

    #[test]
    fn local_host_config_defaults_and_validation() {
        let config = parse(CONFIG_TEMPLATE).unwrap();
        validate(&config).unwrap();
        assert!(config.local.enabled);
        assert_eq!(config.local.root, "~");

        let reserved = r#"
[[hosts]]
id = "local"
target = "dev@example.com"
root = "/srv/app"
"#;
        let config = parse(reserved).unwrap();
        assert!(validate(&config).is_err());

        let bad_lsp = r#"
[local.lsp.python]
program = ""
"#;
        let config = parse(bad_lsp).unwrap();
        assert!(validate(&config).is_err());
    }

    #[test]
    fn normalize_root_strips_trailing_slashes() {
        assert_eq!(normalize_root_wire("/srv/app/").unwrap(), b"/srv/app");
        assert_eq!(normalize_root_wire("/").unwrap(), b"/");
        assert!(normalize_root_wire("srv").is_err());
    }
}
