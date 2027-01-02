//! 插件关闭自己页面的请求 `winc/closePage`。

use super::editor::Failure;
use super::messages::{Reason, Request, read_tab};
use super::*;

const METHOD: &str = "winc/closePage";

/// 读取 `winc/closePage` 的参数。
pub(super) fn close_page(params: &Json) -> Result<Request, Reason> {
    let bad = |field| Reason::BadParams {
        method: METHOD,
        field,
    };
    let page = (params.get("page").and_then(Json::as_str))
        .filter(|page| !page.is_empty())
        .ok_or_else(|| bad("page"))?
        .to_owned();
    let tab = read_tab(params).ok_or_else(|| bad("tab"))?;
    Ok(Request::ClosePage { page, tab })
}

impl App {
    /// 关闭插件 `plugin` 自己的页面 `name` 的全部标签，`tab` 有值时只关闭这个编号的标签。编辑区
    /// 的标签有未保存的修改时照常询问，终端停靠栏中的标签直接关闭。
    ///
    /// 侧栏、收缩栏、右侧面板中的页面和跟随文档的预览不是标签，不能关闭。没有可关闭的标签或标签
    /// 中正在组字时返回错误，不关闭任何标签。
    pub(super) fn code_close_page(
        &mut self,
        plugin: &str,
        name: &str,
        tab: Option<u64>,
    ) -> Result<Json, (i32, String)> {
        let tabs = (self.plugins.as_ref()).and_then(|plugins| plugins.pages.tabs(plugin, name));
        let (docked, tabs): (Vec<DocumentId>, Vec<DocumentId>) = (tabs.into_iter().flatten())
            .filter(|&&id| tab.is_none_or(|tab| tab == id))
            .filter_map(|&id| self.plugin_page(DocumentId(id)))
            .filter(|page| !page.detached())
            .filter(|page| page.dock || self.editor.page_index(page.doc).is_some())
            .map(|page| page.doc)
            .partition(|&doc| self.plugin_page(doc).is_some_and(|page| page.dock));
        if docked.is_empty() && tabs.is_empty() {
            return Err((host::FAILED, t!("plugin-log-code-page-not-open").to_owned()));
        }
        if (self.composing_page()).is_some_and(|doc| docked.contains(&doc) || tabs.contains(&doc)) {
            let failure = Failure::Composing;
            return Err((failure.code(), failure.text()));
        }
        self.close_dock_pages(docked);
        self.request_close_documents(tabs);
        Ok(Json::Null)
    }
}
