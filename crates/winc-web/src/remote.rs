//! 主机连接管理：单飞连接、部署 `winc-server`、登记连接、解析根目录与状态广播数据。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use tokio::sync::broadcast;
use winc_backend::Target;
use winc_backend::remote::{self, Abort, ConnectError, Connection, Deploy, Session, Ssh};

use crate::agents;
use crate::config::{Config, HostConfig, LspCommand};
use crate::error::ApiError;
use crate::paths::{self, ResolveKind};
use crate::protocol::{ForwardInfo, HostInfo};

/// 广播给 `/ws` 订阅者的主机状态事件。
#[derive(Debug, Clone)]
pub struct HostStateEvent {
    /// 主机 id。
    pub host: String,
    /// 状态字符串。
    pub state: String,
    /// 是否停滞。
    pub stalled: bool,
}

/// 主机连接状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostState {
    /// 未连接。
    Disconnected,
    /// 正在连接（含部署代理、解析根目录）。
    Connecting,
    /// 已连接且根目录已解析。
    Connected,
    /// 最近一次连接失败。
    Error,
}

impl HostState {
    /// 协议中的状态字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Error => "error",
        }
    }
}

/// 连接成功后解析得到的根目录信息。
#[derive(Debug, Clone)]
pub struct RootInfo {
    /// 远端根目录的真实路径（wire 字节）。
    pub root_real: Vec<u8>,
    /// 真实根目录对应的虚拟路径。
    pub root_real_virtual: PathBuf,
}

struct HostRuntime {
    state: HostState,
    stalled: bool,
    error: Option<String>,
    root: Option<RootInfo>,
    forwards: Vec<ForwardInfo>,
    generation: u64,
}

impl Default for HostRuntime {
    fn default() -> Self {
        Self {
            state: HostState::Disconnected,
            stalled: false,
            error: None,
            root: None,
            forwards: Vec::new(),
            generation: 0,
        }
    }
}

struct HostEntry {
    config: HostConfig,
    /// SSH 目标；内置本机主机为 `None`。
    target: Option<Target>,
    /// 配置里的根目录（规范化后的 wire 字节），连接后由 `resolve` 得到真实路径。
    root_arg: Vec<u8>,
    runtime: Arc<Mutex<HostRuntime>>,
    connecting: AtomicBool,
}

/// 已连接主机的信息，供文件操作使用。
#[derive(Debug, Clone)]
pub struct ConnectionInfo {
    /// SSH 目标；内置本机主机为 `None`。
    pub target: Option<Target>,
    /// 根目录真实路径（wire 字节）。
    pub root_real: Vec<u8>,
    /// 真实根目录对应的本地路径或虚拟路径。
    pub root_real_virtual: PathBuf,
}

impl ConnectionInfo {
    /// 是否内置本机主机。
    pub fn is_local(&self) -> bool {
        self.target.is_none()
    }

    /// wire 路径 → 本机路径（本机主机）或虚拟路径（远端主机）。
    pub fn path_for_wire(&self, wire: &[u8]) -> PathBuf {
        match &self.target {
            Some(target) => winc_backend::virtual_path(target, wire),
            None => paths::wire_to_local(wire),
        }
    }

    /// 取得受理时的远端连接；本机主机没有连接，返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 远端主机未连接或连接已断开时返回 503 `notConnected`。
    pub fn capture_session(&self) -> Result<Option<Session>, ApiError> {
        match &self.target {
            Some(target) => Session::capture(target)
                .map(Some)
                .ok_or_else(|| ApiError::not_connected("远端连接已断开")),
            None => Ok(None),
        }
    }
}

/// 主机白名单与连接状态机。
pub struct HostManager {
    entries: Vec<HostEntry>,
    index: HashMap<String, usize>,
    agents_dir: PathBuf,
    events: broadcast::Sender<HostStateEvent>,
}

impl HostManager {
    /// 根据配置创建主机管理器（不建立连接）。
    ///
    /// # Errors
    ///
    /// 主机目标或根目录无效时返回说明。
    pub fn new(config: &Config, agents_dir: PathBuf) -> Result<Self, String> {
        let mut entries = Vec::with_capacity(config.hosts.len() + 1);
        let mut index = HashMap::new();
        for host in &config.hosts {
            let (target, root_arg) = crate::config::host_target(host)?;
            index.insert(host.id.clone(), entries.len());
            entries.push(HostEntry {
                config: host.clone(),
                target: Some(target),
                root_arg,
                runtime: Arc::new(Mutex::new(HostRuntime::default())),
                connecting: AtomicBool::new(false),
            });
        }
        if config.local.enabled {
            if index.contains_key("local") {
                return Err("主机 id「local」是内置本机主机的保留 id".to_owned());
            }
            let expanded = crate::config::expand_home(&config.local.root);
            if !expanded.starts_with('/') {
                return Err(format!(
                    "local.root「{}」必须是绝对路径或以 ~ 开头",
                    config.local.root
                ));
            }
            let root_path = paths::local_canonicalize(std::path::Path::new(&expanded))
                .map_err(|error| format!("本机默认根目录 {expanded} 不可用：{error}"))?;
            let meta = std::fs::metadata(&root_path)
                .map_err(|error| format!("本机默认根目录 {expanded} 不可用：{error}"))?;
            if !meta.is_dir() {
                return Err(format!("本机默认根目录 {expanded} 不是目录"));
            }
            let root_real = paths::local_to_wire(&root_path);
            let runtime = HostRuntime {
                state: HostState::Connected,
                root: Some(RootInfo {
                    root_real,
                    root_real_virtual: root_path,
                }),
                ..HostRuntime::default()
            };
            let local_config = HostConfig {
                id: "local".to_owned(),
                label: Some("本机".to_owned()),
                target: "local@localhost".to_owned(),
                root: config.local.root.clone(),
                server_dir: None,
                compression: false,
                identity_file: None,
                env: std::collections::BTreeMap::new(),
                watch: None,
                shell: config.local.shell.clone(),
                lsp: config.local.lsp.clone(),
                forward_ports: Vec::new(),
            };
            index.insert("local".to_owned(), entries.len());
            entries.push(HostEntry {
                config: local_config,
                target: None,
                root_arg: Vec::new(),
                runtime: Arc::new(Mutex::new(runtime)),
                connecting: AtomicBool::new(false),
            });
        }
        let (events, _) = broadcast::channel(64);
        Ok(Self {
            entries,
            index,
            agents_dir,
            events,
        })
    }

    /// 订阅主机状态变化（`/ws` 的 `host.state` 消息）。
    pub fn subscribe_events(&self) -> broadcast::Receiver<HostStateEvent> {
        self.events.subscribe()
    }

    fn emit(&self, host: &str, state: HostState, stalled: bool) {
        let _ = self.events.send(HostStateEvent {
            host: host.to_owned(),
            state: state.as_str().to_owned(),
            stalled,
        });
    }

    /// 返回主机配置（白名单中的主机）。
    ///
    /// # Errors
    ///
    /// 主机不存在时返回 404。
    pub fn host_config(&self, host_id: &str) -> Result<&HostConfig, ApiError> {
        Ok(&self.entry(host_id)?.config)
    }

    /// 返回主机上某个语言配置的 LSP 启动命令（白名单）。
    ///
    /// # Errors
    ///
    /// 主机不存在时返回 404。
    pub fn lsp_command(
        &self,
        host_id: &str,
        language: &str,
    ) -> Result<Option<LspCommand>, ApiError> {
        Ok(self.entry(host_id)?.config.lsp.get(language).cloned())
    }

    fn entry(&self, host_id: &str) -> Result<&HostEntry, ApiError> {
        self.index
            .get(host_id)
            .map(|&i| &self.entries[i])
            .ok_or_else(|| ApiError::not_found(format!("主机不存在：{host_id}")))
    }

    /// 返回所有主机的当前状态，供 `/api/hosts` 使用。
    pub fn snapshot(&self) -> Vec<HostInfo> {
        self.entries
            .iter()
            .map(|entry| {
                let mut runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(target) = &entry.target
                    && runtime.state == HostState::Connected
                    && !remote::is_connected(target)
                {
                    runtime.state = HostState::Disconnected;
                    runtime.root = None;
                    runtime.forwards.clear();
                    runtime.stalled = false;
                }
                let stalled = entry.target.as_ref().is_some_and(|target| {
                    runtime.state == HostState::Connected && remote::is_stalled(target)
                });
                let root_real = runtime
                    .root
                    .as_ref()
                    .map(|root| String::from_utf8_lossy(&root.root_real).into_owned());
                HostInfo {
                    id: entry.config.id.clone(),
                    label: entry.config.display_label().to_owned(),
                    root: root_real
                        .clone()
                        .unwrap_or_else(|| entry.config.root.clone()),
                    state: runtime.state.as_str().to_owned(),
                    stalled,
                    error: runtime.error.clone(),
                    root_real,
                    lsp: entry.config.lsp.keys().cloned().collect(),
                    forwards: runtime.forwards.clone(),
                }
            })
            .collect()
    }

    /// 取已连接主机的连接信息；未连接时返回 503 `notConnected`。
    ///
    /// # Errors
    ///
    /// 主机不存在或未连接时返回错误。
    pub fn connection_info(&self, host_id: &str) -> Result<ConnectionInfo, ApiError> {
        let entry = self.entry(host_id)?;
        let mut runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
        if runtime.state != HostState::Connected {
            return Err(ApiError::not_connected(format!(
                "主机 {host_id} 未连接（当前状态：{}）",
                runtime.state.as_str()
            )));
        }
        let Some(root) = runtime.root.clone() else {
            return Err(ApiError::not_connected("根目录尚未解析"));
        };
        if let Some(target) = &entry.target
            && !remote::is_connected(target)
        {
            runtime.state = HostState::Disconnected;
            runtime.root = None;
            runtime.forwards.clear();
            runtime.stalled = false;
            return Err(ApiError::not_connected(format!(
                "主机 {host_id} 的连接已断开"
            )));
        }
        Ok(ConnectionInfo {
            target: entry.target.clone(),
            root_real: root.root_real,
            root_real_virtual: root.root_real_virtual,
        })
    }

    /// 在主机上打开某个绝对路径：目录成为新的工作区根；文件则取父目录为根并返回相对文件路径。
    ///
    /// # Errors
    ///
    /// 主机不存在/未连接、路径不是绝对路径、不存在或无法访问时返回错误。
    pub fn open_path(
        &self,
        host_id: &str,
        path: &str,
    ) -> Result<(HostInfo, Option<String>), ApiError> {
        let entry = self.entry(host_id)?;
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return Err(ApiError::invalid("路径不能为空"));
        }
        let info = self.connection_info(host_id)?;
        let candidate: Vec<u8> = if info.is_local() {
            let expanded = crate::config::expand_home(trimmed);
            if !expanded.starts_with('/') {
                return Err(ApiError::invalid("请输入绝对路径（如 /home/user/project）"));
            }
            expanded.into_bytes()
        } else {
            if !trimmed.starts_with('/') {
                return Err(ApiError::invalid("请输入远端绝对路径（如 /srv/app）"));
            }
            trimmed.as_bytes().to_vec()
        };
        let resolved = paths::resolve_in(&info, &candidate)?;
        let (root_real, file) = match resolved.kind {
            ResolveKind::Dir => (resolved.path, None),
            ResolveKind::File => {
                let parent = paths::parent_wire(&resolved.path)
                    .ok_or_else(|| ApiError::invalid("无法取得父目录"))?;
                let parent_resolved = paths::resolve_in(&info, &parent)?;
                if parent_resolved.kind != ResolveKind::Dir {
                    return Err(ApiError::not_found("父目录不存在"));
                }
                let relative = paths::rel_under(&resolved.path, &parent_resolved.path)
                    .and_then(|rel| std::str::from_utf8(rel).ok())
                    .filter(|rel| !rel.is_empty())
                    .map(str::to_owned);
                (parent_resolved.path, relative)
            }
            ResolveKind::Missing => return Err(ApiError::not_found("路径不存在")),
        };
        let root_real_virtual = info.path_for_wire(&root_real);
        let mut runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
        runtime.root = Some(RootInfo {
            root_real,
            root_real_virtual,
        });
        drop(runtime);
        let host = self
            .snapshot()
            .into_iter()
            .find(|host| host.id == host_id)
            .ok_or_else(|| ApiError::internal("主机已消失"))?;
        Ok((host, file))
    }

    /// 测试用：把主机标记为已连接并直接给出真实根目录（不经过 SSH）。
    #[cfg(test)]
    pub(crate) fn inject_connected(&self, host_id: &str, root_real: &[u8]) -> Result<(), ApiError> {
        let entry = self.entry(host_id)?;
        let root_real_virtual = match &entry.target {
            Some(target) => winc_backend::virtual_path(target, root_real),
            None => paths::wire_to_local(root_real),
        };
        let mut runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
        runtime.state = HostState::Connected;
        runtime.stalled = false;
        runtime.error = None;
        runtime.root = Some(RootInfo {
            root_real: root_real.to_vec(),
            root_real_virtual,
        });
        Ok(())
    }

    /// 触发连接或重连；立即返回当前状态（连接在后台阻塞线程中进行）。
    ///
    /// # Errors
    ///
    /// 主机不存在时返回 404。
    pub fn trigger_connect(self: &Arc<Self>, host_id: &str) -> Result<&'static str, ApiError> {
        let idx = *self
            .index
            .get(host_id)
            .ok_or_else(|| ApiError::not_found(format!("主机不存在：{host_id}")))?;
        let entry = &self.entries[idx];
        let Some(target) = &entry.target else {
            // 内置本机主机始终可用。
            return Ok("connected");
        };
        {
            let runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
            if runtime.state == HostState::Connected && remote::is_connected(target) {
                return Ok("connected");
            }
        }
        if entry
            .connecting
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok("connecting");
        }
        {
            let mut runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
            runtime.state = HostState::Connecting;
            runtime.error = None;
            runtime.stalled = false;
        }
        self.emit(host_id, HostState::Connecting, false);
        let manager = Arc::clone(self);
        tokio::task::spawn_blocking(move || manager.connect_blocking(idx));
        Ok("connecting")
    }

    fn connect_blocking(self: &Arc<Self>, idx: usize) {
        let entry = &self.entries[idx];
        let generation = {
            let mut runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
            runtime.generation = runtime.generation.wrapping_add(1);
            runtime.generation
        };
        let result = self.try_connect(entry, generation);
        entry.connecting.store(false, Ordering::SeqCst);
        if let Err(message) = result {
            tracing::warn!(host = %entry.config.id, error = %message, "connect failed");
            let changed = {
                let mut runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
                if runtime.generation == generation {
                    runtime.state = HostState::Error;
                    runtime.error = Some(message);
                    runtime.root = None;
                    runtime.forwards.clear();
                    runtime.stalled = false;
                    true
                } else {
                    false
                }
            };
            if changed {
                self.emit(&entry.config.id, HostState::Error, false);
            }
        }
    }

    fn try_connect(&self, entry: &HostEntry, generation: u64) -> Result<(), String> {
        let cfg = &entry.config;
        let target = entry
            .target
            .as_ref()
            .ok_or_else(|| "内置本机主机不需要连接".to_owned())?;

        // 环境变量与密钥按主机登记到 winc-backend 的连接层。
        if !cfg.env.is_empty() {
            let pairs: Vec<(String, String)> = cfg
                .env
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            remote::set_envs([(target.clone(), pairs)]);
        }
        if let Some(identity) = &cfg.identity_file {
            remote::set_identity(target, Some(identity.as_str()));
        }

        let programs = agents::load_programs(&self.agents_dir)?;
        tracing::info!(
            host = %cfg.id,
            agents = programs.len(),
            "deploying winc-server"
        );
        let deploy = Deploy {
            compression: cfg.compression,
            dir: cfg.server_dir.clone().unwrap_or_default(),
            programs,
        };

        // 从 deploy 之前持有到 register 之后：Ssh::filling 可能开启 ControlMaster 共享，
        // 期间不能结束可复用的 ssh（见 winc_backend::remote::Connecting 与 carries_others）。
        let _connecting = remote::Connecting::begin(target);

        let ssh_host = target
            .ssh_target()
            .ok_or_else(|| "目标不是 SSH 主机".to_owned())?;
        let options = Ssh {
            batch: true,
            ..Ssh::filling(&ssh_host)
        };
        let abort = Abort::default();
        let command = deploy
            .ssh_command(target, options)
            .map_err(|error| format!("生成 ssh 命令失败：{error}"))?;
        let connection = match Connection::deploy(command, &deploy, &abort) {
            Err(ConnectError::Windows(shell)) => {
                let command = deploy
                    .windows_ssh_command(target, options)
                    .map_err(|error| format!("生成 Windows ssh 命令失败：{error}"))?;
                Connection::deploy_windows(command, &deploy, shell, &abort, &|_| {})
            }
            other => other,
        }
        .map_err(describe_connect_error)?;

        // 回调只对“当前这一代连接”生效：register 替换旧连接时，旧连接的关闭回调不能改新状态。
        let this_conn: Arc<Mutex<Option<Weak<Connection>>>> = Arc::new(Mutex::new(None));
        let runtime = Arc::clone(&entry.runtime);
        let target_for_close = target.clone();
        let this_for_close = Arc::clone(&this_conn);
        let host_for_log = cfg.id.clone();
        let events_for_close = self.events.clone();
        let host_for_cb = cfg.id.clone();
        connection.on_close(move || {
            let same = {
                let current = remote::connection_to(&target_for_close).and_then(|w| w.upgrade());
                let stored = this_for_close
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .and_then(Weak::upgrade);
                match (current, stored) {
                    (Some(current), Some(stored)) => Arc::ptr_eq(&current, &stored),
                    _ => false,
                }
            };
            if !same {
                return;
            }
            let cleared = {
                let mut runtime = runtime.lock().unwrap_or_else(|e| e.into_inner());
                if runtime.generation == generation && runtime.state == HostState::Connected {
                    runtime.state = HostState::Disconnected;
                    runtime.root = None;
                    runtime.forwards.clear();
                    runtime.stalled = false;
                    runtime.error = None;
                    true
                } else {
                    false
                }
            };
            if cleared {
                let _ = events_for_close.send(HostStateEvent {
                    host: host_for_cb,
                    state: "disconnected".to_owned(),
                    stalled: false,
                });
            }
            tracing::info!(host = %host_for_log, "remote connection closed");
        });
        let runtime_stall = Arc::clone(&entry.runtime);
        let events_for_stall = self.events.clone();
        let host_for_stall = cfg.id.clone();
        connection.on_stall(move || {
            let stalled = {
                let mut runtime = runtime_stall.lock().unwrap_or_else(|e| e.into_inner());
                if runtime.generation == generation && runtime.state == HostState::Connected {
                    runtime.stalled = true;
                    true
                } else {
                    false
                }
            };
            if stalled {
                let _ = events_for_stall.send(HostStateEvent {
                    host: host_for_stall.clone(),
                    state: HostState::Connected.as_str().to_owned(),
                    stalled: true,
                });
            }
        });

        let weak = remote::register(target.clone(), connection);
        *this_conn.lock().unwrap_or_else(|e| e.into_inner()) = Some(weak);

        tracing::info!(host = %cfg.id, "connected, resolving root");
        let resolved = match paths::resolve_wire(target, &entry.root_arg) {
            Ok(resolved) => resolved,
            Err(error) => {
                remote::disconnect(target);
                return Err(format!("根目录解析失败：{}", error.message));
            }
        };
        let root_real = match resolved.kind {
            ResolveKind::Dir => resolved.path,
            ResolveKind::File => {
                remote::disconnect(target);
                return Err(format!(
                    "根目录 {} 是文件而不是目录",
                    cfg.root.trim_end_matches('/')
                ));
            }
            ResolveKind::Missing => {
                remote::disconnect(target);
                return Err(format!("根目录 {} 不存在", cfg.root.trim_end_matches('/')));
            }
        };
        if root_real.is_empty() {
            remote::disconnect(target);
            return Err("根目录解析结果为空".to_owned());
        }
        let root_real_virtual = winc_backend::virtual_path(target, &root_real);

        // 按配置建立端口转发（失败只记录日志，不影响连接本身）。
        let mut forwards = Vec::new();
        for forward in &cfg.forward_ports {
            match remote::forward_manual(target, &forward.host, forward.port, forward.local) {
                Ok(local) => forwards.push(ForwardInfo {
                    host: forward.host.clone(),
                    port: forward.port,
                    local,
                }),
                Err(error) => tracing::warn!(
                    host = %cfg.id,
                    remote = %format!("{}:{}", forward.host, forward.port),
                    error = %error,
                    "port forwarding failed"
                ),
            }
        }

        let mut runtime = entry.runtime.lock().unwrap_or_else(|e| e.into_inner());
        if runtime.generation != generation {
            drop(runtime);
            remote::disconnect(target);
            return Ok(());
        }
        runtime.root = Some(RootInfo {
            root_real,
            root_real_virtual,
        });
        runtime.forwards = forwards;
        runtime.state = HostState::Connected;
        runtime.stalled = false;
        runtime.error = None;
        drop(runtime);
        self.emit(&cfg.id, HostState::Connected, false);
        tracing::info!(host = %cfg.id, "connected");
        Ok(())
    }
}

fn describe_connect_error(error: ConnectError) -> String {
    match error {
        ConnectError::Unsupported(system) => format!("远端系统 {system} 没有对应的代理资产"),
        ConnectError::Windows(_) => "远端是 Windows 主机，且未能以兼容方式连接".to_owned(),
        ConnectError::Failed(reason) if reason.is_empty() => {
            "SSH 连接失败（请检查密钥、known_hosts 与主机地址）".to_owned()
        }
        ConnectError::Failed(reason) => format!("SSH 连接失败：{reason}"),
        ConnectError::Fetch(reason) if reason.is_empty() => "无法获取代理资产".to_owned(),
        ConnectError::Fetch(reason) => format!("无法获取代理资产：{reason}"),
        ConnectError::TimedOut => "部署代理超时".to_owned(),
        ConnectError::Io(error) => format!("连接错误：{error}"),
        ConnectError::Aborted => "连接已中止".to_owned(),
    }
}
