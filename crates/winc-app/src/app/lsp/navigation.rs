//! 在诊断之间跳转，以及转到定义、转到实现、查找引用的协议结果。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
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
    /// 转到实现：只以服务器的结果为准，没有结果时提示，不回退到文本查找。
    Implementation,
    /// 转到接口或父类/父方法（实现类/实现方法 → 接口/父类）。
    Super,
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

    /// 转到光标处符号的实现。只由语言服务器查找，同名但无关的文本不算实现。
    pub(in crate::app) fn go_to_implementation(&mut self) {
        if self.navigate_in_diff_action(Self::go_to_implementation) {
            return;
        }
        if !self.lsp_implementation_available() {
            self.hint_at_name(t!("editor-implementation-unavailable"));
        } else if !self.lsp_request_places(Goal::Implementation) {
            self.hint_at_name(t!("editor-definition-no-name"));
        }
    }

    /// 转到光标处符号对应的接口或父类（`⌘U`）。
    pub(in crate::app) fn go_to_super(&mut self) {
        if self.navigate_in_diff_action(Self::go_to_super) {
            return;
        }
        if !self.lsp_super_available() {
            self.hint_at_name(t!("lsp-supertypes-unsupported"));
        } else if !self.lsp_request_places(Goal::Super) {
            self.hint_at_name(t!("editor-definition-no-name"));
        }
    }

    /// 当前文档是否关联了支持查找实现的已就绪服务器。
    pub(in crate::app) fn lsp_implementation_available(&self) -> bool {
        self.lsp_any(|caps| caps.implementation || caps.interactive.type_hierarchy)
    }

    /// 当前文档是否关联了支持跳转到接口或父类的已就绪服务器。
    pub(in crate::app) fn lsp_super_available(&self) -> bool {
        self.lsp_any(|caps| {
            caps.interactive.type_hierarchy || caps.implementation || caps.definition
        })
    }

    /// 按 `goal` 向服务器查询光标处名字的定义、实现、接口或引用，返回是否已发出请求。
    fn lsp_request_places(&mut self, goal: Goal) -> bool {
        use features::Feature;
        use winc_lsp::{InteractiveRequest, Request};

        let Some(doc) = self.editor.active().filter(|doc| doc.lsp_attached()) else {
            return false;
        };
        let Some(name) = self
            .name_span()
            .and_then(|(start, end)| doc.text_range(start, end))
        else {
            return false;
        };
        let doc_id = doc.id;
        let offset = doc.selection.head;
        let parent_type = doc.text().rope().and_then(|rope| {
            let line = rope.char_to_line(offset.min(rope.len_chars()));
            let (_, syms) = self.lsp_symbol_tree(doc_id)?;
            syms.iter()
                .find(|s| s.line == line && matches!(s.kind, 6 | 12))
                .and_then(|s| s.parent_type)
        });

        // 从实现方法向上跳转到接口/父类方法：先准备所属类型的层级条目。
        if goal == Goal::Super
            && let Some((parent_line, parent_col)) = parent_type
            && self.lsp_any(|caps| caps.interactive.type_hierarchy)
        {
            return self.request_lsp(Feature::SuperMethodPrep { name }, move |doc, caps| {
                if !caps.interactive.type_hierarchy {
                    return None;
                }
                let rope = doc.text().rope()?;
                let parent_offset = rope
                    .try_line_to_char(parent_line)
                    .ok()?
                    .saturating_add(parent_col);
                let position = caps.encoding.position(rope, parent_offset)?;
                Some(Request::Interactive(
                    InteractiveRequest::PrepareTypeHierarchy(position),
                ))
            });
        }

        self.request_lsp(Feature::Navigate { goal, name }, move |doc, caps| {
            let rope = doc.text().rope()?;
            let position = caps.encoding.position(rope, doc.selection.head)?;
            match goal {
                Goal::References | Goal::Usages if caps.references => Some(Request::References {
                    position,
                    include_declaration: false,
                }),
                Goal::Definition if caps.definition => Some(Request::Definition(position)),
                Goal::Implementation if caps.implementation => {
                    Some(Request::Implementation(position))
                }
                Goal::Implementation | Goal::Super if caps.interactive.type_hierarchy => Some(
                    Request::Interactive(InteractiveRequest::PrepareTypeHierarchy(position)),
                ),
                Goal::Super if caps.definition => {
                    let line = rope.char_to_line(doc.selection.head.min(rope.len_chars()));
                    if let Some(col) = super_token_col(rope, line) {
                        let target_offset = rope.try_line_to_char(line).ok()?.saturating_add(col);
                        let target_pos = caps.encoding.position(rope, target_offset)?;
                        Some(Request::Definition(target_pos))
                    } else if caps.implementation {
                        Some(Request::Implementation(position))
                    } else {
                        None
                    }
                }
                Goal::Super if caps.implementation => Some(Request::Implementation(position)),
                _ => None,
            }
        })
    }

    /// 处理服务器报告的位置：只有一处时直接跳转，多处时列出供选择。
    ///
    /// 定义只指向光标所在的名字时改为查询用法。查询失败或没有结果时，定义和引用回退到文本查找；
    /// 实现、接口与从定义上发起的用法查询以服务器为准，只提示没有结果。
    pub(super) fn lsp_navigation_result(
        &mut self,
        goal: Goal,
        name: String,
        encoding: winc_lsp::PositionEncoding,
        result: Result<winc_lsp::Response, winc_lsp::RequestError>,
    ) {
        use winc_lsp::{InteractiveRequest, InteractiveResponse, Request, Response};

        self.lsp.previews = None;
        if let Ok(Response::Interactive(InteractiveResponse::TypeHierarchy(items))) = result {
            let Some(item) = items.into_iter().next() else {
                let msg = match goal {
                    Goal::Implementation => {
                        t!("editor-implementation-not-found", name = name.as_str())
                    }
                    _ => t!("lsp-supertypes-not-found", name = name.as_str()),
                };
                self.hint_at_name(msg);
                return;
            };
            self.request_lsp(
                features::Feature::NavigateHierarchy { goal, name },
                move |_, caps| {
                    caps.interactive.type_hierarchy.then(|| {
                        let req = match goal {
                            Goal::Implementation => {
                                InteractiveRequest::TypeHierarchySubtypes(Box::new(item.clone()))
                            }
                            _ => {
                                InteractiveRequest::TypeHierarchySupertypes(Box::new(item.clone()))
                            }
                        };
                        Request::Interactive(req)
                    })
                },
            );
            return;
        }
        let locations = match result {
            Ok(
                Response::Definition(locations)
                | Response::Implementation(locations)
                | Response::References(locations),
            ) => locations,
            _ => Vec::new(),
        };
        self.finish_navigation_locations(goal, name, encoding, locations);
    }

    /// 接收 `typeHierarchy/supertypes` 或 `typeHierarchy/subtypes` 结果并跳转或弹出列表。
    pub(super) fn lsp_hierarchy_result(
        &mut self,
        goal: Goal,
        name: String,
        encoding: winc_lsp::PositionEncoding,
        result: Result<winc_lsp::Response, winc_lsp::RequestError>,
    ) {
        use winc_lsp::{InteractiveResponse, Response};

        self.lsp.previews = None;
        let locations = match result {
            Ok(Response::Interactive(InteractiveResponse::TypeHierarchy(items))) => items
                .into_iter()
                .map(winc_lsp::TypeHierarchyItem::into_location)
                .collect(),
            _ => Vec::new(),
        };
        self.finish_navigation_locations(goal, name, encoding, locations);
    }

    /// 方法向上找父接口方法：收到所属类型准备条目后查询 `supertypes`。
    pub(super) fn lsp_super_method_prep_result(
        &mut self,
        name: String,
        result: Result<winc_lsp::Response, winc_lsp::RequestError>,
    ) {
        use winc_lsp::{InteractiveRequest, InteractiveResponse, Request, Response};

        self.lsp.previews = None;
        let items = match result {
            Ok(Response::Interactive(InteractiveResponse::TypeHierarchy(items))) => items,
            _ => Vec::new(),
        };
        let Some(item) = items.into_iter().next() else {
            self.hint_at_name(t!("lsp-supertypes-not-found", name = name.as_str()));
            return;
        };
        self.request_lsp(
            features::Feature::SuperMethodSupertypes {
                name,
                depth: 2,
                queue: Vec::new(),
            },
            move |_, caps| {
                caps.interactive.type_hierarchy.then(|| {
                    Request::Interactive(InteractiveRequest::TypeHierarchySupertypes(Box::new(
                        item.clone(),
                    )))
                })
            },
        );
    }

    /// 方法向上找父接口方法：在父类型范围中定位同名方法（找不到时自动向上扩展最多两层父类型）。
    pub(super) fn lsp_super_method_supertypes_result(
        &mut self,
        name: String,
        depth: u8,
        mut queue: Vec<winc_lsp::TypeHierarchyItem>,
        encoding: winc_lsp::PositionEncoding,
        result: Result<winc_lsp::Response, winc_lsp::RequestError>,
    ) {
        use winc_lsp::{InteractiveRequest, InteractiveResponse, Request, Response};

        self.lsp.previews = None;
        let supertypes = match result {
            Ok(Response::Interactive(InteractiveResponse::TypeHierarchy(items))) => items,
            _ => Vec::new(),
        };
        let method_name = method_base_name(&name).to_owned();
        if supertypes.is_empty() && queue.is_empty() {
            self.hint_at_name(t!("lsp-supertypes-not-found", name = name.as_str()));
            return;
        }
        let root = self.editor.root().map(Path::to_path_buf);
        let mut specs = Vec::with_capacity(supertypes.len());
        let mut next_hops = Vec::new();
        for item in supertypes {
            let is_java_object = item.name == "Object"
                || item.name == "java.lang.Object"
                || item.uri.ends_with("java/lang/Object.java");
            if !is_java_object && depth > 0 {
                next_hops.push(item.clone());
            }
            let Some(path) = self.lsp_uri_path(&item.uri) else {
                continue;
            };
            let relative = winc_editor::display_path(&path, root.as_deref());
            let open = self
                .editor
                .documents
                .iter()
                .find(|d| !d.is_pending() && d.path.as_ref() == Some(&path))
                .and_then(|d| d.text().rope().cloned());
            specs.push((path, relative, item.name, item.range, item.selection, open));
        }
        let found = resolve_super_methods(specs, &method_name, encoding);
        if !found.is_empty() {
            self.list_lsp_places(PlacesKind::Supertypes, name, found);
            return;
        }
        if queue.is_empty() && depth > 0 && !next_hops.is_empty() {
            queue = next_hops;
        }
        if let Some(next_item) = queue.first().cloned() {
            let rest = queue[1..].to_vec();
            let next_depth = depth.saturating_sub(1);
            let sent = self.request_lsp(
                features::Feature::SuperMethodSupertypes {
                    name: name.clone(),
                    depth: next_depth,
                    queue: rest,
                },
                move |_, caps| {
                    caps.interactive.type_hierarchy.then(|| {
                        Request::Interactive(InteractiveRequest::TypeHierarchySupertypes(Box::new(
                            next_item.clone(),
                        )))
                    })
                },
            );
            if sent {
                return;
            }
        }
        self.hint_at_name(t!("lsp-supertypes-not-found", name = name.as_str()));
    }

    fn finish_navigation_locations(
        &mut self,
        goal: Goal,
        name: String,
        encoding: winc_lsp::PositionEncoding,
        mut locations: Vec<winc_lsp::Location>,
    ) {
        // 服务器可能重复报告同一位置，列表中只保留首次出现的一项。
        let mut seen = std::collections::HashSet::with_capacity(locations.len());
        locations.retain(|location| {
            let start = location.selection.start;
            seen.insert((location.uri.clone(), start.line, start.character))
        });
        if matches!(goal, Goal::Implementation | Goal::Super)
            && let Some(doc) = self.editor.active()
            && let Some(path) = doc.path.as_deref()
            && let Some(rope) = doc.text().rope()
        {
            let caret_line = rope.char_to_line(doc.selection.head.min(rope.len_chars()));
            locations.retain(|loc| {
                self.lsp_uri_path(&loc.uri).as_deref() != Some(path)
                    || loc.selection.start.line != caret_line
            });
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
            (Goal::References, []) => return self.text_references(),
            (Goal::Usages, []) => {
                return self.hint_at_name(t!("editor-usages-not-found", name = name.as_str()));
            }
            (Goal::Implementation, []) => {
                let hint = t!("editor-implementation-not-found", name = name.as_str());
                return self.hint_at_name(hint);
            }
            (Goal::Super, []) => {
                return self.hint_at_name(t!("lsp-supertypes-not-found", name = name.as_str()));
            }
            (_, [only]) => return self.open_place(only, &name),
            _ => {}
        }
        let kind = match goal {
            Goal::Definition => PlacesKind::Definitions,
            Goal::Implementation => PlacesKind::Implementations,
            Goal::Super => PlacesKind::Supertypes,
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
    /// 跳转。定义和实现保持服务器给出的顺序。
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
    let line_start = text.try_line_to_char(line).ok()?;
    let next_start = text
        .try_line_to_char(line.saturating_add(1))
        .unwrap_or_else(|_| text.len_chars());
    let col = chars.start.saturating_sub(line_start);
    let end = chars.end.min(next_start).max(chars.start);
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

/// 在各父类型源码范围中寻找名为 `method` 的方法声明；已读取源码但不含该方法的父类型
/// （例如 Java 隐式基类 `Object`）会被过滤掉，仅当所有父类型都无法本地读取时保留非 `Object`
/// 条目的定位。
fn resolve_super_methods(
    specs: Vec<(
        PathBuf,
        String,
        String,
        winc_lsp::Range,
        winc_lsp::Range,
        Option<Rope>,
    )>,
    method: &str,
    encoding: winc_lsp::PositionEncoding,
) -> Vec<Place> {
    let mut texts: HashMap<PathBuf, Option<Rope>> = HashMap::new();
    let mut places = Vec::new();
    let mut fallback_unreadable = Vec::new();
    for (path, relative, type_name, range, selection, open) in specs {
        if let Some(rope) = open {
            texts.insert(path.clone(), Some(rope));
        }
        let text = texts
            .entry(path.clone())
            .or_insert_with(|| read_text(&path));
        let Some(rope) = text.as_ref() else {
            let is_java_object = type_name == "Object"
                || type_name == "java.lang.Object"
                || path.ends_with("java/lang/Object.java");
            if !is_java_object || is_object_method(method) {
                fallback_unreadable.push(Place {
                    path,
                    relative,
                    line: selection.start.line,
                    col: None,
                    protocol_range: Some((encoding, selection)),
                    preview: method.to_owned(),
                    marks: Vec::new(),
                });
            }
            continue;
        };
        let start = range.start.line.min(rope.len_lines());
        let end = range.end.line.saturating_add(1).min(rope.len_lines());
        for line_idx in start..end {
            let line = rope.line(line_idx).to_string();
            if let Some(col) = find_method_decl_col(&line, method) {
                places.push(local_place(
                    &path,
                    &relative,
                    rope,
                    line_idx,
                    col,
                    method.chars().count(),
                ));
                break;
            }
        }
    }
    if places.is_empty() {
        fallback_unreadable
    } else {
        places
    }
}

fn is_object_method(method: &str) -> bool {
    matches!(
        method,
        "toString"
            | "equals"
            | "hashCode"
            | "clone"
            | "finalize"
            | "getClass"
            | "notify"
            | "notifyAll"
            | "wait"
    )
}

/// 在单行文本中查找名为 `method` 且后面紧跟参数列表或泛型的方法声明列（字符偏移）。
fn find_method_decl_col(line: &str, method: &str) -> Option<usize> {
    let trimmed = line.trim();
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
        return None;
    }
    let bytes = line.as_bytes();
    let mut start = 0;
    while let Some(pos) = line[start..].find(method) {
        let abs = start + pos;
        let before_ident =
            abs == 0 || !(bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_');
        let prev = line[..abs].trim_end();
        let member_call = prev.ends_with('.') || prev.ends_with("::") || prev.ends_with('=');
        let after_idx = abs + method.len();
        let after = after_idx >= line.len()
            || !(bytes[after_idx].is_ascii_alphanumeric() || bytes[after_idx] == b'_');
        if before_ident && !member_call && after {
            let rest = line[after_idx..].trim_start();
            if rest.starts_with('(') || rest.starts_with('<') {
                return Some(line[..abs].chars().count());
            }
        }
        start = after_idx;
    }
    None
}

fn method_base_name(name: &str) -> &str {
    name.split(['(', '<', ' ']).next().unwrap_or(name).trim()
}

/// 当服务器不支持 `typeHierarchy` 时，尝试在声明行中寻找父接口或父类名所在的字符列，
/// 供 `textDocument/definition` 回退跳转。
fn super_token_col(rope: &Rope, line: usize) -> Option<usize> {
    let text = rope.get_line(line).map(|slice| slice.to_string())?;
    let is_ident_start = |b: u8| b.is_ascii_alphabetic() || b == b'_' || b == b'$';
    let is_ident_cont = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let has_word = |haystack: &str, word: &str| {
        let bytes = haystack.as_bytes();
        let mut start = 0;
        while let Some(pos) = haystack[start..].find(word) {
            let abs = start + pos;
            let before = abs == 0 || !is_ident_cont(bytes[abs - 1]);
            let after_idx = abs + word.len();
            let after = after_idx >= haystack.len() || !is_ident_cont(bytes[after_idx]);
            if before && after {
                return true;
            }
            start = after_idx;
        }
        false
    };
    let after_kw = |kw: &str| -> Option<usize> {
        let mut start = 0;
        while let Some(pos) = text[start..].find(kw) {
            let abs = start + pos;
            let before = abs == 0 || !is_ident_cont(text.as_bytes()[abs - 1]);
            let after_idx = abs + kw.len();
            let after = after_idx >= text.len() || !is_ident_cont(text.as_bytes()[after_idx]);
            if before && after {
                return Some(after_idx);
            }
            start = after_idx;
        }
        None
    };
    let byte_start = after_kw("implements")
        .or_else(|| after_kw("extends"))
        .or_else(|| {
            (has_word(&text, "impl") && has_word(&text, "for")).then(|| after_kw("impl"))?
        })
        .or_else(|| {
            let bytes = text.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b':' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b':' {
                        i += 2;
                        continue;
                    }
                    return Some(i + 1);
                }
                i += 1;
            }
            None
        })?;
    let mut i = byte_start;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        if is_ident_start(bytes[i]) {
            let mut j = i + 1;
            while j < bytes.len() && is_ident_cont(bytes[j]) {
                j += 1;
            }
            let ident = &text[i..j];
            if matches!(ident, "public" | "protected" | "private" | "virtual") {
                i = j;
                continue;
            }
            return Some(text[..i].chars().count());
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests;
