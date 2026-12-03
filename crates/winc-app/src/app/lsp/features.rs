//! 文档请求的排队、取消和版本校验。

use std::time::Duration;

use winc_lsp::{InteractiveResponse, PositionEncoding, Request, RequestError, RequestId, Response};

use super::*;

/// 交互请求的时限（秒，2）。
///
/// 给正在索引的服务器留出应答时间，同时限制等待回退操作的时长。
pub(super) const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

/// 重命名与执行命令的时限（秒，30）。
///
/// 两者要遍历整个工作区，耗时随项目规模增长，大型项目常需数秒；等待期间文档只读，用户可按
/// `Esc` 随时取消，因此取较长的上限，只防止服务器无应答时一直等待。
pub(super) const WORKSPACE_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// 待处理请求的键。同一类别的新查询替换旧查询。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Lane {
    /// 定义和引用共享跳转位置。
    Navigation,
    /// 格式化文档或选区。
    Format,
    /// 查询鼠标或光标处的说明。
    Hover,
    /// 查询当前调用的签名。
    Signature,
    /// 查询文本补全候选。
    Completion,
    /// 获取补全列表中选中候选的说明。
    CompletionDoc,
    /// 光标处可用的代码操作。
    Actions,
    /// 诊断卡片位置上的代码操作。
    CardActions,
    /// 延迟解析单项操作。
    ResolveAction,
    /// 验证和提交符号名称。
    Rename,
    /// 重命名时符号在文档内的其他出现。
    Highlights,
    /// 完整语义标记及增量。
    SemanticFull,
    /// 当前文档的符号。
    Symbols,
    /// 可见范围的语义标记。
    SemanticRange,
    /// 不与其他请求互相替换的单个请求，以请求编号区分。
    Each(RequestId),
}

/// 收到应答后要执行的操作。
pub(super) enum Feature {
    /// 应用格式化结果。
    Format,
    /// 查询鼠标或光标处的说明。
    Hover,
    /// 查询当前调用的签名。
    Signature,
    /// 查询文本补全候选。
    Completion,
    /// 获取已插入候选的附加修改。每次接受候选各自等待应答，继续输入和再次接受都不取消。
    ResolveCompletion(Box<completion::Resolving>),
    /// 获取补全列表中选中候选的说明。
    CompletionDoc {
        /// 候选所属列表的序号。
        serial: u64,
        /// 候选在完整列表中的下标。
        index: usize,
    },
    /// 光标处可用的代码操作。
    Actions,
    /// 诊断卡片位置（字符偏移）上的代码操作，不要求光标未动。
    CardActions(usize),
    /// 延迟解析单项操作。
    ResolveAction,
    /// 验证和提交符号名称。
    Rename,
    /// 查询名称的可编辑范围。
    PrepareRename,
    /// 查询名称（当前文本中的字符范围）在文档内的其他出现，应答后开始就地重命名。
    Highlights(std::ops::Range<usize>),
    /// 更新完整语义标记。
    SemanticFull,
    /// 当前文档的符号。
    Symbols,
    /// 更新指定的可见行。
    SemanticRange(std::ops::Range<usize>),
    /// 查找定义或引用，失败时执行文本查找。
    Navigate {
        /// 查询的目的。
        goal: super::navigation::Goal,
        /// 发起请求时光标所在的名字。
        name: String,
    },
}

impl Feature {
    /// 返回用于取消同类请求的类别。互不替换的请求返回 `None`，以 [`Lane::Each`] 为键保存。
    fn lane(&self) -> Option<Lane> {
        let lane = match self {
            Self::Navigate { .. } => Lane::Navigation,
            Self::Format => Lane::Format,
            Self::Hover => Lane::Hover,
            Self::Signature => Lane::Signature,
            Self::Completion => Lane::Completion,
            Self::ResolveCompletion(_) => return None,
            Self::CompletionDoc { .. } => Lane::CompletionDoc,
            Self::Actions => Lane::Actions,
            Self::CardActions(_) => Lane::CardActions,
            Self::ResolveAction => Lane::ResolveAction,
            Self::PrepareRename | Self::Rename => Lane::Rename,
            Self::Highlights(_) => Lane::Highlights,
            Self::SemanticFull => Lane::SemanticFull,
            Self::Symbols => Lane::Symbols,
            Self::SemanticRange(_) => Lane::SemanticRange,
        };
        Some(lane)
    }
}

/// 一次待处理的查询及其对应的编辑器状态。
pub(super) struct Pending {
    /// 服务器分配空间内的请求编号。
    pub(super) id: RequestId,
    /// 发起查询的文档。
    pub(super) doc: DocumentId,
    /// 发起查询时的文本版本。
    pub(super) revision: u64,
    /// 发起查询时的选区。
    pub(super) selection: winc_core::Selection,
    /// 查询所用的位置编码。
    pub(super) encoding: PositionEncoding,
    /// 应答对应的操作。
    pub(super) feature: Feature,
}

impl App {
    /// 取消此窗口内该类仍未结束的查询。
    pub(super) fn cancel_lsp(&mut self, lane: Lane) {
        let hub = self.lsp_hub();
        let mut hub = hub.borrow_mut();
        for (key, session) in &mut self.lsp.sessions {
            if let Some(pending) = session.requests.remove(&lane) {
                hub.cancel(key, pending.id);
            }
        }
    }

    /// 清除已分离文档的查询缓存和当前可见界面。
    pub(super) fn forget_lsp_features(&mut self, id: DocumentId) {
        self.forget_semantic(id);
        self.forget_symbols(id);
        if self.editor.active().is_some_and(|doc| doc.id == id) || self.lsp.active == Some(id) {
            self.lsp.hover = Default::default();
            self.lsp.signature = Default::default();
            self.lsp.actions = Default::default();
            self.lsp.card = Default::default();
            self.dismiss_lsp_completion();
            self.lsp.completion = Default::default();
            self.cancel_lsp_rename();
            self.caches.sticky_cache = None;
            self.outline_source_changed();
        }
    }

    /// 推进已经启用的语言功能的防抖计时。
    pub(in crate::app) fn lsp_feature_tick(
        &mut self,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        // 就地重命名期间不查询悬停说明、补全等：临时修改不发给服务器。
        if self.lsp_renaming() {
            return None;
        }
        let caps = self.lsp_caps()?;
        let hover = caps.hover;
        let signature = caps.interactive.signature.is_some();
        let completion = caps.completion.is_some();
        let actions = caps.interactive.code_actions;
        let semantic = caps.interactive.semantic.is_some();
        let symbols = caps.interactive.symbols;
        let a = hover.then(|| self.lsp_hover_tick(now)).flatten();
        let b = signature.then(|| self.lsp_signature_tick(now)).flatten();
        let c = completion.then(|| self.lsp_completion_tick(now)).flatten();
        let g = completion
            .then(|| self.lsp_completion_doc_tick(now))
            .flatten();
        let d = actions.then(|| self.lsp_action_tick(now)).flatten();
        let e = semantic.then(|| self.lsp_semantic_tick(now)).flatten();
        let f = symbols.then(|| self.lsp_symbols_tick(now)).flatten();
        a.into_iter()
            .chain(b)
            .chain(c)
            .chain(d)
            .chain(e)
            .chain(f)
            .chain(g)
            .min()
    }

    /// 返回当前文档实际关联的已就绪服务器能力。
    pub(super) fn lsp_caps(&self) -> Option<Rc<Capabilities>> {
        let hub = self.link.shared.lsp.borrow();
        if !hub.running() {
            return None;
        }
        let doc = self.editor.active().filter(|doc| doc.lsp_attached())?;
        let key = self.lsp.key(doc.id)?;
        let server = hub.get(key).filter(|server| !server.stopping)?;
        self.lsp.sessions.get(key)?.documents.get(&doc.id)?;
        server.caps.clone()
    }

    /// 按当前文档的状态构造请求，发送前同步已捕获的修改。
    pub(super) fn request_lsp(
        &mut self,
        feature: Feature,
        make: impl FnOnce(&Document, &Capabilities) -> Option<Request>,
    ) -> bool {
        let Some(id) = self.editor.active().map(|doc| doc.id) else {
            return false;
        };
        self.request_lsp_in(id, feature, make)
    }

    /// 按文档 `id` 的状态构造请求，发送前同步已捕获的修改。
    ///
    /// 临时修改不发给服务器：处于临时编辑中的文档只发出确认重命名的请求，且不同步修改，服务器的
    /// 文本仍是开始重命名之前的内容。
    pub(super) fn request_lsp_in(
        &mut self,
        id: DocumentId,
        feature: Feature,
        make: impl FnOnce(&Document, &Capabilities) -> Option<Request>,
    ) -> bool {
        let owner = self.lsp_owner();
        let hub = self.lsp_hub();
        let mut hub = hub.borrow_mut();
        let renaming = matches!(feature, Feature::Rename);
        let Some(doc) = (self.editor.document_mut(id))
            .filter(|doc| doc.lsp_attached() && (renaming || !doc.in_provisional()))
        else {
            return false;
        };
        let Some(key) = self
            .lsp
            .probes
            .get(&doc.id)
            .and_then(|probe| probe.server.as_ref().ok())
        else {
            return false;
        };
        let Some(caps) = hub
            .get(key)
            .filter(|s| !s.stopping)
            .and_then(|s| s.caps.clone())
        else {
            return false;
        };
        let Some(session) = self.lsp.sessions.get_mut(key) else {
            return false;
        };
        if !session.documents.contains_key(&doc.id) {
            return false;
        }
        let lane = feature.lane();
        if let Some(old) = lane.and_then(|lane| session.requests.remove(&lane)) {
            hub.cancel(key, old.id);
        }
        let Some(request) = make(doc, &caps) else {
            return false;
        };
        let Some(sent) = session.documents.get_mut(&doc.id) else {
            return false;
        };
        if sent.revision != doc.revision
            && !doc.in_provisional()
            && let Some(client) = hub.get(key).and_then(|s| s.client.as_ref())
        {
            send_changes(client, doc, sent);
        }
        let Some(id) = hub.request(key, owner, sent.uri.clone(), doc.revision, request) else {
            return false;
        };
        session.requests.insert(
            lane.unwrap_or(Lane::Each(id)),
            Pending {
                id,
                doc: doc.id,
                revision: doc.revision,
                selection: doc.selection,
                encoding: caps.encoding,
                feature,
            },
        );
        true
    }

    /// 只处理当前可见文档上仍与查询匹配的应答。
    pub(super) fn lsp_response(
        &mut self,
        wake: u64,
        pending: Pending,
        result: Result<Response, RequestError>,
    ) {
        let feature = match pending.feature {
            Feature::Symbols => {
                if let Ok(Response::Interactive(InteractiveResponse::Symbols(symbols))) = result {
                    self.accept_lsp_symbols(
                        pending.doc,
                        pending.revision,
                        pending.encoding,
                        symbols,
                    );
                }
                return;
            }
            // 卡片位置与光标无关，由卡片的查询依据核对。
            Feature::CardActions(at) => {
                let actions = match result {
                    Ok(Response::Interactive(InteractiveResponse::Actions(actions))) => actions,
                    _ => Vec::new(),
                };
                let key = (pending.doc, pending.revision, at);
                self.lsp_card_actions_result(wake, key, actions);
                return;
            }
            // 主编辑已经插入，附加修改映射过此后的输入，不要求版本和选区未变。
            Feature::ResolveCompletion(resolving) => {
                if let Ok(Response::Resolved(item)) = result {
                    self.lsp_completion_resolved(*resolving, *item);
                }
                return;
            }
            // 说明属于候选列表，由列表序号核对；列表随输入本地筛选时版本已变，说明仍然有效。
            Feature::CompletionDoc { serial, index } => {
                let item = match result {
                    Ok(Response::Resolved(item)) => Some(*item),
                    _ => None,
                };
                self.lsp_completion_doc_result(serial, index, item);
                return;
            }
            // 查询失败时只编辑名称本身；文档、版本或选区已变时放弃重命名。
            Feature::Highlights(span) => {
                let ranges = match result {
                    Ok(Response::Interactive(InteractiveResponse::Highlights(ranges))) => ranges,
                    _ => Vec::new(),
                };
                if self.editor.active().is_some_and(|doc| {
                    (doc.id, doc.revision, doc.selection)
                        == (pending.doc, pending.revision, pending.selection)
                }) {
                    self.lsp_rename_highlights(span, pending.encoding, ranges);
                }
                return;
            }
            // 由等待应答的重命名核对文档；失败、拒绝和超时都按没有编辑处理。
            Feature::Rename => {
                let edit = match result {
                    Ok(Response::Interactive(InteractiveResponse::Rename(edit))) => edit,
                    _ => None,
                };
                self.lsp_rename_response(wake, pending.doc, edit);
                return;
            }
            feature => feature,
        };
        let pending = Pending { feature, ..pending };
        let viewport = match &pending.feature {
            Feature::SemanticFull => Some(None),
            Feature::SemanticRange(range) => Some(Some(range.clone())),
            _ => None,
        };
        if let Some(range) = viewport {
            let current = (self.editor.document(pending.doc))
                .is_some_and(|doc| doc.revision == pending.revision);
            match result {
                Ok(Response::Interactive(
                    InteractiveResponse::SemanticFull(tokens)
                    | InteractiveResponse::SemanticRange(tokens),
                )) if current => self.lsp_semantic_result(wake, &pending, tokens, range),
                // 可见范围在滚动时重新请求；全文只在编辑后请求，失败时需要重试。
                Err(RequestError::Server(_) | RequestError::Timeout) if range.is_none() => {
                    self.lsp_semantic_failed(&pending);
                }
                _ => {}
            }
            return;
        }
        // 差异的光标在右侧文件中时，请求来自该文件的文档（见 `App::in_diff_navigation`）。
        let in_diff = self.diff_navigation_doc();
        let from_diff = in_diff.is_some();
        if !in_diff.or_else(|| self.editor.active()).is_some_and(|doc| {
            doc.id == pending.doc
                && doc.revision == pending.revision
                && doc.selection == pending.selection
        }) {
            return;
        }
        // 从差异中发起的只有导航：结果在该文件的文档中处理。
        if from_diff {
            if let Feature::Navigate { goal, name } = pending.feature {
                let encoding = pending.encoding;
                self.in_active_diff(|app| {
                    app.in_diff_navigation(|app| {
                        app.lsp_navigation_result(goal, name, encoding, result)
                    })
                });
            }
            return;
        }
        match pending.feature {
            Feature::SemanticFull
            | Feature::SemanticRange(_)
            | Feature::Symbols
            | Feature::CardActions(_)
            | Feature::ResolveCompletion(_)
            | Feature::CompletionDoc { .. }
            | Feature::Highlights(_)
            | Feature::Rename => unreachable!(),
            Feature::PrepareRename => {
                let target = match result {
                    Ok(Response::Interactive(InteractiveResponse::PrepareRename(target))) => target,
                    _ => None,
                };
                self.lsp_rename_target(pending.encoding, target);
            }
            Feature::Actions => {
                let actions = match result {
                    Ok(Response::Interactive(InteractiveResponse::Actions(actions))) => actions,
                    _ => Vec::new(),
                };
                self.lsp_actions_result(wake, actions);
            }
            Feature::ResolveAction => {
                if let Ok(Response::Interactive(InteractiveResponse::ResolvedAction(action))) =
                    result
                    && let Some(key) = self.lsp.key(pending.doc).cloned()
                {
                    self.apply_lsp_action(key, wake, *action);
                } else {
                    self.hint_at_name(t!("lsp-edit-failed"));
                }
            }

            Feature::Completion => {
                let list = match result {
                    Ok(Response::Completion(list)) => list,
                    _ => None,
                };
                self.lsp_completion_result(pending.encoding, list);
            }

            Feature::Signature => {
                let signature = match result {
                    Ok(Response::Interactive(InteractiveResponse::Signature(signature))) => {
                        signature
                    }
                    _ => None,
                };
                self.lsp_signature_result(signature);
            }

            Feature::Hover => {
                let hover = match result {
                    Ok(Response::Hover(hover)) => hover,
                    _ => None,
                };
                self.lsp_hover_result(pending.encoding, hover);
            }

            Feature::Format => {
                if let Ok(Response::Interactive(InteractiveResponse::Format(edits))) = result
                    && self.lsp_format_result(pending.encoding, edits).is_some()
                {
                    return;
                }
                self.hint_at_name(t!("lsp-format-failed"));
            }

            Feature::Navigate { goal, name } => {
                self.lsp_navigation_result(goal, name, pending.encoding, result);
            }
        }
    }
}
