//! 进程内各窗口共用的语言服务器：进程句柄、协商的能力、诊断缓存、进度、日志和使用它的窗口。
//!
//! [`Hub`] 由 `crate::winc::Shared` 持有，只在界面线程上使用。唤醒事件到达后由 [`Hub::drain`]
//! 一次取完各进程的事件，按 URI 的所属窗口、请求的发起窗口或使用服务器的全部窗口放入各窗口的
//! 收件箱；窗口的文档关联、未完成的请求和界面状态由各窗口的 [`super::Manager`] 保存。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use winc_editor::DocumentId;
use winc_i18n::t;
use winc_lsp::{
    Capabilities, Client, Diagnostics, Event, InteractiveRequest, ProgressToken, Request,
    RequestError, RequestId, Response, ServerRequestId, WorkspaceEdit,
};

use super::{LOG_LINES, ServerKey, track_progress};
use crate::app::UserEvent;

/// 窗口在 [`Hub`] 中的标识：应用层分配的窗口编号，测试中单独创建的窗口为 `None`。
pub(crate) type Owner = Option<crate::winc::WindowKey>;

/// 启动服务器进程所需的环境，重新启动时沿用。
#[derive(Clone)]
pub(super) struct Launch {
    /// 工具链固定文件的散列。
    pub(super) pin: Option<Option<u64>>,
    /// 解析命令所用的登录环境。
    pub(super) shell: winc_editor::shell::Shell,
    /// 进程有事件待取时用于唤醒事件循环；测试中没有事件循环，为 `None`。
    pub(super) proxy: Option<crate::winc::WindowProxy>,
}

/// 一个服务器进程及各窗口共用的会话状态。
pub(super) struct Server {
    /// 进程的操作句柄，收到退出事件后释放。
    pub(super) client: Option<Client>,
    /// 此次运行的唤醒标识，用于区分重启前后的进程。
    pub(super) wake: u64,
    /// 初始化后协商的选项。
    pub(super) caps: Option<Rc<Capabilities>>,
    /// 最近的诊断通知，按 URI 缓存以供问题列表使用。
    pub(super) diagnostics: HashMap<String, Diagnostics>,
    /// 活动的工作进度，最近更新的任务位于末尾。
    pub(super) progress: Vec<(ProgressToken, String, Option<u32>)>,
    /// 是否已经要求关闭。
    pub(super) stopping: bool,
    /// 进程结束后再次启动时为发起重新启动的窗口。
    restart: Option<Owner>,
    /// 启动、传输或退出错误。
    pub(super) error: Option<String>,
    /// 最近的协议日志。
    pub(super) log: Vec<String>,
    /// 当前目录及使用各目录的窗口。
    folders: HashMap<ServerKey, Vec<Owner>>,
    /// 启动命令的工作目录及参数。
    command: ServerKey,
    /// 是否曾经同时服务多个工作区目录。
    shared: bool,
    /// 已移除的目录，用于丢弃仍在传输的结果。
    removed: HashSet<PathBuf>,
    /// 已向服务器打开的 URI 及打开它的窗口和文档。协议中一个 URI 同时只能打开一次，其他窗口中
    /// 打开的同一文件不关联，直至该窗口关闭此文档。
    owners: HashMap<String, (ServerKey, Owner, DocumentId)>,
    /// 尚未应答的请求及发起请求的窗口。
    askers: HashMap<RequestId, Asking>,
    /// 最近发起可能引起服务器编辑请求（执行命令、代码操作、重命名）的窗口。
    editor: Option<(ServerKey, Owner)>,
    /// 已交给窗口、尚未回应的编辑请求：按编号保存协议标识和处理它的窗口。
    edits: HashMap<u64, (ServerRequestId, ServerKey, Owner)>,
    /// 启动进程所用的环境。
    launch: Launch,
}

/// 一次等待响应的客户端请求。
struct Asking {
    /// 请求所属的工作区。
    key: ServerKey,
    /// 发起请求的窗口。
    owner: Owner,
    /// 服务器是否可能在回应前请求应用编辑。
    edit: bool,
}

/// 一项已获准、等待兼容进程初始化的启动。
struct Waiting {
    /// 等待的进程记录。
    process: u64,
    /// 启动环境。
    launch: Launch,
    /// 要使用该目录的窗口。
    users: Vec<Owner>,
}

/// 交给一个窗口处理的服务器事件。
pub(super) enum Delivery {
    /// 服务器就绪、进度变化或已重新启动：窗口重绘并关联文档。
    Changed(ServerKey),
    /// 服务器开始关闭或已经退出：窗口解除与之关联的文档。
    Detached(ServerKey),
    /// 本窗口文档的诊断。
    Diagnostics(ServerKey, Diagnostics),
    /// 本窗口发起的请求的应答。
    Response {
        /// 服务器。
        key: ServerKey,
        /// 服务器此次运行的唤醒标识。
        wake: u64,
        /// 请求标识。
        id: RequestId,
        /// 发起请求的文档 URI。
        uri: String,
        /// 发起请求时的编辑器版本号。
        revision: u64,
        /// 返回结果。
        result: Result<Response, RequestError>,
    },
    /// 服务器请求应用的工作区编辑。
    ApplyEdit {
        /// 请求所属的工作区。
        key: ServerKey,
        /// 服务器此次运行的唤醒标识。
        wake: u64,
        /// 中心分配的编号，回应时交给 [`Hub::reply_edit`]。
        ticket: u64,
        /// 已解码的编辑。
        edit: WorkspaceEdit,
    },
    /// 服务器要求重新请求语义标记：窗口作废该服务器文档的标记。
    SemanticRefresh(ServerKey),
    /// 本窗口发起的重新启动未能启动进程，附带原因。
    Failed(String),
}

/// 进程内全部语言服务器及其负责的工作区。
#[derive(Default)]
pub(crate) struct Hub {
    /// 已登记的服务器，包括已退出但保留错误与日志的。
    servers: HashMap<u64, Server>,
    /// 工作区对应的进程记录。
    projects: HashMap<ServerKey, u64>,
    /// 等待初始化结果的工作区。
    waiting: HashMap<ServerKey, Waiting>,
    /// 在共用进程中手动停止的目录，直到明确启动前不再自动关联。
    paused: HashSet<ServerKey>,
    /// 最近分配的唤醒标识。
    last_wake: u64,
    /// 最近分配的编辑请求编号（见 [`Delivery::ApplyEdit`]）。
    last_edit: u64,
    /// 当前活动的进程数，包含正在启动或关闭的进程。
    running: usize,
    /// 各窗口尚未处理的事件。
    inbox: HashMap<Owner, Vec<Delivery>>,
    /// 当前窗口，服务器的编辑请求没有明确的发起窗口时交给它。
    focused: Owner,
    /// 测试中将后台唤醒交给测试线程。
    #[cfg(all(test, unix))]
    test_wake: Option<std::sync::mpsc::Sender<u64>>,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub")
            .field("servers", &self.servers.len())
            .field("running", &self.running)
            .finish_non_exhaustive()
    }
}

impl Server {
    /// 是否有可用的进程且未在关闭。
    pub(super) fn live(&self) -> bool {
        self.client.is_some() && !self.stopping
    }

    /// 返回包含路径的最深工作区目录。
    fn folder(&self, path: &Path) -> Option<&ServerKey> {
        self.folders
            .keys()
            .filter(|key| path.starts_with(&key.root))
            .max_by_key(|key| key.root.components().count())
            .filter(|key| {
                !self
                    .removed
                    .iter()
                    .any(|root| path.starts_with(root) && root.starts_with(&key.root))
            })
    }

    /// 判断路径是否在本目录内或在全部当前工作区之外。
    pub(super) fn shows_path(&self, key: &ServerKey, path: &Path) -> bool {
        !self.shared || self.folder(path).is_none_or(|folder| folder == key)
    }

    /// 判断编辑是否仍在其所属工作区内。
    pub(super) fn allows_edit_path(&self, key: &ServerKey, path: &Path) -> bool {
        !self.shared || self.folder(path) == Some(key)
    }

    /// 是否曾同时服务多个工作区目录。
    pub(super) fn shared(&self) -> bool {
        self.shared
    }

    /// 从编辑目标确定其工作区，再从该工作区的请求确定处理窗口。
    fn edit_origin(&self, edit: &WorkspaceEdit, focused: Owner) -> Option<(ServerKey, Owner)> {
        if self.shared {
            let mut targets = edit.documents.iter().map(|item| {
                let path = winc_lsp::file_path(&item.uri)?;
                self.folder(&path)
            });
            let key = targets.next()??;
            if targets.any(|target| target != Some(key)) {
                return None;
            }
            let mut pending = self
                .askers
                .values()
                .filter(|asker| asker.edit && &asker.key == key);
            if let Some(first) = pending.next() {
                if pending.any(|asker| asker.owner != first.owner) {
                    return None;
                }
                return Some((key.clone(), first.owner));
            }
            return self.editor.clone().filter(|(project, _)| project == key);
        }
        let (key, users) = self.folders.iter().next()?;
        self.editor.clone().or_else(|| {
            users
                .contains(&focused)
                .then_some(focused)
                .or_else(|| users.first().copied())
                .map(|owner| (key.clone(), owner))
        })
    }
}

impl Hub {
    /// 是否有服务器进程在运行或进行关闭握手。
    pub(crate) fn running(&self) -> bool {
        self.running != 0
    }

    /// 返回工作区所用的服务器。
    pub(super) fn get(&self, key: &ServerKey) -> Option<&Server> {
        self.servers.get(self.projects.get(key)?)
    }

    /// 返回工作区所用的服务器。
    pub(super) fn get_mut(&mut self, key: &ServerKey) -> Option<&mut Server> {
        self.servers.get_mut(self.projects.get(key)?)
    }

    /// 工作区是否正在等候可共用进程的初始化结果。
    pub(in crate::app) fn waiting(&self, key: &ServerKey) -> bool {
        self.waiting.contains_key(key)
    }

    /// 手动停止或出错后的工作区需要明确启动。
    pub(super) fn allows_auto_start(&self, key: &ServerKey) -> bool {
        !self.paused.contains(key)
            && !self
                .get(key)
                .is_some_and(|server| server.client.is_none() && server.error.is_some())
    }

    /// 返回指定运行标识的活动进程。
    pub(super) fn find(&self, wake: u64) -> Option<&Server> {
        self.servers
            .values()
            .find(|server| server.wake == wake && server.live())
    }

    /// 返回各工作区及其服务器。
    pub(super) fn servers(&self) -> impl Iterator<Item = (&ServerKey, &Server)> {
        self.projects
            .iter()
            .filter_map(|(key, id)| Some((key, self.servers.get(id)?)))
    }

    /// 记下当前窗口。
    pub(crate) fn focus(&mut self, owner: Owner) {
        self.focused = owner;
    }

    /// 返回可服务 `path` 的最深目录。仅比较已取得的启动信息和路径。
    pub(super) fn containing(
        &self,
        key: &ServerKey,
        path: &Path,
        pin: Option<Option<u64>>,
    ) -> Option<ServerKey> {
        if self.waiting(key)
            || self.paused.contains(key)
            || self.get(key).is_some_and(|server| !server.live())
        {
            return None;
        }
        self.servers()
            .filter(|(other, server)| {
                server.live()
                    && path.starts_with(&other.root)
                    && server.folder(path) == Some(*other)
                    && (key == *other || compatible(key, pin, &server.command, &server.launch))
            })
            .max_by_key(|(other, _)| other.root.components().count())
            .map(|(other, _)| other.clone())
    }

    /// 把窗口记为正在使用该目录。
    pub(super) fn join(&mut self, key: &ServerKey, owner: Owner) {
        if let Some(users) = self
            .get_mut(key)
            .and_then(|server| server.folders.get_mut(key))
            && !users.contains(&owner)
        {
            users.push(owner);
        }
    }

    /// 启动已获准的工作区，或随兼容进程的就绪结果决定是否共用。
    ///
    /// # Errors
    ///
    /// 无法创建后台线程时返回原因。
    pub(super) fn start(
        &mut self,
        key: &ServerKey,
        owner: Owner,
        launch: Launch,
    ) -> Result<(), String> {
        self.paused.remove(key);
        if let Some(&id) = self.projects.get(key) {
            self.join(key, owner);
            let server = self.servers.get_mut(&id).expect("工作区对应已登记的进程");
            if server.client.is_none() {
                if !server.shared {
                    server.launch = launch;
                }
                return self.launch(id);
            }
            if server.stopping {
                server.restart.get_or_insert(owner);
            }
            return Ok(());
        }
        if let Some(waiting) = self.waiting.get_mut(key) {
            if !waiting.users.contains(&owner) {
                waiting.users.push(owner);
            }
            return Ok(());
        }
        self.start_project(key.clone(), vec![owner], launch)
    }

    /// 按当前协商状态选择进程或创建启动记录。
    fn start_project(
        &mut self,
        key: ServerKey,
        users: Vec<Owner>,
        launch: Launch,
    ) -> Result<(), String> {
        let candidate = self
            .servers
            .iter()
            .filter(|(_, server)| {
                server.live()
                    && (server.caps.is_none() || server.client.as_ref().is_some_and(Client::live))
                    && server
                        .caps
                        .as_ref()
                        .is_none_or(|caps| caps.workspace_folders)
                    && compatible(&key, launch.pin, &server.command, &server.launch)
            })
            .max_by_key(|(_, server)| server.caps.is_some())
            .map(|(&id, _)| id);
        if let Some(id) = candidate {
            let server = self.servers.get_mut(&id).expect("候选进程已登记");
            if server.caps.is_none() {
                self.waiting.insert(
                    key,
                    Waiting {
                        process: id,
                        launch,
                        users,
                    },
                );
                return Ok(());
            }
            if let Some(client) = &server.client {
                client.change_workspace_folder(key.root.clone(), true);
            }
            server.shared = true;
            server.removed.remove(&key.root);
            server.folders.insert(key.clone(), users);
            self.projects.insert(key.clone(), id);
            self.broadcast(id, Delivery::Changed);
            return Ok(());
        }
        let id = self.last_wake + 1;
        let server = Server {
            client: None,
            wake: id,
            caps: None,
            diagnostics: HashMap::new(),
            progress: Vec::new(),
            stopping: false,
            restart: None,
            error: None,
            log: Vec::new(),
            folders: HashMap::from([(key.clone(), users)]),
            command: key.clone(),
            shared: false,
            removed: HashSet::new(),
            owners: HashMap::new(),
            askers: HashMap::new(),
            editor: None,
            edits: HashMap::new(),
            launch,
        };
        self.projects.insert(key, id);
        self.servers.insert(id, server);
        self.launch(id)
    }

    /// 启动进程，并在重新确认能力后恢复其余目录。
    fn launch(&mut self, id: u64) -> Result<(), String> {
        self.last_wake += 1;
        let wake = self.last_wake;
        let server = self.servers.get_mut(&id).expect("启动前已登记进程");
        let primary = server
            .folders
            .get_key_value(&server.command)
            .map(|(key, _)| key)
            .or_else(|| server.folders.keys().min_by(|a, b| a.root.cmp(&b.root)))
            .expect("启动进程至少需要一个工作区")
            .clone();
        for (key, users) in server.folders.extract_if(|key, _| *key != primary) {
            self.projects.remove(&key);
            self.waiting.insert(
                key,
                Waiting {
                    process: id,
                    launch: server.launch.clone(),
                    users,
                },
            );
        }
        server.command = primary;
        server.wake = wake;
        server.stopping = false;
        server.error = None;
        server.log.clear();
        let result = match spawn(
            &server.command,
            wake,
            &server.launch,
            #[cfg(all(test, unix))]
            self.test_wake.clone(),
        ) {
            Ok(client) => {
                self.running += 1;
                server.client = Some(client);
                Ok(())
            }
            Err(error) => {
                server.error = Some(error.clone());
                Err(error)
            }
        };
        self.broadcast(id, Delivery::Changed);
        if result.is_err() {
            self.resolve_waiting(id);
        }
        result
    }

    /// 停止指定目录，或重新启动进程及其全部目录。
    ///
    /// 没有进程且要求重新启动时，返回是否需由调用方直接启动。
    pub(super) fn stop(&mut self, key: &ServerKey, by: Owner, restart: bool) -> bool {
        if let Some(waiting) = self.waiting.remove(key) {
            if !restart {
                self.paused.insert(key.clone());
            }
            for owner in waiting.users {
                self.post(owner, Delivery::Detached(key.clone()));
            }
            return restart;
        }
        let Some(&id) = self.projects.get(key) else {
            return false;
        };
        if self.servers[&id].folders.len() > 1 && !restart {
            self.paused.insert(key.clone());
            self.remove_folder(id, key);
        } else if self.servers[&id].client.is_some() {
            self.stop_process(id, restart.then_some(by));
        } else if restart {
            return true;
        }
        false
    }

    /// 关闭进程，向各目录发送解除关联事件。
    fn stop_process(&mut self, id: u64, restart: Option<Owner>) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        let Some(client) = &server.client else { return };
        for request in server.askers.drain().map(|(id, _)| id) {
            client.cancel(request);
        }
        for uri in server.owners.drain().map(|(uri, _)| uri) {
            client.did_close(uri);
        }
        for (_, (request, _, _)) in server.edits.drain() {
            reject_edit(client, request);
        }
        server.editor = None;
        server.stopping = true;
        server.restart = restart;
        server.diagnostics.clear();
        client.shutdown();
        self.broadcast(id, Delivery::Detached);
    }

    /// 停止工作区并移除记录，之后可再次给出启用提示。
    pub(super) fn revoke(&mut self, key: &ServerKey, by: Owner) {
        self.stop(key, by, false);
        self.paused.remove(key);
        if let Some(&id) = self.projects.get(key) {
            let server = self.servers.get_mut(&id).expect("工作区对应已登记的进程");
            if let Some(users) = server.folders.get_mut(key) {
                users.clear();
            }
            if server.client.is_none() {
                self.remove_folder(id, key);
            }
        }
    }

    /// 关闭全部仍在运行的服务器，取消等待中的启动。
    pub(super) fn stop_all(&mut self) {
        let waiting = std::mem::take(&mut self.waiting);
        for (key, waiting) in waiting {
            for owner in waiting.users {
                self.post(owner, Delivery::Detached(key.clone()));
            }
        }
        let ids: Vec<_> = self.servers.keys().copied().collect();
        for id in ids {
            self.stop_process(id, None);
        }
    }

    /// 关闭窗口的会话，保留其他窗口仍在使用的目录。
    pub(crate) fn leave(&mut self, owner: Owner) {
        self.waiting.retain(|_, waiting| {
            waiting.users.retain(|user| *user != owner);
            !waiting.users.is_empty()
        });
        let projects: Vec<_> = self
            .projects
            .iter()
            .map(|(key, &id)| (key.clone(), id))
            .collect();
        for (key, id) in projects {
            let Some(server) = self.servers.get_mut(&id) else {
                continue;
            };
            let Some(users) = server.folders.get_mut(&key) else {
                continue;
            };
            let Some(index) = users.iter().position(|user| *user == owner) else {
                continue;
            };
            users.remove(index);
            if users.is_empty() {
                if server.folders.len() > 1 || server.client.is_none() {
                    self.remove_folder(id, &key);
                } else {
                    self.stop_process(id, None);
                }
            } else {
                self.close_project_documents(id, &key, Some(owner));
            }
        }
        self.inbox.remove(&owner);
    }

    /// 移除目录，先关闭文档，再通知服务器。
    fn remove_folder(&mut self, id: u64, key: &ServerKey) {
        self.close_project_documents(id, key, None);
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        let discarded: Vec<_> = server
            .diagnostics
            .keys()
            .filter(|uri| {
                winc_lsp::file_path(uri).is_some_and(|path| server.folder(&path) == Some(key))
            })
            .cloned()
            .collect();
        for uri in discarded {
            server.diagnostics.remove(&uri);
        }
        server.removed.insert(key.root.clone());
        let users = server.folders.remove(key).unwrap_or_default();
        for owner in users {
            self.post(owner, Delivery::Detached(key.clone()));
        }
        self.projects.remove(key);
        let server = &self.servers[&id];
        if let Some(client) = &server.client {
            client.change_workspace_folder(key.root.clone(), false);
        } else if server.folders.is_empty() {
            self.servers.remove(&id);
        }
        self.broadcast(id, Delivery::Changed);
    }

    /// 取消目录中的查询、拒绝待处理的编辑并关闭文档。
    fn close_project_documents(&mut self, id: u64, key: &ServerKey, owner: Option<Owner>) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        let Some(client) = &server.client else { return };
        let selected =
            |project: &ServerKey, user| project == key && owner.is_none_or(|owner| owner == user);
        if server
            .editor
            .as_ref()
            .is_some_and(|(project, user)| selected(project, *user))
        {
            server.editor = None;
        }
        for (request, _) in server
            .askers
            .extract_if(|_, asker| selected(&asker.key, asker.owner))
        {
            client.cancel(request);
        }
        for (_, (request, _, _)) in server
            .edits
            .extract_if(|_, (_, project, user)| selected(project, *user))
        {
            reject_edit(client, request);
        }
        for (uri, _) in server
            .owners
            .extract_if(|_, (project, user, _)| selected(project, *user))
        {
            server.diagnostics.remove(&uri);
            client.did_close(uri);
        }
        self.broadcast(id, Delivery::Changed);
    }

    /// 是否已有启动、等待或停止记录。
    pub(super) fn known(&self, key: &ServerKey) -> bool {
        self.waiting(key)
            || self.paused.contains(key)
            || self.get(key).is_some_and(|server| {
                !(server.stopping && server.folders.get(key).is_some_and(Vec::is_empty))
            })
    }

    /// 编辑票据仍由该工作区和窗口处理。
    pub(super) fn owns_edit(&self, key: &ServerKey, ticket: u64, owner: Owner) -> bool {
        self.get(key).is_some_and(|server| {
            server
                .edits
                .get(&ticket)
                .is_some_and(|(_, project, user)| project == key && *user == owner)
        })
    }

    /// 回应窗口处理完的编辑请求。已经回应时不做操作。
    pub(super) fn reply_edit(&mut self, key: &ServerKey, ticket: u64, result: Result<(), String>) {
        if let Some(server) = self.get_mut(key)
            && let Some((id, _, _)) = server.edits.remove(&ticket)
            && let Some(client) = &server.client
        {
            client.reply_edit(id, result);
        }
    }

    /// 移除已退出的进程与手动停止的记录。
    pub(super) fn forget_exited(&mut self) {
        self.servers.retain(|_, server| server.client.is_some());
        self.projects.retain(|_, id| self.servers.contains_key(id));
        self.paused.clear();
    }

    /// 返回打开 URI 的窗口和文档。
    pub(super) fn owner(&self, key: &ServerKey, uri: &str) -> Option<(Owner, DocumentId)> {
        let (_, owner, doc) = self.get(key)?.owners.get(uri)?;
        Some((*owner, *doc))
    }

    /// 以窗口 `owner` 的文档 `id` 向服务器打开 `uri`。
    pub(super) fn open(
        &mut self,
        key: &ServerKey,
        (owner, id): (Owner, DocumentId),
        uri: String,
        language: String,
        text: ropey::Rope,
    ) {
        let Some(server) = self.get_mut(key) else {
            return;
        };
        let Some(client) = &server.client else { return };
        client.did_open(uri.clone(), language, 1, text);
        server.owners.insert(uri, (key.clone(), owner, id));
        self.join(key, owner);
    }

    /// 关闭该窗口打开的文档，并丢弃其诊断。
    pub(super) fn close(&mut self, key: &ServerKey, uri: &str, owner: Owner) {
        let Some(&id) = self.projects.get(key) else {
            return;
        };
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        if server
            .owners
            .get(uri)
            .is_none_or(|(project, user, _)| project != key || *user != owner)
        {
            return;
        }
        server.owners.remove(uri);
        server.diagnostics.remove(uri);
        if let Some(client) = &server.client {
            client.did_close(uri.to_owned());
        }
        self.broadcast(id, Delivery::Changed);
    }

    /// 窗口是否使用指定工作区。
    pub(super) fn uses(&self, key: &ServerKey, owner: Owner) -> bool {
        self.get(key)
            .and_then(|server| server.folders.get(key))
            .is_some_and(|users| users.contains(&owner))
    }

    /// 发起请求并记下发起的窗口，应答只交给该窗口。
    pub(super) fn request(
        &mut self,
        key: &ServerKey,
        owner: Owner,
        uri: String,
        revision: u64,
        request: Request,
    ) -> Option<RequestId> {
        let server = self.get_mut(key).filter(|s| !s.stopping)?;
        if !server
            .folders
            .get(key)
            .is_some_and(|users| users.contains(&owner))
        {
            return None;
        }
        let edits = matches!(
            &request,
            Request::Interactive(
                InteractiveRequest::Execute(_)
                    | InteractiveRequest::ResolveAction(_)
                    | InteractiveRequest::Rename { .. }
            )
        );
        let timeout = match &request {
            Request::Interactive(
                InteractiveRequest::Execute(_) | InteractiveRequest::Rename { .. },
            ) => super::features::WORKSPACE_REQUEST_TIMEOUT,
            _ => super::features::REQUEST_TIMEOUT,
        };
        let client = server.client.as_mut()?;
        let id = client.request(uri, revision, request, timeout)?;
        server.askers.insert(
            id,
            Asking {
                key: key.clone(),
                owner,
                edit: edits,
            },
        );
        if edits {
            server.editor = Some((key.clone(), owner));
        }
        Some(id)
    }

    /// 取消请求，之后到达的应答不再交给窗口。
    pub(super) fn cancel(&mut self, key: &ServerKey, id: RequestId) {
        if let Some(server) = self.get_mut(key) {
            server.askers.remove(&id);
            if let Some(client) = &server.client {
                client.cancel(id);
            }
        }
    }

    /// 窗口 `owner` 是否有尚未处理的事件。
    pub(crate) fn has_mail(&self, owner: Owner) -> bool {
        self.inbox.contains_key(&owner)
    }

    /// 取走窗口 `owner` 尚未处理的事件。
    pub(super) fn take(&mut self, owner: Owner) -> Vec<Delivery> {
        self.inbox.remove(&owner).unwrap_or_default()
    }

    /// 把事件放入窗口 `owner` 的收件箱，相同的状态变化只保留一条。
    fn post(&mut self, owner: Owner, delivery: Delivery) {
        let inbox = self.inbox.entry(owner).or_default();
        if let Delivery::Changed(key) = &delivery
            && inbox
                .iter()
                .any(|d| matches!(d, Delivery::Changed(k) if k == key))
        {
            return;
        }
        inbox.push(delivery);
    }

    /// 向使用进程的窗口发送各自目录的事件。
    fn broadcast(&mut self, id: u64, delivery: impl Fn(ServerKey) -> Delivery) {
        let Some(server) = self.servers.get(&id) else {
            return;
        };
        let folders = server.folders.clone();
        for (key, users) in folders {
            for owner in users {
                self.post(owner, delivery(key.clone()));
            }
        }
    }

    /// 成批取出协议事件并分发给各窗口，为已结束初始化的进程处理等候中的目录。
    pub(crate) fn drain(&mut self, wake: Option<u64>) {
        let ids: Vec<_> = self
            .servers
            .iter()
            .filter(|(_, server)| {
                server.client.is_some() && wake.is_none_or(|wake| wake == server.wake)
            })
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            self.drain_one(id);
        }
    }

    /// 取出进程的协议事件并按目录分发。
    fn drain_one(&mut self, process: u64) {
        let Some(server) = self.servers.get_mut(&process) else {
            return;
        };
        let Some(client) = &server.client else { return };
        let mut mail = Vec::new();
        let mut changed = false;
        let mut ready = false;
        let mut refresh = false;
        let mut stopped = false;
        for event in client.drain() {
            match event {
                Event::Ready(caps) if !server.stopping => {
                    server.caps = Some(Rc::new(caps));
                    changed = true;
                    ready = true;
                }
                Event::Diagnostics(diagnostics) if !server.stopping && !stopped => {
                    if let Some((key, owner, _)) = server.owners.get(&diagnostics.uri) {
                        mail.push((*owner, Delivery::Diagnostics(key.clone(), diagnostics)));
                    } else if !server.shared
                        || winc_lsp::file_path(&diagnostics.uri)
                            .is_some_and(|path| server.folder(&path).is_some())
                    {
                        server
                            .diagnostics
                            .insert(diagnostics.uri.clone(), diagnostics);
                    }
                }
                Event::SemanticRefresh if !server.stopping => refresh = true,
                Event::Progress(progress) => {
                    track_progress(&mut server.progress, progress);
                    changed = true;
                }
                Event::Log(log) => {
                    if server.log.len() == LOG_LINES {
                        server.log.remove(0);
                    }
                    server.log.push(log.message);
                }
                Event::Stopped { error } => {
                    let stderr = client.stderr();
                    if !stderr.is_empty() {
                        server.log.push(stderr);
                    }
                    server.error =
                        error.or_else(|| (!server.stopping).then(|| t!("lsp-exited").to_owned()));
                    stopped = true;
                }
                Event::Response {
                    id,
                    uri,
                    revision,
                    result,
                } => {
                    if let Some(asker) = server.askers.remove(&id) {
                        mail.push((
                            asker.owner,
                            Delivery::Response {
                                key: asker.key,
                                wake: server.wake,
                                id,
                                uri,
                                revision,
                                result,
                            },
                        ));
                    }
                }
                Event::ApplyEdit { id, edit } if !server.stopping && !stopped => {
                    if let Some((key, owner)) = server.edit_origin(&edit, self.focused) {
                        self.last_edit += 1;
                        let (wake, ticket) = (server.wake, self.last_edit);
                        server.edits.insert(ticket, (id, key.clone(), owner));
                        mail.push((
                            owner,
                            Delivery::ApplyEdit {
                                key,
                                wake,
                                ticket,
                                edit,
                            },
                        ));
                    } else {
                        reject_edit(client, id);
                    }
                }
                _ => {}
            }
        }
        for (owner, delivery) in mail {
            self.post(owner, delivery);
        }
        if changed {
            self.broadcast(process, Delivery::Changed);
        }
        if refresh {
            self.broadcast(process, Delivery::SemanticRefresh);
        }
        if stopped {
            self.exited(process);
        }
        if stopped || ready {
            self.resolve_waiting(process);
        }
    }

    /// 将等待的目录交给已就绪的进程，或重新选择启动方式。
    fn resolve_waiting(&mut self, process: u64) {
        let waiting: Vec<_> = self
            .waiting
            .extract_if(|_, waiting| waiting.process == process)
            .collect();
        for (key, waiting) in waiting {
            if let Err(error) = self.start_project(key, waiting.users.clone(), waiting.launch) {
                for owner in waiting.users {
                    self.post(owner, Delivery::Failed(error.clone()));
                }
            }
        }
    }

    /// 释放进程状态，保留仍有窗口使用的目录供用户重新启动。
    fn exited(&mut self, id: u64) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        self.running -= 1;
        server.client = None;
        server.caps = None;
        server.diagnostics.clear();
        server.progress.clear();
        server.owners.clear();
        server.askers.clear();
        server.editor = None;
        server.edits.clear();
        let restart = server.restart.take();
        server.folders.retain(|key, users| {
            if users.is_empty() {
                self.projects.remove(key);
                return false;
            }
            true
        });
        let empty = server.folders.is_empty();
        self.broadcast(id, Delivery::Detached);
        if empty {
            self.servers.remove(&id);
        } else if let Some(by) = restart
            && let Err(error) = self.launch(id)
        {
            self.post(by, Delivery::Failed(error));
        }
    }

    /// 将后台进程唤醒转交给测试。
    #[cfg(all(test, unix))]
    pub(in crate::app) fn set_test_wake(&mut self, wake: std::sync::mpsc::Sender<u64>) {
        self.test_wake = Some(wake);
    }
}

/// 检查两个工作区能否使用同一启动命令。
fn compatible(
    key: &ServerKey,
    pin: Option<Option<u64>>,
    other: &ServerKey,
    launch: &Launch,
) -> bool {
    key.program == other.program
        && key.args == other.args
        && pin.is_some()
        && pin == launch.pin
        && winc_editor::wsl::same_system(&key.root, &other.root)
}

/// 拒绝无法交给原窗口的编辑。
fn reject_edit(client: &Client, id: ServerRequestId) {
    client.reply_edit(id, Err(t!("lsp-edit-failed").to_owned()));
}

/// 在后台启动进程，事件到达时以 `wake` 唤醒事件循环。
fn spawn(
    key: &ServerKey,
    wake: u64,
    launch: &Launch,
    #[cfg(all(test, unix))] test_wake: Option<std::sync::mpsc::Sender<u64>>,
) -> Result<Client, String> {
    let proxy = launch.proxy.clone();
    let shell = launch.shell.clone();
    let program = key.program.clone();
    let args = key.args.clone();
    Client::start(
        key.root.clone(),
        move || {
            let mut command = shell.command(&program);
            command.args(args);
            Ok(command)
        },
        move || {
            if let Some(proxy) = &proxy {
                let _ = proxy.send_event(UserEvent::Lsp(wake));
            }
            #[cfg(all(test, unix))]
            if let Some(test_wake) = &test_wake {
                let _ = test_wake.send(wake);
            }
        },
    )
    .map_err(|error| error.to_string())
}
