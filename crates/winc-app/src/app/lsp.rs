//! 窗口内的语言服务器功能：查找文档的服务器、向服务器关联文档、处理交给本窗口的协议事件。
//!
//! 服务器进程由各窗口共用，见 `hub`。

mod actions;
pub(crate) mod card;
mod commands;
mod completion;
mod edits;
mod features;
pub(crate) mod hover;
mod hub;
mod navigation;
mod prompt;
mod rename;
mod semantic;
mod settings;
mod signature;
mod symbols;
pub(crate) mod tip;
mod workspace;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;

use winc_editor::{Document, DocumentId};
use winc_i18n::t;
use winc_lsp::{Capabilities, Client, Diagnostics, ProgressToken, ProgressValue};

use super::{App, UserEvent};
pub(crate) use completion::{CompletionRow, symbol_kind};
pub(crate) use hub::Hub;
use hub::{Delivery, Owner};
pub(crate) use rename::RenameMarks;

/// 工作区内的一种服务器命令。共享可执行文件的语言可以使用同一个进程。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ServerKey {
    /// 工作区根目录。
    pub(crate) root: PathBuf,
    /// 已解析的可执行文件路径。
    pub(crate) program: PathBuf,
    /// 启动参数。
    pub(crate) args: Vec<OsString>,
}

impl ServerKey {
    /// 返回可执行文件的显示名称。
    pub(crate) fn name(&self) -> String {
        self.program
            .file_name()
            .unwrap_or(self.program.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

/// 后台查找的结果，带有验证文档身份所需的信息。
#[derive(Debug)]
pub struct Probe {
    /// 发起查找的文档。
    id: DocumentId,
    /// 查找时的文件路径。
    path: PathBuf,
    /// 查找时的语言标识。
    language: &'static str,
    /// 查找时使用的工作区边界。
    folder: Option<PathBuf>,
    /// 查找时配置的命令。
    configured: Option<String>,
    /// 用户是否明确要求查找后启动。
    start: bool,
    /// 查找到的服务器和根目录；改用包含该文件的运行中服务器时为该服务器。
    server: Result<ServerKey, String>,
    /// 工具链固定文件的散列。外层空值表示读取受阻，内层空值表示未找到文件。
    pin: Option<Option<u64>>,
    /// 改用包含该文件的运行中服务器之前查找到的服务器；未改用时为 `None`。
    own: Option<ServerKey>,
}

/// 一份已向服务器登记的文档。
struct Sent {
    /// 序列化后发送的文档 URI。
    uri: String,
    /// 当前服务器使用的协议版本号。
    version: i32,
    /// 最后排入同步队列的文档版本。
    revision: u64,
    /// 最近诊断中的错误和警告数。
    counts: (usize, usize),
}

/// 本窗口与一个服务器之间的状态。
#[derive(Default)]
struct Session {
    /// 已经发送打开通知或登记同步的文档。
    documents: HashMap<DocumentId, Sent>,
    /// 按类别或请求编号保留尚未处理的查询。
    requests: HashMap<features::Lane, features::Pending>,
}

/// 当前窗口的文档查找记录、与各服务器的会话及语言功能的界面状态。
#[derive(Default)]
pub(crate) struct Manager {
    /// 本窗口与各服务器之间的文档关联和查询。
    sessions: HashMap<ServerKey, Session>,
    /// 各文档最近一次查找的结果。
    probes: HashMap<DocumentId, Probe>,
    /// 正在查找的文档身份，避免重复提交后台任务。
    pending: HashMap<DocumentId, (PathBuf, &'static str)>,
    /// 同一文件已由另一个窗口向服务器打开、因而未关联的文档。每次同步文档时重建。
    elsewhere: std::collections::HashSet<DocumentId>,
    /// 上一次为它查找服务器的活动文档。
    active: Option<DocumentId>,
    /// 打开问题菜单时固定的条目。
    problems: Vec<commands::Problem>,
    /// 超过菜单上限而未列出的诊断条数。
    problems_hidden: usize,
    /// 设置页中各语言服务器命令的检查结果。
    checks: settings::ServerChecks,
    /// 鼠标或光标处的语言说明。
    hover: hover::HoverState,
    /// 悬停说明、签名帮助与诊断卡片共用的说明排版缓存。
    tip: std::cell::RefCell<hover::TipLayout>,
    /// 语言提示卡片的滚动位置与选区。
    tips: tip::TipView,
    /// 当前调用的签名帮助。
    signature: signature::SignatureState,
    /// 语言服务器的补全查询及候选。
    completion: completion::CompletionState,
    /// 光标处可执行的代码操作。
    actions: actions::Actions,
    /// 诊断卡片的缓存及其位置上的代码操作。
    card: card::CardState,
    /// 正在就地重命名的符号。
    rename: Option<rename::Renaming>,
    /// 语义标记的查询和文档缓存。
    semantic: semantic::Semantic,
    /// 供符号列表、大纲与粘滞滚动共用的缓存。
    symbols: symbols::Symbols,
    /// 用户从状态栏要求显示启用提示的服务器，提示不受本项目不再询问的限制。
    requested: Option<ServerKey>,
    /// 正在后台读取预览行的定义或引用列表。
    previews: Option<navigation::PlacePreviews>,
}

impl Manager {
    /// 返回该文档查找到的服务器。
    fn key(&self, id: DocumentId) -> Option<&ServerKey> {
        self.probes.get(&id)?.server.as_ref().ok()
    }

    /// 返回该文档自己查找到的服务器，改用包含它的服务器时也返回原来的服务器。
    fn own_key(&self, id: DocumentId) -> Option<&ServerKey> {
        let probe = self.probes.get(&id)?;
        probe.own.as_ref().or(probe.server.as_ref().ok())
    }
}

impl App {
    /// 语言服务器模块是否开启，默认关闭。关闭时不查找服务器，也不给出启用提示和状态栏项。
    pub(crate) fn lsp_enabled(&self) -> bool {
        self.config.lsp_enabled.unwrap_or(false)
    }

    /// 按语言和配置查找命令，并在后台探测项目根目录。
    pub(in crate::app) fn probe_lsp(&mut self, id: DocumentId, start: bool) {
        if !self.lsp_enabled() {
            return;
        }
        let Some(doc) = self.editor.document(id).filter(|doc| doc.supports_lsp()) else {
            return;
        };
        let language = doc.highlighter.language().id;
        let configured = self.config.lsp_commands.get(language);
        if configured.is_none() && winc_lsp::servers_for(language).next().is_none() {
            return;
        }
        let Some(path) = doc.path.as_ref() else {
            return;
        };
        let folder = self.editor.root();
        if !start
            && self.lsp.probes.get(&id).is_some_and(|p| {
                &p.path == path
                    && p.language == language
                    && p.folder.as_deref() == folder
                    && p.configured.as_ref() == configured
            })
        {
            return;
        }
        if !start
            && self
                .lsp
                .pending
                .get(&id)
                .is_some_and(|p| &p.0 == path && p.1 == language)
        {
            return;
        }
        let configured = configured.cloned();
        let path = path.clone();
        let folder = folder.map(PathBuf::from);
        self.lsp.pending.insert(id, (path.clone(), language));
        let shell = self.format.formatter.shell().clone();
        let work = move || {
            let homes = home_spellings(winc_editor::wsl::home_dir(&path));
            let mut pin = None;
            let server = winc_lsp::root_for(&path, language, folder.as_deref(), &homes)
                .ok_or_else(|| t!("lsp-unavailable").to_owned())
                .and_then(|root| {
                    let command = shell
                        .lsp_command(language, &root, configured.as_deref())
                        .map_err(|error| error.to_string())?;
                    pin = toolchain_pin(&root, &homes);
                    Ok(ServerKey {
                        root,
                        program: PathBuf::from(command.get_program()),
                        args: command.get_args().map(OsString::from).collect(),
                    })
                });
            Probe {
                id,
                path,
                language,
                folder,
                configured,
                start,
                server,
                pin,
                own: None,
            }
        };
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn(move || {
                let _ = proxy.send_event(UserEvent::LspTask(Box::new(Background::Probe(work()))));
            });
        } else {
            self.lsp_probed(work());
        }
    }

    /// 接收后台查找结果。文档、语言和配置均未改变时才使用。
    pub(in crate::app) fn lsp_probed(&mut self, probe: Probe) {
        let id = probe.id;
        if self
            .lsp
            .pending
            .get(&id)
            .is_some_and(|p| p.0 == probe.path && p.1 == probe.language)
        {
            self.lsp.pending.remove(&id);
        }
        let matches = self.editor.document(id).is_some_and(|doc| {
            doc.path.as_ref() == Some(&probe.path)
                && doc.highlighter.language().id == probe.language
                && doc.supports_lsp()
        });
        if !matches
            || !self.lsp_enabled()
            || probe.folder.as_deref() != self.editor.root()
            || probe.configured.as_ref() != self.config.lsp_commands.get(probe.language)
        {
            return;
        }
        let start = probe.start;
        self.lsp.probes.insert(id, probe);
        self.link_lsp_probes();
        if start {
            self.lsp_start_found(id);
        } else if let Some(key) = self.lsp.key(id).cloned() {
            if self.auto_starts_lsp(&key) {
                self.start_lsp(key);
            } else {
                self.offer_lsp(key);
            }
        }
        self.sync_lsp_documents();
        self.request_redraw();
    }

    /// 查找到的服务器尚未运行时，文档改用命令相同、根目录包含该文件的运行中服务器（见
    /// [`Hub`] 的 `containing`），记下原来的服务器，并把本窗口记为该服务器的使用者。
    ///
    /// 运行中的服务器已由用户启用；文档自己的项目设为不再询问时不改用，已改用的回到原来的
    /// 服务器。只比较路径，不访问磁盘。
    fn link_lsp_probes(&mut self) {
        let owner = self.lsp_owner();
        let hub = self.lsp_hub();
        let mut hub = hub.borrow_mut();
        let ignored = &self.state.lsp_ignored;
        for probe in self.lsp.probes.values_mut() {
            if let Some(own) = probe.own.take_if(|own| ignored.contains(&own.root)) {
                probe.server = Ok(own);
                continue;
            }
            let Ok(key) = &mut probe.server else { continue };
            let own = probe.own.as_ref().unwrap_or(key);
            if ignored.contains(&own.root) {
                continue;
            }
            if let Some(running) = hub.containing(own, &probe.path, probe.pin) {
                if running != *key {
                    let previous = std::mem::replace(key, running);
                    if probe.own.is_none() {
                        probe.own = Some(previous);
                    }
                }
                hub.join(key, owner);
            } else if let Some(own) = probe.own.take() {
                *key = own;
            }
        }
    }

    /// 改用 `key` 的文档回到各自查找到的服务器：`key` 停止或退出后，状态和启用提示针对文档
    /// 自己的服务器；`key` 再次运行时由 [`Self::link_lsp_probes`] 重新改用。
    fn unlink_lsp_probes(&mut self, key: &ServerKey) {
        for probe in self.lsp.probes.values_mut() {
            if probe.server.as_ref().ok() == Some(key)
                && let Some(own) = probe.own.take()
            {
                probe.server = Ok(own);
            }
        }
    }

    /// 接受启用提示，文档仍在窗口中时启动所列服务器。
    pub(in crate::app) fn enable_lsp(&mut self, key: ServerKey) {
        let present = self
            .editor
            .documents
            .iter()
            .any(|doc| doc.supports_lsp() && self.lsp.key(doc.id) == Some(&key));
        if present {
            self.approve_lsp(&key);
            self.start_lsp(key);
        }
    }

    /// 返回进程内各窗口共用的服务器进程及其状态。
    pub(super) fn lsp_hub(&self) -> Rc<RefCell<Hub>> {
        Rc::clone(&self.link.shared.lsp)
    }

    /// 返回本窗口在 [`Hub`] 中的标识。
    pub(super) fn lsp_owner(&self) -> Owner {
        self.link.key
    }

    /// 启动指定会话。运行中的会话保持原状，语言服务器模块关闭时不启动。
    fn start_lsp(&mut self, key: ServerKey) {
        if !self.lsp_enabled() {
            return;
        }
        let pin = self
            .lsp
            .probes
            .values()
            .find(|probe| probe.own.as_ref().or(probe.server.as_ref().ok()) == Some(&key))
            .and_then(|probe| probe.pin);
        let launch = hub::Launch {
            pin,
            shell: self.format.formatter.shell().clone(),
            proxy: self.link.proxy.clone(),
        };
        let result = (self.lsp_hub().borrow_mut()).start(&key, self.lsp_owner(), launch);
        if let Err(error) = result {
            self.notify(
                crate::app::NoticeKind::Error,
                t!("lsp-start-failed", error = error.as_str()),
            );
        }
        self.lsp_documents_changed();
        self.request_redraw();
    }

    /// 解除文档关联并开始关闭握手。重新启动等旧进程退出后执行。
    ///
    /// 服务器由各窗口共用，使用它的其他窗口同样解除关联。
    pub(super) fn stop_lsp(&mut self, key: &ServerKey, restart: bool) {
        let start = (self.lsp_hub().borrow_mut()).stop(key, self.lsp_owner(), restart);
        if start {
            self.start_lsp(key.clone());
            return;
        }
        self.receive_lsp();
        self.request_redraw();
    }

    /// 清除各文档的查找结果，之后的查找重新判断是否启动或询问。
    #[cfg(all(test, unix))]
    pub(in crate::app) fn forget_lsp_probes(&mut self) {
        self.lsp.probes.clear();
    }

    /// 返回该文档最近一次查找到的服务器。
    #[cfg(all(test, unix))]
    pub(in crate::app) fn lsp_probed_server(&self, id: DocumentId) -> Option<&ServerKey> {
        self.lsp.key(id)
    }

    /// 是否有服务器在运行或进行关闭握手。
    pub(crate) fn lsp_running(&self) -> bool {
        self.link.shared.lsp.borrow().running()
    }

    /// 窗口关闭时解除全部文档关联，不再使用各服务器；其他窗口仍在使用的服务器继续运行。
    pub(crate) fn leave_lsp(&mut self) {
        self.lsp_hub().borrow_mut().leave(self.lsp_owner());
        self.lsp.probes.clear();
        self.lsp.pending.clear();
        let sessions = std::mem::take(&mut self.lsp.sessions);
        for (id, _) in sessions.into_values().flat_map(|session| session.documents) {
            if let Some(doc) = self.editor.document_mut(id) {
                doc.detach_lsp();
            }
            self.forget_lsp_features(id);
        }
        self.close_lsp_problems();
    }

    /// 关闭全部服务器，包括其他窗口使用的。事件循环继续处理各进程的退出事件。
    pub(crate) fn stop_all_lsp(&mut self) {
        if !self.lsp_running() {
            return;
        }
        (self.lsp_hub().borrow_mut()).stop_all();
        self.receive_lsp();
        self.request_redraw();
    }

    /// 在读取完成时查找该文档的服务器。
    pub(in crate::app) fn lsp_opened(&mut self, id: DocumentId) {
        if self.link.proxy.is_some() || self.lsp_running() {
            self.probe_lsp(id, false);
        }
    }

    /// 处理文件更名、关闭等结构变化。只在有进程时遍历已打开的文档。
    pub(in crate::app) fn lsp_documents_changed(&mut self) {
        self.lsp
            .probes
            .retain(|id, _| self.editor.index_of(*id).is_some());
        self.lsp
            .pending
            .retain(|id, _| self.editor.index_of(*id).is_some());
        if !self.lsp_running() {
            return;
        }
        self.sync_lsp_documents();
        let ids: Vec<_> = self.editor.documents.iter().map(|doc| doc.id).collect();
        for id in ids {
            self.probe_lsp(id, false);
        }
    }

    /// 绘制前同步正在编辑的文档。其余文档在后台读取和批量修改完成时同步。
    pub(in crate::app) fn track_lsp(&mut self) {
        let active = self.editor.active().map(|doc| doc.id);
        let changed = std::mem::replace(&mut self.lsp.active, active) != active;
        let Some(id) = active else { return };
        let hub = self.lsp_hub();
        let running = hub.borrow().running();
        if changed || running {
            self.lsp_opened(id);
        }
        if !running {
            return;
        }
        let Some(probe) = self.lsp.probes.get(&id) else {
            return;
        };
        let Ok(key) = &probe.server else { return };
        let mut hub = hub.borrow_mut();
        let Some(server) = hub.get(key).filter(|s| s.live() && s.caps.is_some()) else {
            return;
        };
        let Some(client) = &server.client else { return };
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let session = self.lsp.sessions.entry(key.clone()).or_default();
        if doc.path.as_ref() != Some(&probe.path)
            || doc.highlighter.language().id != probe.language
            || !doc.supports_lsp()
        {
            if let Some(sent) = session.documents.remove(&id) {
                doc.detach_lsp();
                let requests = session.requests.extract_if(|_, pending| pending.doc == id);
                let ids: Vec<_> = requests.map(|(_, pending)| pending.id).collect();
                let key = key.clone();
                for request in ids {
                    hub.cancel(&key, request);
                }
                hub.close(&key, &sent.uri, self.link.key);
                drop(hub);
                self.forget_lsp_features(id);
            }
            return;
        }
        // 临时编辑（就地重命名）的修改不发给服务器，结束时连同撤回一并发送。
        if let Some(sent) = session.documents.get_mut(&id)
            && doc.revision != sent.revision
            && !doc.in_provisional()
        {
            send_changes(client, doc, sent);
        } else if !doc.lsp_attached() && !self.lsp.elsewhere.contains(&id) {
            drop(hub);
            self.sync_lsp_documents();
        }
    }

    /// 关联同根目录下已读取的文档，解除已关闭、更名或换语言的文档。
    pub(in crate::app) fn sync_lsp_documents(&mut self) {
        let hub = self.lsp_hub();
        if !self.lsp_enabled() || !hub.borrow().running() {
            self.lsp.elsewhere.clear();
            return;
        }
        self.link_lsp_probes();
        let mut hub = hub.borrow_mut();
        let owner = self.link.key;
        let mut elsewhere = std::collections::HashSet::new();
        let mut detached = Vec::new();
        let probes = &self.lsp.probes;
        let config = &self.config.lsp_commands;
        let folder = self.editor.root().map(PathBuf::from);
        let keys: Vec<_> = (hub.servers())
            .filter(|(_, server)| server.live() && server.caps.is_some())
            .map(|(key, server)| (key.clone(), server.caps.clone()))
            .collect();
        let belongs = |key: &ServerKey, doc: &Document| {
            let Some(probe) = probes.get(&doc.id) else {
                return false;
            };
            probe.server.as_ref().ok() == Some(key)
                && doc.path.as_ref() == Some(&probe.path)
                && doc.highlighter.language().id == probe.language
                && probe.configured.as_ref() == config.get(probe.language)
                && probe.folder == folder
                && doc.supports_lsp()
        };
        // 关闭原有目录中的文档后再向新目录打开，以免同一个 URI 被重复登记。
        for (key, session) in &mut self.lsp.sessions {
            let removed: Vec<_> = session
                .documents
                .extract_if(|id, _| {
                    !self
                        .editor
                        .document(*id)
                        .is_some_and(|doc| belongs(key, doc))
                })
                .collect();
            for (id, sent) in removed {
                detached.push(id);
                for (_, pending) in session.requests.extract_if(|_, pending| pending.doc == id) {
                    hub.cancel(key, pending.id);
                }
                hub.close(key, &sent.uri, owner);
                if let Some(doc) = self.editor.document_mut(id) {
                    doc.detach_lsp();
                }
            }
        }
        for (key, caps) in keys {
            let Some(caps) = caps else { continue };
            let belongs = |doc: &Document| belongs(&key, doc);
            if !self.editor.documents.iter().any(belongs) {
                continue;
            }
            hub.join(&key, owner);
            let session = self.lsp.sessions.entry(key.clone()).or_default();
            for doc in self.editor.documents.iter_mut().filter(|doc| belongs(doc)) {
                if let Some(sent) = session.documents.get_mut(&doc.id)
                    && doc.lsp_attached()
                {
                    if doc.revision != sent.revision
                        && !doc.in_provisional()
                        && let Some(client) = hub.get(&key).and_then(|s| s.client.as_ref())
                    {
                        send_changes(client, doc, sent);
                    }
                    continue;
                }
                let Some(path) = &doc.path else { continue };
                let Some(uri) = winc_lsp::file_uri(path) else {
                    continue;
                };
                if hub.owner(&key, &uri).is_some_and(|o| o != (owner, doc.id)) {
                    elsewhere.insert(doc.id);
                    continue;
                }
                let language =
                    winc_lsp::language_id(doc.highlighter.language().id, path).to_owned();
                if let Some(text) = doc.attach_lsp(caps.encoding, caps.sync.change) {
                    hub.open(&key, (owner, doc.id), uri.clone(), language, text);
                    let sent = Sent {
                        uri,
                        version: 1,
                        revision: doc.revision,
                        counts: (0, 0),
                    };
                    session.documents.insert(doc.id, sent);
                }
            }
        }
        drop(hub);
        self.lsp.elsewhere = elsewhere;
        for id in detached {
            self.forget_lsp_features(id);
        }
    }

    /// 在保存通知之前同步该文档已捕获的改动。
    pub(in crate::app) fn lsp_saved(&mut self, id: DocumentId) {
        if !self.lsp_running() {
            return;
        }
        self.sync_lsp_documents();
        let Some(key) = self.lsp.key(id) else {
            return;
        };
        let hub = self.link.shared.lsp.borrow();
        let Some(server) = hub.get(key) else {
            return;
        };
        let sent = self
            .lsp
            .sessions
            .get(key)
            .and_then(|s| s.documents.get(&id));
        if let (Some(client), Some(sent), Some(doc)) =
            (&server.client, sent, self.editor.document(id))
        {
            let text = server
                .caps
                .as_ref()
                .and_then(|caps| caps.sync.save)
                .filter(|include| *include)
                .and_then(|_| doc.text().rope().cloned());
            client.did_save(sent.uri.clone(), text);
        }
    }

    /// 取出各服务器的协议事件并处理交给本窗口的部分；`wake` 为空时处理全部服务器。
    pub(in crate::app) fn poll_lsp(&mut self, wake: Option<u64>) {
        let hub = self.lsp_hub();
        if hub.borrow().running() {
            hub.borrow_mut().drain(wake);
        }
        self.receive_lsp();
    }

    /// 处理交给本窗口的服务器事件。文档只采用与当前版本相符的诊断。
    pub(crate) fn receive_lsp(&mut self) {
        let hub = self.lsp_hub();
        let mail = hub.borrow_mut().take(self.lsp_owner());
        if mail.is_empty() {
            return;
        }
        let mut redraw = false;
        let mut responses = Vec::new();
        let mut edits = Vec::new();
        let mut detached = Vec::new();
        let mut exited = false;
        let visible: Vec<_> = self
            .editor
            .panes
            .others
            .iter()
            .filter_map(|pane| pane.active)
            .chain(self.editor.active().map(|doc| doc.id))
            .collect();
        let active = self
            .editor
            .active()
            .and_then(|doc| self.lsp.key(doc.id))
            .cloned();
        for delivery in mail {
            match delivery {
                Delivery::Changed(key) => redraw |= active.as_ref() == Some(&key),
                Delivery::Detached(key) => {
                    exited = true;
                    self.unlink_lsp_probes(&key);
                    let Some(session) = self.lsp.sessions.remove(&key) else {
                        continue;
                    };
                    for (id, _) in session.documents {
                        redraw |= visible.contains(&id);
                        detached.push(id);
                        if let Some(doc) = self.editor.document_mut(id) {
                            doc.detach_lsp();
                        }
                    }
                    redraw |= active.as_ref() == Some(&key);
                }
                Delivery::Diagnostics(key, diagnostics) => {
                    if !hub.borrow().uses(&key, self.lsp_owner()) {
                        continue;
                    }
                    let session = self.lsp.sessions.entry(key.clone()).or_default();
                    let (id, keep) = take_diagnostics(session, &mut self.editor, &diagnostics);
                    redraw |= id.is_some_and(|id| visible.contains(&id));
                    if keep && let Some(server) = hub.borrow_mut().get_mut(&key) {
                        server
                            .diagnostics
                            .insert(diagnostics.uri.clone(), diagnostics);
                    }
                }
                Delivery::Response {
                    key,
                    wake,
                    id,
                    uri,
                    revision,
                    result,
                } => {
                    let Some(session) = self.lsp.sessions.get_mut(&key) else {
                        continue;
                    };
                    let lane = (session.requests.iter())
                        .find_map(|(&lane, pending)| (pending.id == id).then_some(lane));
                    if let Some(pending) = lane.and_then(|lane| session.requests.remove(&lane))
                        && hub
                            .borrow()
                            .get(&key)
                            .is_some_and(|server| server.live() && server.wake == wake)
                        && revision == pending.revision
                        && (session.documents.get(&pending.doc)).is_some_and(|s| s.uri == uri)
                    {
                        responses.push((wake, pending, result));
                    }
                }
                Delivery::ApplyEdit {
                    key,
                    wake,
                    ticket,
                    edit,
                } => edits.push((key, wake, ticket, edit)),
                Delivery::SemanticRefresh(key) => {
                    let docs: Vec<_> = (self.lsp.sessions.get(&key))
                        .map(|session| session.documents.keys().copied().collect())
                        .unwrap_or_default();
                    self.refresh_semantic(&docs);
                }
                Delivery::Failed(error) => self.notify(
                    crate::app::NoticeKind::Error,
                    t!("lsp-start-failed", error = error.as_str()),
                ),
            }
        }
        for id in detached {
            self.forget_lsp_features(id);
        }
        if exited {
            self.close_lsp_problems();
        }
        // 服务器发起的编辑先于同步处理：尚未发送的修改说明编辑依据的是旧文本，据此拒绝。
        for (key, wake, ticket, edit) in edits {
            self.apply_lsp_workspace(key, wake, edit, workspace::AfterEdit::Reply(ticket));
        }
        self.sync_lsp_documents();
        for (wake, pending, result) in responses {
            if let Some(key) = self.lsp.key(pending.doc)
                && hub
                    .borrow()
                    .get(key)
                    .is_some_and(|server| server.live() && server.wake == wake)
            {
                self.lsp_response(wake, pending, result);
            }
        }
        if redraw {
            self.request_redraw();
        }
    }
}

/// 采用与文档当前版本相符的诊断，返回诊断已更新的已打开文档，以及诊断是否应进入问题缓存。
///
/// 带版本且与已发送版本不符，或文档在已发送版本之后已经修改的诊断整条忽略。
fn take_diagnostics(
    session: &mut Session,
    editor: &mut winc_editor::Editor,
    diagnostics: &Diagnostics,
) -> (Option<DocumentId>, bool) {
    let Some((&id, sent)) = (session.documents.iter_mut()).find(|(_, s)| s.uri == diagnostics.uri)
    else {
        return (None, true);
    };
    if diagnostics
        .version
        .is_some_and(|version| version != sent.version)
    {
        return (None, false);
    }
    let Some(doc) = editor.document_mut(id) else {
        return (None, true);
    };
    if !doc.set_lsp_diagnostics(sent.revision, diagnostics.items.clone()) {
        return (None, false);
    }
    sent.counts = counts(diagnostics);
    (Some(id), true)
}

/// 按进度通知更新活动任务，最近更新的任务移到末尾。
fn track_progress(
    tasks: &mut Vec<(ProgressToken, String, Option<u32>)>,
    progress: winc_lsp::Progress,
) {
    let token = progress.token;
    let i = tasks.iter().position(|entry| entry.0 == token);
    match progress.value {
        ProgressValue::Begin {
            title, percentage, ..
        } => {
            if let Some(i) = i {
                tasks.remove(i);
            }
            tasks.push((token, title, percentage));
        }
        ProgressValue::Report { percentage, .. } => {
            if let Some(i) = i {
                let mut entry = tasks.remove(i);
                if percentage.is_some() {
                    entry.2 = percentage;
                }
                tasks.push(entry);
            }
        }
        ProgressValue::End { .. } => {
            if let Some(i) = i {
                tasks.remove(i);
            }
        }
    }
}

/// 保留最近的协议日志条数（条，100）。
///
/// 日志窗口需要保留运行问题的上下文，限制条数避免反复输出时持续堆积。
const LOG_LINES: usize = 100;

/// 统计发布中的错误与警告，供状态栏直接读取。
fn counts(diagnostics: &Diagnostics) -> (usize, usize) {
    diagnostics
        .items
        .iter()
        .fold((0, 0), |(errors, warnings), item| match item.severity {
            Some(winc_lsp::Severity::Error) => (errors + 1, warnings),
            Some(winc_lsp::Severity::Warning) => (errors, warnings + 1),
            _ => (errors, warnings),
        })
}

/// 发送一组编辑，并记住与协议版本对应的编辑器版本。
fn send_changes(client: &Client, doc: &mut Document, sent: &mut Sent) {
    if let Some(changes) = doc.drain_lsp_changes() {
        if matches!(&changes, winc_lsp::DocumentChanges::Full(_))
            && sent.counts != (0, 0)
            && doc.lsp_diagnostics(0..usize::MAX).next().is_none()
        {
            sent.counts = (0, 0);
        }
        sent.version = sent.version.saturating_add(1);
        client.did_change(sent.uri.clone(), sent.version, changes);
    }
    sent.revision = doc.revision;
}

/// 返回用户主目录 `home` 的各种写法：原样的，以及解析符号链接后不同于它的真实路径。
///
/// 文档路径可能沿用符号链接的写法，也可能是真实路径，两种都要能识别为主目录。会访问磁盘，
/// 应在后台线程调用。
fn home_spellings(home: Option<PathBuf>) -> Vec<PathBuf> {
    let Some(home) = home else {
        return Vec::new();
    };
    let real = winc_config::files::canonicalize(&home).ok();
    let real = real.filter(|real| *real != home);
    std::iter::once(home).chain(real).collect()
}

/// 沿项目父目录查找最近的工具链固定文件。超出读取上限或访问失败时禁止跨目录共用。
fn toolchain_pin(root: &std::path::Path, homes: &[PathBuf]) -> Option<Option<u64>> {
    use std::hash::{Hash, Hasher};

    const MARKERS: &[&str] = &[
        "rust-toolchain.toml",
        "rust-toolchain",
        ".tool-versions",
        "mise.toml",
        ".mise.toml",
    ];
    for dir in root
        .ancestors()
        .take_while(|dir| !homes.iter().any(|home| home.starts_with(dir)))
    {
        for name in MARKERS {
            match winc_backend::fs::read_range(dir.join(name), 0, 64 * 1024) {
                Ok((bytes, true)) => {
                    let mut hasher = std::hash::DefaultHasher::new();
                    bytes.hash(&mut hasher);
                    return Some(Some(hasher.finish()));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                _ => return None,
            }
        }
    }
    Some(None)
}

/// 需要回到界面线程处理的语言服务器后台结果。
#[derive(Debug)]
pub enum Background {
    /// 文档的服务器查找结果。
    Probe(Probe),
    /// 设置页中一条服务器命令的检查结果。
    Checked(settings::Checked),
    /// 后台读取完毕的工作区编辑。
    Workspace(workspace::WorkspaceResult),
    /// 已从协议列换算为字符列的语义标记。
    Semantic(semantic::SemanticResult),
}

#[cfg(all(test, unix))]
mod tests;
