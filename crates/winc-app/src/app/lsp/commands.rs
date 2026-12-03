//! 语言服务器的状态文案、菜单和按文件分组的问题列表。

use winc_core::Lines;
use winc_lsp::{Position, PositionEncoding, Severity};

use crate::app::input::context_menu::{MenuButton, MenuCommand, MenuEntry, MenuLabel, MenuTarget};
use crate::app::status::breadcrumb::MENU_TITLE_INSET;

use super::*;

/// 问题菜单最多列出的诊断数（条，200）。
///
/// 菜单每帧为各项生成标签。两行的问题项高 40 逻辑像素，1600 逻辑像素高的窗口约可同时显示
/// 40 项；上限取其 5 倍，滚动浏览仍然足够，同时使每帧的开销有界。
const MENU_PROBLEMS: usize = 200;

/// 打开问题菜单时保存的一条诊断位置。
pub(super) struct Problem {
    /// 本机文件路径。
    path: PathBuf,
    /// 协议位置。
    position: Position,
    /// 当前文档中的字符偏移，文档未打开时为空。
    offset: Option<usize>,
    /// 字符偏移所对应的文档版本。
    revision: Option<u64>,
    /// 服务器协商的位置编码。
    encoding: PositionEncoding,
    /// 诊断说明。
    message: String,
    /// 诊断级别；条数超过上限时先舍去级别低的。
    severity: Option<Severity>,
}

impl App {
    /// 语言服务器模块开启，并且有适用于该语言的内置命令或配置覆盖。
    fn lsp_language(&self, doc: &Document) -> bool {
        let language = doc.highlighter.language().id;
        self.lsp_enabled()
            && (self.config.lsp_commands.contains_key(language)
                || winc_lsp::servers_for(language).next().is_some())
    }

    /// 说明当前文档不适合交给服务器的原因。
    fn lsp_unavailable(&self, doc: &Document) -> &'static str {
        if doc.path.as_deref().is_some_and(winc_backend::is_remote) {
            t!("lsp-local-only")
        } else if doc.is_large() {
            t!("lsp-large-file")
        } else {
            t!("lsp-unavailable")
        }
    }

    /// 返回当前文档的状态栏文案：「名称 · 状态」，尚未确定服务器时名称为「语言服务器」。
    ///
    /// 服务器就绪时只有服务器名称，错误和警告的条数由 [`Self::lsp_counts`] 给出，以图标显示；
    /// 进度的标题和失败的原因见 [`Self::lsp_status_tip`]。
    pub(crate) fn lsp_status(&self) -> Option<String> {
        Some(match self.lsp_state()? {
            LspState::Unavailable => t!("lsp-unavailable-short").to_owned(),
            LspState::Searching => t!("lsp-status-searching").to_owned(),
            LspState::Missing => t!("lsp-status-missing").to_owned(),
            LspState::Idle(None) => t!("lsp-idle").to_owned(),
            LspState::Idle(Some(key)) => t!("lsp-idle-name", server = key.name()),
            LspState::Failed(key, _) => t!("lsp-failed", server = key.name()),
            LspState::Elsewhere(key) => t!("lsp-elsewhere-short", server = key.name()),
            LspState::Stopping(key) => t!("lsp-stopping", server = key.name()),
            LspState::Progress(key, _, Some(percent)) => t!(
                "lsp-progress-percent",
                server = key.name(),
                percent = percent
            ),
            LspState::Progress(key, _, None) => t!("lsp-progress", server = key.name()),
            LspState::Ready(key, _) => key.name(),
            LspState::Starting(key) => t!("lsp-starting", server = key.name()),
        })
    }

    /// 服务器就绪时返回当前文档的错误和警告条数，其他状态为 `None`。
    pub(crate) fn lsp_counts(&self) -> Option<(usize, usize)> {
        match self.lsp_state()? {
            LspState::Ready(_, counts) => Some(counts),
            _ => None,
        }
    }

    /// 返回状态项的悬停提示：状态栏省略的原因、进度标题、诊断条数和失败原因。
    pub(crate) fn lsp_status_tip(&self) -> Option<String> {
        let doc = self.editor.active()?;
        Some(match self.lsp_state()? {
            LspState::Unavailable => self.lsp_unavailable(doc).to_owned(),
            LspState::Missing => match self.lsp.probes.get(&doc.id).map(|p| &p.server) {
                Some(Err(error)) => error.clone(),
                _ => t!("lsp-missing").to_owned(),
            },
            LspState::Failed(key, error) => {
                t!("lsp-failed-reason", server = key.name(), error = error)
            }
            LspState::Elsewhere(_) => t!("lsp-elsewhere").to_owned(),
            LspState::Progress(key, title, Some(percent)) => t!(
                "lsp-progress-title-percent",
                server = key.name(),
                title = title,
                percent = percent
            ),
            LspState::Progress(key, title, None) => {
                t!("lsp-progress-title", server = key.name(), title = title)
            }
            LspState::Ready(key, (errors, warnings)) => t!(
                "lsp-ready",
                server = key.name(),
                errors = errors,
                warnings = warnings
            ),
            _ => self.lsp_status()?,
        })
    }

    /// 返回当前文档的语言服务器状态；当前文档的语言没有可用的服务器时为 `None`。
    fn lsp_state(&self) -> Option<LspState<'_>> {
        let doc = self.editor.active()?;
        if !self.lsp_language(doc) {
            return None;
        }
        // 无事件循环时不自动查找服务器，仅在已有查找记录或正在查找时显示状态项。
        if self.link.proxy.is_none()
            && !self.lsp.pending.contains_key(&doc.id)
            && !self.lsp.probes.contains_key(&doc.id)
        {
            return None;
        }
        if !doc.supports_lsp() {
            return Some(LspState::Unavailable);
        }
        let Some(key) = self.lsp.key(doc.id) else {
            return Some(if self.lsp.pending.contains_key(&doc.id) {
                LspState::Searching
            } else if self.lsp.probes.contains_key(&doc.id) {
                LspState::Missing
            } else {
                LspState::Idle(None)
            });
        };
        let hub = self.link.shared.lsp.borrow();
        let Some(server) = hub.get(key) else {
            return Some(if hub.waiting(key) {
                LspState::Starting(key)
            } else {
                LspState::Idle(Some(key))
            });
        };
        Some(if let Some(error) = &server.error {
            LspState::Failed(key, error.clone())
        } else if server.client.is_none() {
            LspState::Idle(Some(key))
        } else if server.stopping {
            LspState::Stopping(key)
        } else if self.lsp.elsewhere.contains(&doc.id) {
            LspState::Elsewhere(key)
        } else if let Some((_, title, percent)) = server.progress.last() {
            LspState::Progress(key, title.clone(), *percent)
        } else if server.caps.is_some() {
            let sent = self
                .lsp
                .sessions
                .get(key)
                .and_then(|s| s.documents.get(&doc.id));
            LspState::Ready(key, sent.map_or((0, 0), |sent| sent.counts))
        } else {
            LspState::Starting(key)
        })
    }

    /// 构造状态栏菜单或编辑区的启停子菜单。
    ///
    /// 状态栏菜单末尾一组是对本项目的选择：服务器在运行或项目已启用时列出「停用此项目的语言
    /// 服务器」，以及「不再为此项目询问」。
    pub(in crate::app) fn lsp_menu(&self, id: DocumentId, full: bool) -> Vec<MenuEntry> {
        let Some(doc) = self
            .editor
            .document(id)
            .filter(|doc| self.lsp_language(doc))
        else {
            return Vec::new();
        };
        let key = self.lsp.key(id);
        let hub = self.link.shared.lsp.borrow();
        let server = key.and_then(|key| hub.get(key));
        let running = server.is_some_and(|s| s.client.is_some() && !s.stopping);
        let waiting = key.is_some_and(|key| hub.waiting(key));
        let failed = server.is_some_and(|s| s.error.is_some());
        let logged = server.is_some();
        drop(hub);
        let eligible = doc.supports_lsp();
        let mut entries = vec![
            MenuEntry::Item(
                MenuCommand::LspStart,
                eligible && !running && !waiting && !failed,
            ),
            MenuEntry::Item(MenuCommand::LspStop, running || waiting),
            MenuEntry::Item(MenuCommand::LspRestart, eligible && (running || failed)),
        ];
        if full {
            entries.extend([
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::LspLog, logged),
                MenuEntry::Item(MenuCommand::LspProblems, self.lsp_running()),
                MenuEntry::Separator,
            ]);
            // 已启用的项目不会再询问：此时提供停用，未启用时提供不再询问。
            if running || waiting || self.lsp_approved(id) {
                entries.push(MenuEntry::Item(MenuCommand::LspRevoke, true));
            } else {
                entries.push(MenuEntry::Item(MenuCommand::LspSilence, key.is_some()));
            }
            entries
        } else if eligible {
            vec![MenuEntry::Submenu(t!("lsp-menu").into(), entries)]
        } else {
            Vec::new()
        }
    }

    /// 执行语言服务器菜单命令。其余命令仍由原调用方处理。
    pub(in crate::app) fn run_lsp_command(&mut self, command: MenuCommand, id: DocumentId) -> bool {
        let key = self.lsp.key(id).cloned();
        match command {
            MenuCommand::LspStart => self.probe_lsp(id, true),
            MenuCommand::LspStop | MenuCommand::LspRestart => {
                if let Some(key) = key {
                    self.stop_lsp(&key, command == MenuCommand::LspRestart);
                }
            }
            MenuCommand::LspLog => {
                if let Some(key) = key {
                    self.show_lsp_log(&key);
                }
            }
            MenuCommand::LspProblems => self.open_lsp_problems(),
            MenuCommand::LspRevoke => self.revoke_lsp(id),
            MenuCommand::LspSilence => {
                if let Some(key) = self.lsp.own_key(id).cloned() {
                    self.silence_lsp(key);
                    self.sync_lsp_documents();
                }
            }
            _ => return false,
        }
        true
    }

    /// 用新的查找结果启动服务器，找不到命令时显示查找失败的原因。
    pub(super) fn lsp_start_found(&mut self, id: DocumentId) {
        match self.lsp.probes.get(&id).map(|p| &p.server) {
            Some(Ok(key)) => {
                let key = key.clone();
                self.approve_lsp(&key);
                self.start_lsp(key);
            }
            Some(Err(error)) => self.notify(crate::app::NoticeKind::Error, error.clone()),
            None => {}
        }
    }

    /// 将协议日志、标准错误和退出说明放入只读标签。
    fn show_lsp_log(&mut self, key: &ServerKey) {
        let hub = self.lsp_hub();
        let hub = hub.borrow();
        let Some(server) = hub.get(key) else {
            return;
        };
        let mut text = server.log.join("\n");
        let name = if server.shared() {
            t!("lsp-shared-log-name", server = key.name())
        } else {
            t!("lsp-log-name", server = key.name())
        };
        if let Some(client) = &server.client {
            text.push('\n');
            text.push_str(&client.stderr());
        }
        if let Some(error) = &server.error {
            text.push('\n');
            text.push_str(error);
        }
        drop(hub);
        self.editor.show_output(&name, text.trim());
        self.relayout();
        self.request_redraw();
    }

    /// 固定诊断条目并打开问题菜单，菜单结构和行样式与编译问题一致。
    ///
    /// 列出本窗口使用的服务器报告的问题：本窗口关联的文档按当前文本定位，未在任何窗口中打开的
    /// 文件按缓存的诊断列出；其他窗口关联的文件不列出。
    fn open_lsp_problems(&mut self) {
        let mut problems = Vec::new();
        let hub = self.lsp_hub();
        let hub = hub.borrow();
        let owner = self.lsp_owner();
        for (key, server) in hub.servers() {
            let Some(caps) = &server.caps else { continue };
            if server.stopping || !hub.uses(key, owner) {
                continue;
            }
            let documents = self.lsp.sessions.get(key).map(|s| &s.documents);
            for diagnostics in server.diagnostics.values() {
                if server.shared()
                    && !winc_lsp::file_path(&diagnostics.uri)
                        .is_some_and(|path| server.shows_path(key, &path))
                {
                    continue;
                }
                // 其他窗口打开的文件按该窗口中的文本定位，由该窗口列出。
                if hub
                    .owner(key, &diagnostics.uri)
                    .is_some_and(|(o, _)| o != owner)
                {
                    continue;
                }
                // 已打开的文档按发送时的 URI 对应，不比较还原出的路径：路径的写法（符号链接、
                // Windows 的 `\\?\` 前缀）可能与文档记录的不同。
                let open = (documents.into_iter().flatten())
                    .find(|(_, sent)| sent.uri == diagnostics.uri)
                    .and_then(|(&id, _)| self.editor.document(id))
                    .filter(|doc| doc.lsp_attached());
                if let Some((doc, path)) = open.and_then(|doc| Some((doc, doc.path.clone()?))) {
                    for (range, item) in doc.lsp_diagnostics(0..usize::MAX) {
                        problems.push(Problem {
                            path: path.clone(),
                            position: doc
                                .text()
                                .rope()
                                .and_then(|text| caps.encoding.position(text, range.start))
                                .unwrap_or(item.range.start),
                            offset: Some(range.start),
                            revision: Some(doc.revision),
                            encoding: caps.encoding,
                            message: item.message.clone(),
                            severity: item.severity,
                        });
                    }
                } else {
                    let Some(path) = winc_lsp::file_path(&diagnostics.uri)
                        .filter(|path| !winc_backend::is_remote(path))
                    else {
                        continue;
                    };
                    for item in &diagnostics.items {
                        problems.push(Problem {
                            path: path.clone(),
                            position: item.range.start,
                            offset: None,
                            revision: None,
                            encoding: caps.encoding,
                            message: item.message.clone(),
                            severity: item.severity,
                        });
                    }
                }
            }
        }
        drop(hub);
        if problems.len() > MENU_PROBLEMS {
            problems.sort_by_key(|problem| rank(problem.severity));
        }
        self.lsp.problems_hidden = problems.len().saturating_sub(MENU_PROBLEMS);
        problems.truncate(MENU_PROBLEMS);
        problems
            .sort_by(|a, b| (&a.path, a.offset, a.position).cmp(&(&b.path, b.offset, b.position)));
        self.lsp.problems = problems;
        if self.lsp.problems.is_empty() {
            self.flash(t!("lsp-no-problems"));
            return;
        }
        // 与状态栏的其他菜单相同：从状态项弹出，菜单项文字与状态项文字左对齐。
        let item = crate::app::StatusItem::Lsp;
        match self.hits.status.iter().find(|&&(_, i)| i == item) {
            Some(&(rect, _)) => {
                self.open_button_menu(
                    MenuButton::Status(item),
                    MenuTarget::LspProblems,
                    (rect.x - MENU_TITLE_INSET, rect.y),
                );
                self.align_popup(rect.x, None);
            }
            None => {
                let at = (self.layout.editor.right(), self.layout.editor.bottom());
                self.open_context_menu(MenuTarget::LspProblems, at);
            }
        }
    }

    /// 关闭依据服务器诊断打开的问题菜单和诊断说明；服务器停止或退出后诊断不再有效。
    pub(super) fn close_lsp_problems(&mut self) {
        let problems = (self.overlays.context_menu.as_ref())
            .is_some_and(|menu| matches!(menu.target, MenuTarget::LspProblems));
        if problems {
            self.dismiss_popup();
        }
        self.dismiss_lsp_tooltip();
        self.forget_diagnostic_hint();
    }

    /// 在同一菜单中按文件列出诊断。每组第一行是文件名，各诊断可直接点击。
    pub(in crate::app) fn lsp_problem_menu(&self) -> Vec<MenuEntry> {
        let mut menu = Vec::new();
        let mut index = 0;
        for group in self.lsp.problems.chunk_by(|a, b| a.path == b.path) {
            if index != 0 {
                menu.push(MenuEntry::Separator);
            }
            menu.push(MenuEntry::Item(MenuCommand::LspProblemFile(index), false));
            menu.extend(
                (index..index + group.len())
                    .map(|i| MenuEntry::Item(MenuCommand::LspProblem(i), true)),
            );
            index += group.len();
        }
        if self.lsp.problems_hidden > 0 {
            menu.push(MenuEntry::Separator);
            menu.push(MenuEntry::Item(MenuCommand::LspProblemsHidden, false));
        }
        menu
    }

    /// 返回问题菜单末尾说明未列出条数的文字。
    pub(in crate::app) fn lsp_problems_hidden_label(&self) -> MenuLabel {
        MenuLabel::plain(&t!("lsp-problems-hidden", count = self.lsp.problems_hidden))
    }

    /// 返回一组诊断所属的文件名和路径。
    pub(in crate::app) fn lsp_problem_file(&self, i: usize) -> MenuLabel {
        self.lsp.problems.get(i).map_or_else(
            || MenuLabel::plain(""),
            |problem| {
                MenuLabel::plain(&winc_editor::display_path(
                    &problem.path,
                    self.editor.root(),
                ))
            },
        )
    }

    /// 返回问题的说明和行号，沿用编译问题的两行标签。
    pub(in crate::app) fn lsp_problem_label(&self, i: usize) -> MenuLabel {
        let Some(problem) = self.lsp.problems.get(i) else {
            return MenuLabel::plain("");
        };
        MenuLabel {
            title: problem.message.clone(),
            subtitle: Some(t!("lsp-problem-line", line = problem.position.line + 1)),
            tooltip: None,
        }
    }

    /// 打开问题所在的源码并定位到对应的字符。
    pub(in crate::app) fn show_lsp_problem(&mut self, i: usize) {
        let Some(problem) = self.lsp.problems.get(i) else {
            return;
        };
        let path = problem.path.clone();
        let (position, encoding, offset, revision) = (
            problem.position,
            problem.encoding,
            problem.offset,
            problem.revision,
        );
        self.open_path_then(&path, move |app| {
            let Some(doc) = app.editor.active() else {
                return;
            };
            let Some(rope) = doc.text().rope() else {
                return;
            };
            let offset = offset
                .filter(|_| revision == Some(doc.revision))
                .or_else(|| encoding.offset(rope, position));
            if let Some(offset) = offset {
                let line = rope.line_of(offset);
                app.jump_to(line, offset - rope.line_start(line), 0);
            }
        });
    }
}

/// 当前文档的语言服务器状态，供状态栏文案和悬停提示使用。
enum LspState<'a> {
    /// 文档不适合交给服务器（远程文件、大文件）。
    Unavailable,
    /// 正在查找服务器。
    Searching,
    /// 未找到服务器。
    Missing,
    /// 服务器未启动；尚未确定服务器时为 `None`。
    Idle(Option<&'a ServerKey>),
    /// 服务器启动失败或异常退出，附带原因。
    Failed(&'a ServerKey, String),
    /// 正在关闭。
    Stopping(&'a ServerKey),
    /// 同一文件已在另一个窗口中由该服务器提供功能，本窗口中的文档未关联。
    Elsewhere(&'a ServerKey),
    /// 服务器报告的进度：标题和百分比（0 到 100，未报告时为 `None`）。
    Progress(&'a ServerKey, String, Option<u32>),
    /// 已就绪，附带当前文档的错误和警告条数。
    Ready(&'a ServerKey, (usize, usize)),
    /// 正在启动。
    Starting(&'a ServerKey),
}

/// 返回诊断级别的先后：错误在前，提示在后。未标明级别的按错误处理，与协议对客户端的建议一致。
fn rank(severity: Option<Severity>) -> u8 {
    match severity {
        None | Some(Severity::Error) => 0,
        Some(Severity::Warning) => 1,
        Some(Severity::Information) => 2,
        Some(Severity::Hint) => 3,
    }
}

#[cfg(test)]
mod tests {
    use winc_config::Config;
    use winc_editor::Editor;

    use super::*;

    /// 无事件循环时打开受支持的源码文件不自动显示语言服务器状态项。
    #[test]
    fn headless_app_omits_lsp_status_until_probed() {
        let dir = std::env::temp_dir().join(format!("winc-lsp-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.rs");
        std::fs::write(&file, "fn main() {}\n").unwrap();

        let mut app = App::for_test(Editor::default(), Config::default());
        app.open_path(&file);
        assert_eq!(app.lsp_status(), None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
