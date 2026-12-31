//! 代码插件转换悬停说明：`winc/hover` 请求的发出，以及应答的解读。卡片的更新见
//! `lsp::hover::plugin`。

use winc_editor::{Document, DocumentId};
use winc_i18n::t;
use winc_lsp::{Markup, MarkupKind};

use super::completion::MAX_REPLY;
use super::editor::point;
use super::messages::clip;
use super::*;

/// 请求的方法名。
const METHOD: &str = "winc/hover";

/// 解读应答正文 `body`，没有给出内容时返回 `None`。
fn parse_reply(body: &str) -> Result<Option<Vec<Markup>>, String> {
    let bad = || t!("plugin-log-code-hover-bad-reply").to_owned();
    if body.len() > MAX_REPLY {
        return Err(t!("plugin-log-code-completion-too-large").to_owned());
    }
    let message = Json::parse(body).ok_or_else(bad)?;
    if let Some(error) = message.get("error") {
        let reason = error.get("message").and_then(Json::as_str).unwrap_or("");
        return Err(clip(reason, messages::MAX_TEXT));
    }
    let result = match message.get("result") {
        None | Some(Json::Null) => return Ok(None),
        Some(result) => result,
    };
    let contents = (result.get("contents").and_then(Json::as_array)).ok_or_else(bad)?;
    let item = |item: &Json| {
        let kind = match item.get("kind")?.as_str()? {
            "markdown" => MarkupKind::Markdown,
            "plaintext" => MarkupKind::PlainText,
            _ => return None,
        };
        let value = item.get("value")?.as_str()?.to_owned();
        Some(Markup { kind, value })
    };
    let contents = contents.iter().map(item).collect::<Option<_>>();
    contents.map(Some).ok_or_else(bad)
}

/// 发给插件的一段说明 `item`。指定语言的源码写成 Markdown 代码块。
fn brief(item: &Markup) -> Json {
    let (kind, value) = match &item.kind {
        MarkupKind::Markdown => ("markdown", item.value.clone()),
        MarkupKind::PlainText => ("plaintext", item.value.clone()),
        MarkupKind::Code(lang) => {
            let ticks = (item.value.split(|c| c != '`').map(str::len).max()).unwrap_or(0);
            let fence = "`".repeat(ticks.max(2) + 1);
            (
                "markdown",
                format!("{fence}{lang}\n{}\n{fence}", item.value),
            )
        }
    };
    Json::object([
        ("kind", Json::String(kind.to_owned())),
        ("value", Json::String(value)),
    ])
}

impl App {
    /// 转换文档 `doc` 的说明、且正在跟踪它的插件，按插件标识排序。
    pub(in crate::app) fn code_hover_providers(&self, doc: &Document) -> Vec<(Arc<str>, u64)> {
        let Some(plugins) = self.plugins.as_ref() else {
            return Vec::new();
        };
        let language = doc.highlighter.language().id;
        (plugins.active.code.iter())
            .filter(|(_, spec)| {
                spec.hover
                    .iter()
                    .any(|each| each == "*" || each == language)
            })
            .filter_map(|(name, _)| {
                let generation = self.code_document_generation(name, doc)?;
                Some((Arc::from(name.as_str()), generation))
            })
            .collect()
    }

    /// 请插件 `plugin` 转换文档 `id` 中字符位置 `at` 处的说明 `contents`，返回插件进程的启动序号
    /// 和请求序号。插件没有持有文档的当前版本或无法接收时返回 `None`。
    pub(in crate::app) fn code_hover_ask(
        &mut self,
        plugin: &str,
        (id, at): (DocumentId, usize),
        contents: &[Markup],
    ) -> Option<(u64, u64)> {
        let doc = self.editor.document(id)?;
        let revision = doc.revision;
        let fields = vec![
            ("document", Json::Number(id.0 as f64)),
            ("revision", Json::Number(revision as f64)),
            ("position", point(doc.text().rope()?, at)),
            (
                "contents",
                Json::Array(contents.iter().map(brief).collect()),
            ),
        ];
        self.code_document_ask(plugin, (id, revision), METHOD, fields)
    }

    /// 插件 `plugin` 以 `body` 应答了请求 `id`，正文过大时为 `None`。请求是等待中的说明转换时
    /// 更新卡片并返回真。
    pub(super) fn code_hover_reply(&mut self, plugin: &str, id: u64, body: Option<&str>) -> bool {
        let running = (self.plugins.as_ref()).and_then(|p| p.code.running.get(plugin));
        let Some(call) = running.map(|process| (process.generation, id)) else {
            return false;
        };
        let Some(i) = self.lsp_hover_waiting(plugin, call) else {
            return false;
        };
        let outcome = match body {
            Some(body) => parse_reply(body),
            None => Err(t!("plugin-log-code-completion-too-large").to_owned()),
        };
        if let Err(reason) = &outcome {
            let line = t!(
                "plugin-log-code-request-failed",
                method = METHOD,
                reason = reason.as_str()
            );
            self.code_log(plugin, &line);
        }
        self.lsp_hover_transformed(i, outcome.ok().flatten());
        true
    }
}

#[cfg(test)]
impl App {
    /// 模拟一个跟踪 Rust 文档并转换其悬停说明的插件。
    pub(in crate::app) fn code_fake_hover(&mut self, plugin: &str) {
        self.code_fake_documents(plugin, &["rust"]);
        self.code_fake_plugin(plugin).unwrap().hover = vec!["rust".into()];
        self.code_fake_start(plugin, "test");
    }
}
