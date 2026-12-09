//! 外部 coding agent 的连接。
//!
//! 目前实现 Claude Code 的 IDE 协议：把当前编辑区的文件、光标、选区和选中文本实时发给 CLI。
//! CLI 通过 `~/.claude/ide/<port>.lock` 找到本窗口的服务（见 `winc-agent`），内置终端以
//! `CLAUDE_CODE_SSE_PORT` 指向同一个端口。这里整理协议需要的 0-based 行列；选中文本超过复制
//! 上限时留空，由 CLI 按路径和行号自己读文件。

use std::path::{Path, PathBuf};

use winc_core::Lines;
use winc_editor::DocumentId;

use crate::app::App;

/// 通过通知发送的选中文本上限（64 KiB）；更大的选区只发路径和行号，CLI 自己读文件。
const MAX_SELECTION_TEXT: u64 = 64 << 10;

/// 一个窗口的 agent 连接状态。
pub(in crate::app) struct Agent {
    /// 本地 WebSocket 服务和 lock 文件。
    server: winc_agent::Server,
    /// 上一次发出的选区标识；相同就不重复发送。
    last: Option<Key>,
    /// 写进 lock 文件的工作区目录。
    folders: Vec<PathBuf>,
}

/// 选区是否变化的标识。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    /// 文档标识。
    id: DocumentId,
    /// 文档版本号；内容变化时光标位置可能不变，但行号仍以这一版为准。
    revision: u64,
    /// 选区起点（字符偏移）。
    from: usize,
    /// 选区终点（字符偏移）。
    to: usize,
}

impl Agent {
    /// 启动服务；无法启动时返回 `None`，不影响编辑器。
    pub(in crate::app) fn new(folders: Vec<PathBuf>) -> Option<Self> {
        let server = match winc_agent::Server::start(folders.clone()) {
            Ok(server) => server,
            Err(error) => {
                eprintln!("winc: coding agent 连接未启动：{error}");
                return None;
            }
        };
        Some(Self {
            server,
            last: None,
            folders,
        })
    }

    /// 内置终端要连接的本地端口。
    pub(in crate::app) fn port(&self) -> u16 {
        self.server.port()
    }

    /// 工作区目录变化时重写 lock 文件。
    pub(in crate::app) fn set_folders(&mut self, folders: Vec<PathBuf>) {
        if folders != self.folders {
            self.server.set_folders(folders.clone());
            self.folders = folders;
        }
    }
}

impl App {
    /// 外部 coding agent 模块是否开启，默认关闭。关闭时没有本地服务，也不注入终端端口。
    pub(crate) fn agent_enabled(&self) -> bool {
        self.config.agent_enabled.unwrap_or(false)
    }

    /// 开关外部 coding agent 模块后更新本窗口：开启时启动服务并补发当前选区，关闭时停止服务并删除
    /// lock 文件。测试中没有事件循环，不启动本机服务。
    pub(in crate::app) fn agent_module_changed(&mut self) {
        if self.agent_enabled() {
            if self.agent.is_none() && self.link.proxy.is_some() {
                let folders = self
                    .editor
                    .workspace
                    .as_ref()
                    .map(|workspace| workspace.folders().map(Path::to_path_buf).collect())
                    .unwrap_or_default();
                self.agent = Agent::new(folders);
            }
            self.update_agent_folders();
            self.publish_agent_selection();
            self.request_redraw();
            return;
        }
        self.agent = None;
        self.request_redraw();
    }

    /// 把活动文档的文件、光标、选区和选中文本发给 Claude Code CLI。
    pub(in crate::app) fn publish_agent_selection(&mut self) {
        let Some(agent) = &mut self.agent else {
            return;
        };
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.edits_text() {
            return;
        }
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        // CLI 在本机运行，远端路径它读不到。
        if winc_backend::is_remote(path) {
            return;
        }
        let key = Key {
            id: doc.id,
            revision: doc.revision,
            from: doc.selection.from(),
            to: doc.selection.to(),
        };
        if agent.last == Some(key) {
            return;
        }
        let content = doc.text();
        let (from, to) = (doc.selection.from(), doc.selection.to());
        let start = content.pos_to_line_col(from);
        let end = content.pos_to_line_col(to);
        let selected = match (from < to, content.byte_len(from, to) > MAX_SELECTION_TEXT) {
            (true, false) => doc.text_range(from, to).unwrap_or_default(),
            _ => String::new(),
        };
        agent.last = Some(key);
        agent.server.set_selection(winc_agent::Selection {
            text: selected,
            file_path: path.to_string_lossy().into_owned(),
            file_url: winc_lsp::file_uri(path).unwrap_or_default(),
            start,
            end,
            is_empty: doc.selection.is_empty(),
        });
    }

    /// 工作区目录变化后更新 lock 文件。
    pub(in crate::app) fn update_agent_folders(&mut self) {
        let Some(agent) = &mut self.agent else {
            return;
        };
        let folders = self
            .editor
            .workspace
            .as_ref()
            .map(|workspace| workspace.folders().map(Path::to_path_buf).collect())
            .unwrap_or_default();
        agent.set_folders(folders);
    }

    /// 内置终端要连接的本地端口；agent 连接未启动时为 `None`。
    pub(in crate::app) fn agent_port(&self) -> Option<u16> {
        self.agent.as_ref().map(Agent::port)
    }
}
