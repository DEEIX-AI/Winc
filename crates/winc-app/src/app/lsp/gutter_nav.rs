//! 行号栏（gutter）双向导航箭头的状态与刷新：
//! - 绿色向下箭头 `↓`：由 `textDocument/codeLens` 驱动，标示有下层实现的接口/抽象类/方法，点击后查询 `textDocument/implementation`。
//! - 蓝色向上箭头 `↑`：基于 `documentSymbol` + 视口内方法符号的 `textDocument/declaration` 探测驱动，
//!   过滤掉指向当前文件同一行的结果后标示重写方法，并缓存目标位置，点击直接跳转或弹出列表。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use winc_core::Lines;
use winc_editor::symbols::SymbolKind;
use winc_lsp::{CodeLens, InteractiveRequest, Location, Position, PositionEncoding, Request};

use super::features::Feature;
use super::*;

/// 编辑后刷新行号栏导航箭头的防抖时长（毫秒，300）。
const EDIT_DELAY: Duration = Duration::from_millis(300);

/// 滚动后补查新进入视口的方法声明的防抖时长（毫秒，120）。
const SCROLL_DELAY: Duration = Duration::from_millis(120);

/// 行号栏双向导航箭头的方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GutterNavKind {
    /// 向下箭头 `↓`：转到实现。
    Implementations,
    /// 向上箭头 `↑`：转到上层声明。
    SuperDeclaration,
}

/// 一行上可显示的导航标记（同一行可以只有下箭头、只有上箭头，或两者都有）。
#[derive(Debug, Clone, Default)]
pub(crate) struct LineNav {
    /// 向下箭头 `↓` 对应的符号坐标（用于发起 `textDocument/implementation`）。
    pub(crate) impl_pos: Option<Position>,
    /// 向上箭头 `↑` 缓存的上层声明位置与编码（点击直接跳转或列表展示）。
    pub(crate) super_targets: Option<(PositionEncoding, Vec<Location>)>,
}

impl LineNav {
    /// 该行是否存在 `↓` 箭头。
    pub(crate) fn has_impl(&self) -> bool {
        self.impl_pos.is_some()
    }

    /// 该行是否存在 `↑` 箭头。
    pub(crate) fn has_super(&self) -> bool {
        self.super_targets
            .as_ref()
            .is_some_and(|(_, locs)| !locs.is_empty())
    }
}

/// 单个文档在特定版本下的导航箭头缓存。
#[derive(Default)]
struct DocGutterNav {
    /// 缓存对应的文档版本号。
    revision: u64,
    /// 是否已为该版本请求过 `textDocument/codeLens`。
    asked_code_lens: bool,
    /// 该版本已请求过 `textDocument/declaration` 探测的行集合（避免滚动重复请求）。
    probed_decl_lines: HashSet<usize>,
    /// 按 0-based 行号索引的导航标记。
    lines: BTreeMap<usize, LineNav>,
}

/// 窗口内所有文档的行号栏双向导航箭头缓存与防抖计时。
#[derive(Default)]
pub(super) struct GutterNavState {
    /// 最近一次观察到的 `(doc_id, revision, visible_range)`。
    observed: Option<(DocumentId, u64, Range<usize>)>,
    /// 下一次防抖触发时间。
    due: Option<Instant>,
    /// 各文档的缓存。
    docs: HashMap<DocumentId, DocGutterNav>,
}

impl GutterNavState {
    /// 清除文档 `id` 的缓存。
    pub(super) fn forget(&mut self, id: DocumentId) {
        self.docs.remove(&id);
        if self.observed.as_ref().is_some_and(|(doc, _, _)| *doc == id) {
            self.observed = None;
            self.due = None;
        }
    }
}

impl App {
    /// 返回文档 `doc` 第 `line` 行当前可用的行号栏导航箭头（版本号不一致时不返回过期结果）。
    pub(crate) fn lsp_gutter_nav(&self, doc: &Document, line: usize) -> Option<&LineNav> {
        if !doc.lsp_attached() {
            return None;
        }
        let entry = self.lsp.gutter_nav.docs.get(&doc.id)?;
        if entry.revision != doc.revision {
            return None;
        }
        entry.lines.get(&line)
    }

    /// 供单元测试直接注入某行的导航箭头，验证绘制与命中交互。
    #[cfg(test)]
    pub(crate) fn set_test_gutter_nav(
        &mut self,
        id: DocumentId,
        revision: u64,
        line: usize,
        nav: LineNav,
    ) {
        let entry = self.lsp.gutter_nav.docs.entry(id).or_default();
        entry.revision = revision;
        entry.lines.insert(line, nav);
    }

    /// 定时推进当前文档的行号栏双向导航箭头查询（CodeLens + 视口内方法 declaration 探测）。
    pub(super) fn lsp_gutter_nav_tick(&mut self, now: Instant) -> Option<Instant> {
        let (has_code_lens, has_decl_and_symbols) = {
            let (mut cl, mut decl, mut syms) = (false, false, false);
            self.lsp_find(|_, caps| {
                cl |= caps.interactive.code_lens && caps.implementation;
                decl |= caps.declaration;
                syms |= caps.interactive.symbols;
                None::<()>
            });
            (cl, decl && syms)
        };
        if !has_code_lens && !has_decl_and_symbols {
            return None;
        }
        let doc = self.editor.active()?;
        let id = doc.id;
        let revision = doc.revision;
        let rows = self.visible_lines();
        let first = doc.line_of_row(doc.scroll_line.max(0.0).floor() as usize);
        let last = doc.line_of_row(doc.scroll_line.max(0.0) as usize + rows);
        let count = doc.text().line_count();
        let wanted = first.saturating_sub(rows / 2)..(last + 1 + rows / 2).min(count);

        let need_code_lens = has_code_lens
            && self
                .lsp
                .gutter_nav
                .docs
                .get(&id)
                .is_none_or(|e| e.revision != revision || !e.asked_code_lens);

        // 若支持 declaration + documentSymbol，确保当前文档已请求符号。
        if has_decl_and_symbols
            && self
                .editor
                .active()
                .is_some_and(|d| self.lsp_symbols(d).is_none())
        {
            self.ask_lsp_symbols();
        }

        let unprobed_methods = if has_decl_and_symbols {
            self.editor
                .active()
                .map(|doc| self.unprobed_visible_methods(doc, &wanted))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        if !need_code_lens && unprobed_methods.is_empty() {
            self.lsp.gutter_nav.due = None;
            return None;
        }

        let prev = self.lsp.gutter_nav.observed.as_ref();
        let edited = prev.is_some_and(|(d, r, _)| *d == id && *r != revision);
        let changed = prev != Some(&(id, revision, wanted.clone()));
        if changed {
            self.lsp.gutter_nav.observed = Some((id, revision, wanted));
            let delay = if edited { EDIT_DELAY } else { SCROLL_DELAY };
            self.lsp.gutter_nav.due = Some(now + delay);
        }
        let due = self.lsp.gutter_nav.due?;
        if now < due {
            return Some(due);
        }
        self.lsp.gutter_nav.due = None;

        // 重置过期的文档版本缓存。
        let entry = self.lsp.gutter_nav.docs.entry(id).or_default();
        if entry.revision != revision {
            entry.revision = revision;
            entry.asked_code_lens = false;
            entry.probed_decl_lines.clear();
            entry.lines.clear();
        }

        if need_code_lens {
            entry.asked_code_lens = true;
            self.request_lsp(Feature::CodeLens, |_, caps| {
                caps.interactive
                    .code_lens
                    .then_some(Request::Interactive(InteractiveRequest::CodeLens))
            });
        }

        for (line, col) in unprobed_methods {
            if let Some(entry) = self.lsp.gutter_nav.docs.get_mut(&id) {
                entry.probed_decl_lines.insert(line);
            }
            self.request_lsp(Feature::ProbeDeclaration { line }, move |doc, caps| {
                if !caps.declaration {
                    return None;
                }
                let rope = doc.text().rope()?;
                if line >= rope.len_lines() {
                    return None;
                }
                let offset = rope.line_to_char(line) + col;
                let position = caps.encoding.position(rope, offset)?;
                Some(Request::Declaration(position))
            });
        }
        None
    }

    /// 从当前文档已缓存的 `documentSymbol` 中提取位于 `wanted` 行范围内、尚未探测过上层声明的方法/函数坐标。
    fn unprobed_visible_methods(
        &self,
        doc: &Document,
        wanted: &Range<usize>,
    ) -> Vec<(usize, usize)> {
        let Some(symbols) = self.lsp_symbols(doc) else {
            return Vec::new();
        };
        let probed = self
            .lsp
            .gutter_nav
            .docs
            .get(&doc.id)
            .filter(|e| e.revision == doc.revision)
            .map(|e| &e.probed_decl_lines);
        let mut out = Vec::new();
        let mut seen_lines = HashSet::new();
        for sym in symbols {
            if !matches!(sym.kind, SymbolKind::Method | SymbolKind::Function) {
                continue;
            }
            if !wanted.contains(&sym.line) {
                continue;
            }
            if probed.is_some_and(|set| set.contains(&sym.line)) {
                continue;
            }
            if seen_lines.insert(sym.line) {
                out.push((sym.line, sym.col));
            }
        }
        out
    }

    /// 接收 `textDocument/codeLens` 应答，记录所有带实现标记的行的 `↓` 坐标。
    pub(super) fn accept_lsp_code_lens(
        &mut self,
        id: DocumentId,
        revision: u64,
        lenses: Vec<CodeLens>,
    ) {
        let Some(doc) = self
            .editor
            .document(id)
            .filter(|doc| doc.revision == revision && doc.lsp_attached())
        else {
            return;
        };
        let line_count = doc.text().line_count();
        let entry = self.lsp.gutter_nav.docs.entry(id).or_default();
        if entry.revision != revision {
            entry.revision = revision;
            entry.asked_code_lens = true;
            entry.probed_decl_lines.clear();
            entry.lines.clear();
        } else {
            for nav in entry.lines.values_mut() {
                nav.impl_pos = None;
            }
        }
        for lens in lenses {
            if !lens.implementations {
                continue;
            }
            let line = lens.range.start.line;
            if line >= line_count {
                continue;
            }
            entry.lines.entry(line).or_default().impl_pos = Some(lens.range.start);
        }
        entry
            .lines
            .retain(|_, nav| nav.has_impl() || nav.has_super());
        if self.editor.active().is_some_and(|d| d.id == id) {
            self.request_redraw();
        }
    }

    /// 接收单行方法的 `textDocument/declaration` 探测应答，过滤掉自身文件同一行的位置。
    pub(super) fn accept_lsp_declaration_probe(
        &mut self,
        id: DocumentId,
        revision: u64,
        line: usize,
        encoding: PositionEncoding,
        mut locations: Vec<Location>,
    ) {
        let Some(path) = self
            .editor
            .document(id)
            .filter(|doc| doc.revision == revision && doc.lsp_attached())
            .and_then(|doc| doc.path.clone())
        else {
            return;
        };
        // 去重并过滤掉指向自身同一文件同一行的结果。
        let mut seen = HashSet::with_capacity(locations.len());
        locations.retain(|loc| {
            let start = loc.selection.start;
            let same_self = self.lsp_uri_path(&loc.uri).as_deref() == Some(path.as_path())
                && start.line == line;
            !same_self && seen.insert((loc.uri.clone(), start.line, start.character))
        });

        let entry = self.lsp.gutter_nav.docs.entry(id).or_default();
        if entry.revision != revision {
            return;
        }
        if locations.is_empty() {
            if let Some(nav) = entry.lines.get_mut(&line) {
                nav.super_targets = None;
                if !nav.has_impl() {
                    entry.lines.remove(&line);
                }
            }
        } else {
            entry.lines.entry(line).or_default().super_targets = Some((encoding, locations));
        }
        if self.editor.active().is_some_and(|d| d.id == id) {
            self.request_redraw();
        }
    }

    /// 点击行号栏双向导航箭头：
    /// - `↓`：按缓存的符号坐标调用 `textDocument/implementation`；
    /// - `↑`：直接使用缓存的上层声明位置跳转或弹出列表。
    pub(in crate::app) fn click_gutter_nav(&mut self, line: usize, kind: GutterNavKind) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let (id, revision) = (doc.id, doc.revision);
        let name = self
            .lsp_symbols(doc)
            .and_then(|syms| syms.iter().find(|s| s.line == line).map(|s| s.name.clone()))
            .unwrap_or_else(|| format!("line {}", line + 1));
        let nav = self
            .lsp
            .gutter_nav
            .docs
            .get(&id)
            .filter(|e| e.revision == revision)
            .and_then(|e| e.lines.get(&line))
            .cloned();
        let Some(nav) = nav else {
            return;
        };
        match kind {
            GutterNavKind::Implementations => {
                if let Some(pos) = nav.impl_pos {
                    self.lsp_request_implementation_at(pos, name);
                }
            }
            GutterNavKind::SuperDeclaration => {
                if let Some((encoding, locations)) = nav.super_targets {
                    self.open_cached_declarations(name, encoding, locations);
                }
            }
        }
    }
}
