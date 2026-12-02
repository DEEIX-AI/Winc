//! 快速打开面板（`⌘P`）的扩展前缀模式：`#` 工作区符号、`%` 快速文本搜索、
//! `edt ` / `edt mru ` 已打开标签页切换，以及 `?` 前缀帮助。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use ropey::Rope;
use winc_editor::symbols::{self, SymbolKind};
use winc_editor::{DocumentId, ProjectSearch, Query};
use winc_i18n::t;

use super::*;
use crate::app::input::palette;

/// 工作区符号索引扫描的最多文件数与单文件最大字节数（512 KB）。
const WORKSPACE_SYMBOL_MAX_FILES: usize = 5000;
pub(super) const WORKSPACE_SYMBOL_MAX_BYTES: usize = 512 * 1024;

/// 工作区符号列表中的一条符号（`#` 模式）。
#[derive(Debug, Clone)]
pub(crate) struct WorkspaceSymbol {
    /// 文件绝对路径（未保存的未命名文档为 `None`）。
    pub path: Option<PathBuf>,
    /// 未命名文档的标识（没有磁盘路径时用于切换过去）。
    pub doc_id: Option<DocumentId>,
    /// 显示给用户的相对路径或文档名。
    pub relative: String,
    /// 符号名称。
    pub name: String,
    /// 符号种类。
    pub kind: SymbolKind,
    /// 起始行号（从 0 起）。
    pub line: usize,
    /// 起始列号（字符偏移，从 0 起）。
    pub col: usize,
}

/// 已打开文档在工作区符号缓存中的状态键：编号、修改版本、是否已读入可编辑文本、语言标识与路径。
#[derive(Clone, PartialEq, Eq)]
struct OpenDocKey {
    id: DocumentId,
    revision: u64,
    loaded_text: bool,
    lang_id: &'static str,
    path: Option<PathBuf>,
}

/// `#` 工作区符号的后台扫描与缓存状态。
#[derive(Default)]
pub(crate) struct WorkspaceSymbolState {
    /// 已缓存的工作区根目录。
    pub(crate) root: Option<PathBuf>,
    /// 上一次本地扫描时已打开文档的状态快照。
    docs_snapshot: Vec<OpenDocKey>,
    /// 远端工作区模式下已打开文档的符号缓存快照与结果，避免每次按键和增量结果都重扫全部 Rope。
    open_cache_snapshot: Vec<OpenDocKey>,
    open_cache_items: Vec<WorkspaceSymbol>,
    /// 扫描得到的全部符号。
    pub(crate) items: Vec<WorkspaceSymbol>,
    /// 当前工作区的符号是否已就绪。
    pub(crate) ready: bool,
    /// 正在后台扫描的任务：（取消标志，结果接收端）。
    job: Option<(Arc<AtomicBool>, mpsc::Receiver<Vec<WorkspaceSymbol>>)>,
    /// 远端工作区回退搜索使用的引擎与上一次查询。
    pub(crate) remote_engine: Option<ProjectSearch>,
    remote_query: String,
}

impl WorkspaceSymbolState {
    /// 取消未完成的后台任务与远端搜索；保留已完成的本地工作区符号缓存。
    pub(crate) fn cancel(&mut self) {
        if let Some((flag, _)) = self.job.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if self.remote_engine.take().is_some() || !self.remote_query.is_empty() {
            self.remote_query.clear();
            self.items.clear();
            self.ready = false;
        }
    }

    /// 让缓存失效，下次进入 `#` 时重新扫描。
    pub(crate) fn invalidate(&mut self) {
        self.cancel();
        self.root = None;
        self.docs_snapshot.clear();
        self.open_cache_snapshot.clear();
        self.open_cache_items.clear();
        self.items.clear();
        self.ready = false;
    }

    /// 是否有后台任务正在扫描或远端正在搜索。
    pub(crate) fn is_loading(&self) -> bool {
        self.job.is_some()
            || self
                .remote_engine
                .as_ref()
                .is_some_and(ProjectSearch::is_running)
    }
}

impl Drop for WorkspaceSymbolState {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// `%` 快速文本搜索的一条匹配结果。
#[derive(Debug, Clone)]
pub(crate) struct PickerTextHit {
    pub path: PathBuf,
    pub relative: String,
    pub line: usize,
    pub col: usize,
    pub match_len: usize,
    pub preview: String,
    pub highlight: std::ops::Range<usize>,
}

/// `%` 快速文本搜索状态。
pub(crate) struct PickerTextSearch {
    pub engine: ProjectSearch,
    pub query: String,
    pub hits: Vec<PickerTextHit>,
}

/// `?` 帮助列表的一条前缀说明。
#[derive(Debug, Clone, Copy)]
pub(crate) struct HelpEntry {
    /// 确认后填入输入框的前缀。
    pub prefix: &'static str,
    /// 列表中展示的前缀文字。
    pub display: &'static str,
    /// 说明文字（通过字面量 `t!` 取得，便于静态检查语言包引用）。
    pub desc: fn() -> &'static str,
}

pub(crate) const HELP_ENTRIES: &[HelpEntry] = &[
    HelpEntry {
        prefix: "",
        display: "…",
        desc: || t!("workspace-picker-help-files"),
    },
    HelpEntry {
        prefix: ">",
        display: ">",
        desc: || t!("workspace-picker-help-commands"),
    },
    HelpEntry {
        prefix: "@",
        display: "@",
        desc: || t!("workspace-picker-help-symbols"),
    },
    HelpEntry {
        prefix: "@:",
        display: "@:",
        desc: || t!("workspace-picker-help-symbols-grouped"),
    },
    HelpEntry {
        prefix: "#",
        display: "#",
        desc: || t!("workspace-picker-help-workspace-symbols"),
    },
    HelpEntry {
        prefix: ":",
        display: ":",
        desc: || t!("workspace-picker-help-goto"),
    },
    HelpEntry {
        prefix: "% ",
        display: "% ",
        desc: || t!("workspace-picker-help-text-search"),
    },
    HelpEntry {
        prefix: "edt ",
        display: "edt ",
        desc: || t!("workspace-picker-help-editors"),
    },
    HelpEntry {
        prefix: "edt mru ",
        display: "edt mru ",
        desc: || t!("workspace-picker-help-editors-mru"),
    },
];

/// 按路径的文件名识别语言，认不出时返回纯文本规则。
fn detect_path(path: &Path) -> &'static winc_syntax::Language {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(winc_syntax::detect)
        .unwrap_or_else(|| winc_syntax::detect(""))
}

/// 传递给后台工作区符号扫描的已打开文档源码快照。
pub(super) struct OpenDocSource {
    pub path: Option<PathBuf>,
    pub doc_id: Option<DocumentId>,
    pub relative: String,
    pub rope: Rope,
    pub lang: &'static winc_syntax::Language,
}

/// 按文件列表与未保存文档提取符号（在后台线程或测试同步路径上执行）。
pub(super) fn extract_workspace_symbols(
    files: Vec<(PathBuf, String)>,
    dirty: HashMap<PathBuf, Rope>,
    open_only: Vec<OpenDocSource>,
    cancel: &AtomicBool,
) -> Vec<WorkspaceSymbol> {
    let mut out = Vec::new();
    let mut seen_paths = HashSet::new();
    for OpenDocSource {
        path,
        doc_id,
        relative,
        rope,
        lang,
    } in open_only
    {
        if let Some(p) = &path {
            seen_paths.insert(p.clone());
        }
        for sym in symbols::symbols(&rope, lang) {
            out.push(WorkspaceSymbol {
                path: path.clone(),
                doc_id,
                relative: relative.clone(),
                name: sym.name,
                kind: sym.kind,
                line: sym.line,
                col: sym.col,
            });
        }
    }

    for (path, relative) in files {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if !seen_paths.insert(path.clone()) {
            continue;
        }
        let lang = detect_path(&path);
        if lang.id == "text" {
            continue;
        }
        let rope = if let Some(rope) = dirty.get(&path) {
            rope.clone()
        } else {
            let Ok(meta) = winc_backend::fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() || meta.len > WORKSPACE_SYMBOL_MAX_BYTES as u64 {
                continue;
            }
            let Ok((bytes, eof)) =
                winc_backend::fs::read_range(&path, 0, WORKSPACE_SYMBOL_MAX_BYTES as u32)
            else {
                continue;
            };
            if !eof || bytes.len() > WORKSPACE_SYMBOL_MAX_BYTES || winc_editor::looks_binary(&bytes)
            {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            Rope::from_str(text)
        };
        for sym in symbols::symbols(&rope, lang) {
            out.push(WorkspaceSymbol {
                path: Some(path.clone()),
                doc_id: None,
                relative: relative.clone(),
                name: sym.name,
                kind: sym.kind,
                line: sym.line,
                col: sym.col,
            });
        }
    }
    out
}

/// 把远端搜索预览里的符号列号换算回源文件列号（字符偏移，从 0 起）。
pub(super) fn preview_col_to_source_col(
    match_source_col: usize,
    preview: &str,
    highlight_byte_start: usize,
    preview_col: usize,
) -> usize {
    let mut byte_start = highlight_byte_start.min(preview.len());
    while byte_start > 0 && !preview.is_char_boundary(byte_start) {
        byte_start -= 1;
    }
    let match_preview_col = preview[..byte_start].chars().count();
    (match_source_col + preview_col).saturating_sub(match_preview_col)
}

/// 剥离 `edt ` / `edt mru ` 前缀，返回 `(是否匹配 edt 模式, 是否 MRU 排序, 剩余查询)`。
pub(crate) fn parse_editors_prefix(input: &str) -> Option<(bool, &str)> {
    let head = input.get(..4)?;
    if !head.eq_ignore_ascii_case("edt ") {
        return None;
    }
    let rest = &input[4..];
    if let Some(mru_head) = rest.get(..4)
        && mru_head.eq_ignore_ascii_case("mru ")
    {
        return Some((true, &rest[4..]));
    }
    Some((false, rest))
}

/// 从 `% ...` 中取出查询文字（去掉 `%` 以及可选的一个前导空格）。
pub(crate) fn parse_text_search_query(input: &str) -> Option<&str> {
    let rest = input.strip_prefix('%')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

impl App {
    /// `#` 工作区符号列表中命中的字符下标。
    pub(crate) fn workspace_symbol_matched(&self, text: &str) -> Vec<usize> {
        let query = self.overlays.picker.input.text().trim_start_matches('#');
        palette::matched(&palette::needle(query), text)
    }

    /// `edt ` 打开的编辑器列表中命中的字符下标。
    pub(crate) fn editor_picker_matched(&self, text: &str) -> Vec<usize> {
        let query = parse_editors_prefix(self.overlays.picker.input.text()).map_or("", |(_, q)| q);
        palette::matched(&palette::needle(query), text)
    }

    fn open_docs_snapshot(&self) -> Vec<OpenDocKey> {
        self.editor
            .documents
            .iter()
            .map(|d| OpenDocKey {
                id: d.id,
                revision: d.revision,
                loaded_text: !d.is_pending() && d.edits_text() && d.text().rope().is_some(),
                lang_id: d.highlighter.language().id,
                path: d.path.clone(),
            })
            .collect()
    }

    /// 刷新 `#` 工作区符号列表；尚未扫描时在后台（或远端搜索）启动。
    pub(in crate::app) fn workspace_symbols_refresh(&mut self) {
        let root = self.editor.root().map(Path::to_path_buf);
        if self.overlays.picker.workspace_symbols.root != root {
            self.overlays.picker.workspace_symbols.invalidate();
            self.overlays.picker.workspace_symbols.root = root.clone();
        }
        if self.overlays.picker.stale {
            if root.is_some() {
                self.prepare_index();
            } else {
                self.overlays.picker.stale = false;
            }
            self.overlays.picker.workspace_symbols.invalidate();
            self.overlays.picker.workspace_symbols.root = root.clone();
        }

        if let Some(root_path) = root.as_deref()
            && winc_backend::is_remote(root_path)
        {
            self.refresh_remote_workspace_symbols(root_path);
            return;
        }

        let docs_snapshot = self.open_docs_snapshot();
        if self.overlays.picker.workspace_symbols.docs_snapshot != docs_snapshot {
            if let Some((flag, _)) = self.overlays.picker.workspace_symbols.job.take() {
                flag.store(true, Ordering::Relaxed);
            }
            self.overlays.picker.workspace_symbols.ready = false;
        }

        if !self.overlays.picker.workspace_symbols.ready
            && self.overlays.picker.workspace_symbols.job.is_none()
        {
            self.start_local_workspace_symbols(root.as_deref());
        }

        let raw = self.overlays.picker.input.text();
        let needle = palette::needle(raw.trim_start_matches('#'));
        let items = &self.overlays.picker.workspace_symbols.items;
        let mut scored: Vec<(u32, usize)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let score = if needle.is_empty() {
                    0
                } else {
                    palette::rate(&needle, &s.name)?
                };
                Some((score, i))
            })
            .collect();
        scored.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| items[a.1].name.len().cmp(&items[b.1].name.len()))
                .then_with(|| a.1.cmp(&b.1))
        });
        scored.truncate(winc_editor::PICKER_MAX_RESULTS);
        self.overlays.picker.hits = scored.into_iter().map(|(_, i)| i).collect();
        self.clamp_picker_selection();
    }

    fn start_local_workspace_symbols(&mut self, root: Option<&Path>) {
        if root.is_some() {
            self.prepare_index();
            if !self.overlays.picker.index.is_ready() {
                return;
            }
        }
        self.overlays.picker.workspace_symbols.docs_snapshot = self.open_docs_snapshot();
        let open_only: Vec<_> = self
            .editor
            .documents
            .iter()
            .filter(|d| !d.is_pending() && d.edits_text())
            .filter_map(|d| {
                let rope = d.text().rope()?.clone();
                let rel = match (d.path.as_deref(), self.editor.workspace.as_ref()) {
                    (Some(p), Some(ws)) => ws.labelled_path(p),
                    _ => d.name().into_owned(),
                };
                Some(OpenDocSource {
                    path: d.path.clone(),
                    doc_id: Some(d.id),
                    relative: rel,
                    rope,
                    lang: d.highlighter.language(),
                })
            })
            .collect();

        let files: Vec<(PathBuf, String)> = if root.is_some() {
            let index = &self.overlays.picker.index;
            let count = index.len().min(WORKSPACE_SYMBOL_MAX_FILES);
            (0..count)
                .filter_map(|i| {
                    let abs = index.absolute(i)?;
                    let rel = index.file(i)?.path.to_owned();
                    Some((abs, rel))
                })
                .collect()
        } else {
            Vec::new()
        };

        let dirty: HashMap<PathBuf, Rope> = self.dirty_ropes().into_iter().collect();

        let Some(proxy) = self.link.proxy.clone() else {
            let items = extract_workspace_symbols(files, dirty, open_only, &AtomicBool::new(false));
            self.overlays.picker.workspace_symbols.items = items;
            self.overlays.picker.workspace_symbols.ready = true;
            return;
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.overlays.picker.workspace_symbols.job = Some((cancel, rx));
        std::thread::spawn(move || {
            let items = extract_workspace_symbols(files, dirty, open_only, &flag);
            if !flag.load(Ordering::Relaxed) && tx.send(items).is_ok() {
                let _ = proxy.send_event(UserEvent::WorkspaceSymbols);
            }
        });
    }

    fn refresh_remote_workspace_symbols(&mut self, root: &Path) {
        let query_str = self
            .overlays
            .picker
            .input
            .text()
            .trim_start_matches('#')
            .trim()
            .to_owned();
        if query_str != self.overlays.picker.workspace_symbols.remote_query {
            self.overlays.picker.workspace_symbols.remote_query = query_str.clone();
            if query_str.is_empty() {
                self.overlays.picker.workspace_symbols.remote_engine = None;
            } else {
                let mut engine = self
                    .overlays
                    .picker
                    .workspace_symbols
                    .remote_engine
                    .take()
                    .unwrap_or_default();
                engine.set_extra_folders(self.extra_folders());
                let dirty = self.dirty_ropes();
                let proxy = self.link.proxy.clone();
                let query = Query {
                    text: query_str.clone(),
                    case_sensitive: false,
                    ..Query::default()
                };
                engine.start(root, &query, dirty, move || {
                    if let Some(p) = &proxy {
                        let _ = p.send_event(UserEvent::WorkspaceSymbols);
                    }
                });
                if self.link.proxy.is_none() {
                    engine.wait();
                    engine.poll();
                }
                self.overlays.picker.workspace_symbols.remote_engine = Some(engine);
            }
        }
        self.rebuild_remote_workspace_symbols();
    }

    fn rebuild_remote_workspace_symbols(&mut self) {
        let snapshot = self.open_docs_snapshot();
        if self.overlays.picker.workspace_symbols.open_cache_snapshot != snapshot {
            let open_items: Vec<WorkspaceSymbol> = self
                .editor
                .documents
                .iter()
                .filter(|d| !d.is_pending() && d.edits_text())
                .flat_map(|d| {
                    let Some(rope) = d.text().rope() else {
                        return Vec::new();
                    };
                    let rel = match (d.path.as_deref(), self.editor.workspace.as_ref()) {
                        (Some(p), Some(ws)) => ws.labelled_path(p),
                        _ => d.name().into_owned(),
                    };
                    symbols::symbols(rope, d.highlighter.language())
                        .into_iter()
                        .map(move |sym| WorkspaceSymbol {
                            path: d.path.clone(),
                            doc_id: Some(d.id),
                            relative: rel.clone(),
                            name: sym.name,
                            kind: sym.kind,
                            line: sym.line,
                            col: sym.col,
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            self.overlays.picker.workspace_symbols.open_cache_snapshot = snapshot;
            self.overlays.picker.workspace_symbols.open_cache_items = open_items;
        }

        let mut items = self
            .overlays
            .picker
            .workspace_symbols
            .open_cache_items
            .clone();
        let open_paths: HashSet<PathBuf> = items.iter().filter_map(|s| s.path.clone()).collect();
        let mut seen_remote: HashSet<(PathBuf, usize, usize, String)> = HashSet::new();
        if let Some(engine) = &self.overlays.picker.workspace_symbols.remote_engine {
            for file in &engine.results {
                if open_paths.contains(&file.path) {
                    continue;
                }
                let lang = detect_path(&file.path);
                if lang.id == "text" {
                    continue;
                }
                for m in &file.matches {
                    let rope = Rope::from_str(&m.preview);
                    for sym in symbols::symbols(&rope, lang) {
                        let col = preview_col_to_source_col(
                            m.cols.start,
                            &m.preview,
                            m.highlight.start,
                            sym.col,
                        );
                        if !seen_remote.insert((file.path.clone(), m.line, col, sym.name.clone())) {
                            continue;
                        }
                        items.push(WorkspaceSymbol {
                            path: Some(file.path.clone()),
                            doc_id: None,
                            relative: file.relative.clone(),
                            name: sym.name,
                            kind: sym.kind,
                            line: m.line,
                            col,
                        });
                    }
                }
            }
        }
        self.overlays.picker.workspace_symbols.items = items;
        self.overlays.picker.workspace_symbols.ready = true;

        let needle = palette::needle(self.overlays.picker.input.text().trim_start_matches('#'));
        let items = &self.overlays.picker.workspace_symbols.items;
        let mut scored: Vec<(u32, usize)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let score = if needle.is_empty() {
                    0
                } else {
                    palette::rate(&needle, &s.name)?
                };
                Some((score, i))
            })
            .collect();
        scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        scored.truncate(winc_editor::PICKER_MAX_RESULTS);
        self.overlays.picker.hits = scored.into_iter().map(|(_, i)| i).collect();
        self.clamp_picker_selection();
    }

    /// 收到后台工作区符号扫描事件后更新列表并重绘。
    pub(in crate::app) fn poll_workspace_symbols(&mut self) {
        let mut updated = false;
        if let Some((_, rx)) = &self.overlays.picker.workspace_symbols.job
            && let Ok(items) = rx.try_recv()
        {
            self.overlays.picker.workspace_symbols.items = items;
            self.overlays.picker.workspace_symbols.ready = true;
            self.overlays.picker.workspace_symbols.job = None;
            updated = true;
        }
        if let Some(engine) = &mut self.overlays.picker.workspace_symbols.remote_engine
            && engine.poll()
        {
            updated = true;
        }
        if updated && self.overlays.picker.open && self.picker_lists_workspace_symbols() {
            self.workspace_symbols_refresh();
            self.relayout();
            self.request_redraw();
        }
    }

    /// 确认 `#` 工作区符号选中项。
    pub(in crate::app) fn workspace_symbols_accept(&mut self) {
        let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(sym) = self
            .overlays
            .picker
            .workspace_symbols
            .items
            .get(idx)
            .cloned()
        else {
            return;
        };
        self.close_picker();
        let len = sym.name.chars().count();
        if let Some(path) = sym.path {
            self.open_path_then(&path, move |app| app.go_to(sym.line, sym.col, len));
        } else if let Some(id) = sym.doc_id
            && let Some(index) = self.editor.index_of(id)
        {
            self.activate_tab(index);
            self.go_to(sym.line, sym.col, len);
        }
        self.request_redraw();
    }

    /// 刷新 `%` 快速文本搜索。
    pub(in crate::app) fn picker_text_search_refresh(&mut self) {
        let query_str = parse_text_search_query(self.overlays.picker.input.text())
            .unwrap_or("")
            .to_owned();
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            self.cancel_picker_text_search();
            self.overlays.picker.hits.clear();
            return;
        };
        if query_str.is_empty() {
            self.cancel_picker_text_search();
            self.overlays.picker.hits.clear();
            return;
        }
        let same = self
            .overlays
            .picker
            .text_search
            .as_ref()
            .is_some_and(|s| s.query == query_str);
        if !same {
            let mut engine = self
                .overlays
                .picker
                .text_search
                .take()
                .map_or_else(ProjectSearch::default, |s| s.engine);
            engine.set_extra_folders(self.extra_folders());
            let dirty = self.dirty_ropes();
            let proxy = self.link.proxy.clone();
            let query = Query {
                text: query_str.clone(),
                case_sensitive: false,
                ..Query::default()
            };
            engine.start(&root, &query, dirty, move || {
                if let Some(p) = &proxy {
                    let _ = p.send_event(UserEvent::PickerSearch);
                }
            });
            if self.link.proxy.is_none() {
                engine.wait();
                engine.poll();
            }
            self.overlays.picker.text_search = Some(PickerTextSearch {
                engine,
                query: query_str,
                hits: Vec::new(),
            });
        }
        self.rebuild_picker_text_hits();
    }

    fn rebuild_picker_text_hits(&mut self) {
        let Some(search) = &mut self.overlays.picker.text_search else {
            self.overlays.picker.hits.clear();
            self.clamp_picker_selection();
            return;
        };
        let mut flat = Vec::new();
        'outer: for file in &search.engine.results {
            for m in &file.matches {
                flat.push(PickerTextHit {
                    path: file.path.clone(),
                    relative: file.relative.clone(),
                    line: m.line,
                    col: m.cols.start,
                    match_len: m.cols.len(),
                    preview: m.preview.clone(),
                    highlight: m.highlight.clone(),
                });
                if flat.len() >= winc_editor::PICKER_MAX_RESULTS {
                    break 'outer;
                }
            }
        }
        let len = flat.len();
        search.hits = flat;
        self.overlays.picker.hits = (0..len).collect();
        self.clamp_picker_selection();
    }

    fn clamp_picker_selection(&mut self) {
        if self.overlays.picker.hits.is_empty() {
            self.overlays.picker.selected = 0;
            self.overlays.picker.scroll = 0.0;
        } else if self.overlays.picker.selected >= self.overlays.picker.hits.len() {
            self.overlays.picker.selected = self.overlays.picker.hits.len() - 1;
            self.picker_reveal();
        }
    }

    /// 收到 `%` 后台文本搜索进展后刷新列表。
    pub(in crate::app) fn poll_picker_search(&mut self) {
        let Some(search) = &mut self.overlays.picker.text_search else {
            return;
        };
        if !search.engine.poll() {
            return;
        }
        if self.overlays.picker.open && self.picker_lists_text_search() {
            self.rebuild_picker_text_hits();
            self.relayout();
            self.request_redraw();
        }
    }

    /// 停止并清除 `%` 快速文本搜索。
    pub(in crate::app) fn cancel_picker_text_search(&mut self) {
        self.overlays.picker.text_search = None;
    }

    /// 确认 `%` 快速文本搜索的选中项。
    pub(in crate::app) fn picker_text_search_accept(&mut self) {
        let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(hit) = self
            .overlays
            .picker
            .text_search
            .as_ref()
            .and_then(|s| s.hits.get(idx))
            .cloned()
        else {
            return;
        };
        self.close_picker();
        self.open_path_then(&hit.path, move |app| {
            app.go_to(hit.line, hit.col, hit.match_len);
        });
        self.request_redraw();
    }

    /// 刷新 `edt ` / `edt mru ` 已打开的编辑器列表。
    pub(in crate::app) fn editor_picker_refresh(&mut self) {
        let Some((mru, query)) = parse_editors_prefix(self.overlays.picker.input.text()) else {
            self.overlays.picker.editors.clear();
            self.overlays.picker.hits.clear();
            return;
        };
        let mut docs: Vec<DocumentId> = self.editor.documents.iter().map(|d| d.id).collect();
        if mru {
            let recent = self.recent_order();
            let rank = |id: &DocumentId| recent.iter().position(|r| r == id).unwrap_or(usize::MAX);
            docs.sort_by_key(rank);
        }
        let needle = palette::needle(query);
        let mut scored: Vec<(u32, usize)> = docs
            .iter()
            .enumerate()
            .filter_map(|(i, &id)| {
                let doc = self.editor.document(id)?;
                if needle.is_empty() {
                    return Some((0, i));
                }
                let name = doc.name();
                let rel = match (doc.path.as_deref(), self.editor.workspace.as_ref()) {
                    (Some(p), Some(ws)) => ws.labelled_path(p),
                    _ => name.to_string(),
                };
                let best = [name.as_ref(), rel.as_str()]
                    .into_iter()
                    .filter_map(|text| palette::rate(&needle, text))
                    .min()?;
                Some((best, i))
            })
            .collect();
        scored.sort();
        self.overlays.picker.editors = docs;
        self.overlays.picker.hits = scored.into_iter().map(|(_, i)| i).collect();
    }

    /// 确认 `edt ` 选中项，切到该编辑器标签。
    pub(in crate::app) fn editor_picker_accept(&mut self) {
        let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(&id) = self.overlays.picker.editors.get(idx) else {
            return;
        };
        self.close_picker();
        if let Some(index) = self.editor.index_of(id) {
            self.activate_tab(index);
        }
        self.request_redraw();
    }

    /// 刷新 `?` 前缀帮助列表。
    pub(in crate::app) fn help_picker_refresh(&mut self) {
        let query = self.overlays.picker.input.text().trim_start_matches('?');
        let needle = palette::needle(query);
        let mut scored: Vec<(u32, usize)> = HELP_ENTRIES
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| {
                if needle.is_empty() {
                    return Some((0, i));
                }
                let desc = (entry.desc)();
                let best = [entry.display, desc]
                    .into_iter()
                    .filter_map(|text| palette::rate(&needle, text))
                    .min()?;
                Some((best, i))
            })
            .collect();
        scored.sort();
        self.overlays.picker.hits = scored.into_iter().map(|(_, i)| i).collect();
    }

    /// 确认 `?` 帮助项：把对应前缀填入输入框并保持面板打开。
    pub(in crate::app) fn help_picker_accept(&mut self) {
        let Some(&idx) = self.overlays.picker.hits.get(self.overlays.picker.selected) else {
            return;
        };
        let Some(entry) = HELP_ENTRIES.get(idx) else {
            return;
        };
        self.overlays.picker.input.set_text(entry.prefix);
        self.overlays
            .picker
            .input
            .set_caret(entry.prefix.chars().count(), false);
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }
}
