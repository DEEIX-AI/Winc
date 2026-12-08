//! 在诊断之间跳转，以及转到定义、查找引用的协议结果。

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc;

use ropey::Rope;
use winc_core::Lines;
use winc_editor::LARGE_FILE;
use winc_lsp::Severity;

use super::*;
use crate::app::editor::definition::{Place, PlacesKind, local_place, merge_lines};

impl App {
    /// 跳到下一处或上一处非提示级诊断，越过文档边界时从另一端继续。
    pub(in crate::app) fn step_lsp_problem(&mut self, forward: bool) {
        self.dismiss_hover_card();
        let Some(doc) = self.editor.active().filter(|doc| doc.has_diagnostics()) else {
            return;
        };
        let head = doc.selection.head;
        let mut first = None;
        let mut last = None;
        let mut next = None;
        for (range, item) in doc.diagnostics(0..usize::MAX) {
            if item.severity == Some(Severity::Hint) {
                continue;
            }
            first.get_or_insert(range.clone());
            last = Some(range.clone());
            if forward && range.start > head {
                next = Some(range);
                break;
            }
            if !forward && range.start < head {
                next = Some(range);
            }
        }
        let Some(range) = next.or(if forward { first } else { last }) else {
            return;
        };
        let line = doc.text().line_of(range.start);
        let card = card::DiagnosticCard::collect(doc, line, Some(range.clone()));
        self.jump_to(line, range.start - doc.text().line_start(line), 0);
        if let Some(card) = card {
            self.hint_diagnostic(card);
        }
    }
}

/// 协议导航的目的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goal {
    /// 转到定义。
    Definition,
    /// 转到上层声明（`⌘U` / `Ctrl+U`）。
    Declaration,
    /// 转到实现（`⌥⌘B` / `⌘F12`）。
    Implementation,
    /// 查找引用（`⇧F12`）。
    References,
    /// 光标原本就在定义上时转到定义：列出用法，没有用法时提示，不回退到文本查找。
    Usages,
}

/// 等待后台读取预览行的协议导航结果，读完后列出。
pub(super) struct PlacePreviews {
    /// 读好预览行的各处位置。
    receiver: mpsc::Receiver<Vec<Place>>,
    /// 列出的内容种类。
    kind: PlacesKind,
    /// 被查找的名字。
    name: String,
    /// 发起时的文档和光标位置；读完时用户已换了标签或挪了光标就不再列出。
    origin: Option<(DocumentId, usize)>,
}

impl App {
    /// 查询光标处的协议定义或引用。
    pub(in crate::app) fn lsp_navigate(&mut self, references: bool) -> bool {
        self.lsp_request_places(if references {
            Goal::References
        } else {
            Goal::Definition
        })
    }

    /// 查询光标处的协议上层声明，返回是否已发出请求。
    pub(in crate::app) fn lsp_go_to_declaration(&mut self) -> bool {
        self.lsp_request_places(Goal::Declaration)
    }

    /// 查询光标处的协议实现，返回是否已发出请求。
    pub(in crate::app) fn lsp_go_to_implementation(&mut self) -> bool {
        self.lsp_request_places(Goal::Implementation)
    }

    /// 按指定坐标请求实现（供行号栏 `↓` 箭头点击使用）。
    pub(super) fn lsp_request_implementation_at(
        &mut self,
        position: winc_lsp::Position,
        name: String,
    ) -> bool {
        use features::Feature;

        if !self.editor.active().is_some_and(Document::lsp_attached) {
            return false;
        }
        self.request_lsp(
            Feature::Navigate {
                goal: Goal::Implementation,
                name,
            },
            move |_, caps| {
                caps.implementation
                    .then_some(winc_lsp::Request::Implementation(position))
            },
        )
    }

    /// 按 `goal` 向服务器查询光标处名字的定义、声明、实现或引用，返回是否已发出请求。
    fn lsp_request_places(&mut self, goal: Goal) -> bool {
        use features::Feature;

        if !self.editor.active().is_some_and(Document::lsp_attached) {
            return false;
        }
        let Some(name) = self
            .name_span()
            .and_then(|(start, end)| self.editor.active()?.text_range(start, end))
        else {
            return false;
        };
        self.request_lsp(Feature::Navigate { goal, name }, move |doc, caps| {
            let position = caps
                .encoding
                .position(doc.text().rope()?, doc.selection.head)?;
            match goal {
                Goal::References | Goal::Usages if caps.references => {
                    Some(winc_lsp::Request::References {
                        position,
                        include_declaration: false,
                    })
                }
                Goal::Definition if caps.definition => {
                    Some(winc_lsp::Request::Definition(position))
                }
                Goal::Declaration if caps.declaration => {
                    Some(winc_lsp::Request::Declaration(position))
                }
                Goal::Implementation if caps.implementation => {
                    Some(winc_lsp::Request::Implementation(position))
                }
                _ => None,
            }
        })
    }

    /// 处理服务器报告的位置：只有一处时直接跳转，多处时列出供选择。
    ///
    /// 定义只指向光标所在的名字时改为查询用法。查询失败或没有结果时，定义和引用回退到文本查找；
    /// 从定义上发起的用法查询以服务器为准，只提示没有用法。
    pub(super) fn lsp_navigation_result(
        &mut self,
        goal: Goal,
        name: String,
        encoding: winc_lsp::PositionEncoding,
        result: Result<winc_lsp::Response, winc_lsp::RequestError>,
    ) {
        use winc_lsp::Response;

        self.lsp.previews = None;
        let mut locations = match result {
            Ok(
                Response::Definition(locations)
                | Response::Declaration(locations)
                | Response::Implementation(locations)
                | Response::References(locations),
            ) => locations,
            _ => Vec::new(),
        };
        // 服务器可能重复报告同一位置，列表中只保留首次出现的一项。
        let mut seen = std::collections::HashSet::with_capacity(locations.len());
        locations.retain(|location| {
            let start = location.selection.start;
            seen.insert((location.uri.clone(), start.line, start.character))
        });
        if goal == Goal::Declaration {
            self.filter_self_line(&mut locations);
        }
        if goal == Goal::Definition && self.lsp_points_at_caret(&locations, encoding) {
            if !self.lsp_request_places(Goal::Usages) {
                self.text_definition();
            }
            return;
        }
        let items: Vec<_> = locations
            .into_iter()
            .filter_map(|location| self.lsp_place(location, encoding, &name))
            .collect();
        match (goal, items.as_slice()) {
            (Goal::Definition, []) => return self.text_definition(),
            (Goal::Declaration, []) => {
                return self.hint_at_name(t!("editor-declaration-not-found", name = name.as_str()));
            }
            (Goal::Implementation, []) => {
                return self
                    .hint_at_name(t!("editor-implementation-not-found", name = name.as_str()));
            }
            (Goal::References, []) => return self.text_references(),
            (Goal::Usages, []) => {
                return self.hint_at_name(t!("editor-usages-not-found", name = name.as_str()));
            }
            (_, [only]) => return self.open_place(only, &name),
            _ => {}
        }
        let kind = match goal {
            Goal::Definition => PlacesKind::Definitions,
            Goal::Declaration => PlacesKind::Declarations,
            Goal::Implementation => PlacesKind::Implementations,
            Goal::References | Goal::Usages => PlacesKind::Usages,
        };
        if items.iter().all(|place| place.col.is_some()) {
            return self.list_lsp_places(kind, name, items);
        }
        let origin = self.navigation_here();
        let Some(proxy) = self.link.proxy.clone() else {
            // 测试中没有事件循环，同步读取。
            return self.list_lsp_places(kind, name, read_previews(items));
        };
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(read_previews(items));
            let _ = proxy.send_event(UserEvent::Definitions);
        });
        self.lsp.previews = Some(PlacePreviews {
            receiver,
            kind,
            name,
            origin,
        });
    }

    /// 后台读好预览行后列出协议导航的结果。
    pub(in crate::app) fn poll_lsp_places(&mut self) {
        let Some(previews) = self.lsp.previews.take() else {
            return;
        };
        let items = match previews.receiver.try_recv() {
            Ok(items) => items,
            Err(mpsc::TryRecvError::Empty) => {
                self.lsp.previews = Some(previews);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => return,
        };
        if self.navigation_here() == previews.origin {
            let (kind, name) = (previews.kind, previews.name);
            if self.diff_navigation_doc().is_some() {
                let list = |app: &mut App| app.list_lsp_places(kind, name, items);
                self.in_active_diff(|app| app.in_diff_navigation(list));
            } else {
                self.list_lsp_places(kind, name, items);
            }
            self.request_redraw();
        }
    }

    /// 列出协议导航的多处结果。
    ///
    /// 用法按当前文件在前、其余按路径和行号排列，同一行的几处合并成一项；合并后只剩一处时直接
    /// 跳转。定义保持服务器给出的顺序。
    fn list_lsp_places(&mut self, kind: PlacesKind, name: String, mut items: Vec<Place>) {
        if kind == PlacesKind::Usages {
            let from = self.editor.active().and_then(|doc| doc.path.clone());
            let key = |p: &Place| {
                let range = p.protocol_range.map(|(_, range)| range.start);
                (
                    Some(&p.path) != from.as_ref(),
                    p.relative.clone(),
                    p.line,
                    range,
                )
            };
            items.sort_by_cached_key(key);
            merge_lines(&mut items);
        }
        match items.as_slice() {
            [only] => self.open_place(only, &name),
            _ => self.show_places(kind, name, items),
        }
    }

    /// 过滤掉指向当前文档同一行的自身位置（例如非重写方法的 `textDocument/declaration` 返回自身）。
    pub(super) fn filter_self_line(&self, locations: &mut Vec<winc_lsp::Location>) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(path) = doc.path.as_deref() else {
            return;
        };
        let line = doc.text().line_of(doc.selection.head);
        locations.retain(|location| {
            !(self.lsp_uri_path(&location.uri).as_deref() == Some(path)
                && location.selection.start.line == line)
        });
    }

    /// 供行号栏 `↑` 箭头直接展示缓存好的上层声明目标：1 处直跳，多处弹出 Places 浮窗。
    pub(super) fn open_cached_declarations(
        &mut self,
        name: String,
        encoding: winc_lsp::PositionEncoding,
        locations: Vec<winc_lsp::Location>,
    ) {
        self.lsp_navigation_result(
            Goal::Declaration,
            name,
            encoding,
            Ok(winc_lsp::Response::Declaration(locations)),
        );
    }

    /// `locations` 是否都指向光标所在的名字，即光标原本就在定义上。
    fn lsp_points_at_caret(
        &self,
        locations: &[winc_lsp::Location],
        encoding: winc_lsp::PositionEncoding,
    ) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let (Some(path), Some(rope)) = (doc.path.as_deref(), doc.text().rope()) else {
            return false;
        };
        let Some(caret) = encoding.position(rope, doc.selection.head) else {
            return false;
        };
        !locations.is_empty()
            && locations.iter().all(|location| {
                let range = location.selection;
                self.lsp_uri_path(&location.uri).as_deref() == Some(path)
                    && (range.start..=range.end).contains(&caret)
            })
    }

    /// 为已读入的文档取行预览。尚未读入的文档先以名字作预览，列出前由 [`read_previews`] 补上。
    pub(super) fn lsp_place(
        &self,
        location: winc_lsp::Location,
        encoding: winc_lsp::PositionEncoding,
        name: &str,
    ) -> Option<Place> {
        let path = self.lsp_uri_path(&location.uri)?;
        let range = location.selection;
        let relative = winc_editor::display_path(&path, self.editor.root());
        // 待加载标签也有空的占位 Rope，预览和行号校验需要文件的实际内容。
        if let Some(rope) = self
            .editor
            .documents
            .iter()
            .find(|doc| !doc.is_pending() && doc.path.as_ref() == Some(&path))
            .and_then(|doc| doc.text().rope())
        {
            return place_in(&path, &relative, rope, encoding, range);
        }
        Some(Place {
            path,
            relative,
            line: range.start.line,
            col: None,
            protocol_range: Some((encoding, range)),
            preview: name.to_owned(),
            marks: Vec::new(),
        })
    }
}

/// 返回内容为 `text` 的文件中协议范围 `range` 所在的位置，预览是范围起点所在的那一行。
fn place_in(
    path: &Path,
    relative: &str,
    text: &Rope,
    encoding: winc_lsp::PositionEncoding,
    range: winc_lsp::Range,
) -> Option<Place> {
    let line = range.start.line;
    // 范围的终点可以指向文件末尾，预览的起点必须位于实际存在的行。
    if line >= text.len_lines() {
        return None;
    }
    let chars = encoding.char_range(text, range)?;
    let col = chars.start - text.line_to_char(line);
    let end = chars.end.min(text.line_to_char(line + 1));
    let mut place = local_place(path, relative, text, line, col, end - chars.start);
    place.protocol_range = Some((encoding, range));
    Some(place)
}

/// 为尚未打开的文档读取预览行，每个文件只读一次。
///
/// 超过 [`LARGE_FILE`]、读取失败或不是 UTF-8 的文件仍以名字作预览，大小上限同项目搜索。
fn read_previews(items: Vec<Place>) -> Vec<Place> {
    let mut texts: HashMap<PathBuf, Option<Rope>> = HashMap::new();
    items
        .into_iter()
        .map(|place| {
            let Some((encoding, range)) = place.protocol_range.filter(|_| place.col.is_none())
            else {
                return place;
            };
            let text = texts
                .entry(place.path.clone())
                .or_insert_with(|| read_text(&place.path));
            text.as_ref()
                .and_then(|text| place_in(&place.path, &place.relative, text, encoding, range))
                .unwrap_or(place)
        })
        .collect()
}

/// 读取文件 `path` 的文字；超过 [`LARGE_FILE`] 或不是 UTF-8 时返回 `None`。
fn read_text(path: &Path) -> Option<Rope> {
    if winc_backend::fs::metadata(path).ok()?.len > LARGE_FILE {
        return None;
    }
    let text = winc_backend::fs::read_to_string(path).ok()?;
    Some(Rope::from_str(&text))
}

#[cfg(test)]
mod tests;
