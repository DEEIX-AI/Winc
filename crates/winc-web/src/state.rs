//! 网关进程内共享状态。

use std::sync::Arc;

use crate::auth::AuthState;
use crate::config::Config;
use crate::files::VersionTable;
use crate::git::GitService;
use crate::limit::Limiter;
use crate::prefs::PrefsStore;
use crate::remote::HostManager;
use crate::terminal::TerminalRegistry;
use crate::watch::WatchManager;

/// 所有 HTTP 处理共享的状态。
pub struct AppState {
    /// 网关配置。
    pub config: Config,
    /// 认证状态（会话、登录限速）。
    pub auth: AuthState,
    /// 主机连接管理与白名单。
    pub hosts: Arc<HostManager>,
    /// 版本 token → `Metadata` 快照表。
    pub versions: VersionTable,
    /// 用户偏好持久化（主题、字号、布局、设置、最近目录）。
    pub prefs: Arc<PrefsStore>,
    /// Git 客户端服务（复用 `winc-editor::git`）。
    pub git: Arc<GitService>,
    /// 每主机并发搜索限制。
    pub searches: Arc<Limiter>,
    /// 终端会话登记表（一次性 id + 全局并发限制）。
    pub terminals: TerminalRegistry,
    /// 每主机并发 LSP 进程限制。
    pub lsp: Arc<Limiter>,
    /// 共享的目录监视器。
    pub watches: Arc<WatchManager>,
}

impl AppState {
    /// 版本字符串（`/api/me` 返回）。
    pub fn version_string(&self) -> String {
        format!("winc-web {}", env!("CARGO_PKG_VERSION"))
    }

    /// 测试用：用默认的并发限制与监视器构造状态。
    #[cfg(test)]
    pub fn new_for_test(
        config: Config,
        auth: AuthState,
        hosts: Arc<HostManager>,
        versions: VersionTable,
    ) -> Self {
        Self {
            config,
            auth,
            hosts,
            versions,
            prefs: Arc::new(PrefsStore::load(None)),
            git: Arc::new(GitService::default()),
            searches: Arc::new(Limiter::new(2)),
            terminals: TerminalRegistry::new(Arc::new(Limiter::new(8))),
            lsp: Arc::new(Limiter::new(8)),
            watches: Arc::new(WatchManager::new(std::time::Duration::from_millis(20))),
        }
    }
}
