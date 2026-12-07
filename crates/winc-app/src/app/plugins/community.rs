//! 社区插件列表的获取、解析、内存缓存与界面交互。

use winc_config::Json;
use winc_config::plugin::valid_git_url;
use winc_i18n::t;

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::layout::{CommunityListed, CommunityPluginRow, CommunityView};
use crate::web::Failure;

pub(super) mod github;
pub(super) mod overview;
pub(super) mod readme;
pub(super) mod token;

/// 搜索带有 `winc-plugin` 标签的 GitHub 仓库接口地址。
pub(crate) const SEARCH_URL: &str = "https://api.github.com/search/repositories?q=topic:winc-plugin+fork:false+archived:false&sort=stars&order=desc&per_page=100";

/// 请求社区插件列表的等待上限（秒）。
const FETCH_TIMEOUT: u64 = 15;

/// 响应体的长度上限（字节），2 MiB。
pub(crate) const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

/// 仓库名称的最大字符数。
const MAX_NAME_CHARS: usize = 120;

/// 仓库简介的最大字符数。
pub(crate) const MAX_DESCRIPTION_CHARS: usize = 160;

/// 社区插件列表中的一条仓库记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityPlugin {
    /// 仓库全名（`owner/name`）。
    pub full_name: String,
    /// 清理控制字符并截断后的仓库简介。
    pub description: String,
    /// 仓库的星标数量。
    pub stars: u64,
    /// 最近推送日期（`YYYY-MM-DD`），未知时为空。
    pub pushed_at: String,
    /// 仓库主页地址（`https://`）。
    pub html_url: String,
    /// 仓库克隆地址（`https://`）。
    pub clone_url: String,
}

/// 加载社区插件列表失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommunityError {
    /// GitHub 接口触发速率限制。`without_token` 为真时这次接口请求没有带令牌，带上令牌可以
    /// 提高限额。
    RateLimited { without_token: bool },
    /// 无法连接网络或代理，或请求超时。
    Offline,
    /// 其他错误原因。
    Other(String),
}

impl CommunityError {
    /// 将底层网络请求错误归类为社区插件列表错误，`without_token` 见 [`Self::RateLimited`]。
    pub(crate) fn from_fetch(failure: Failure, without_token: bool) -> Self {
        match failure {
            Failure::RateLimited => Self::RateLimited { without_token },
            Failure::Network | Failure::Proxy | Failure::ProxyAuth | Failure::Timeout => {
                Self::Offline
            }
            other => Self::Other(other.message()),
        }
    }

    /// 返回面向用户的错误说明。
    pub(crate) fn message(&self) -> String {
        match self {
            Self::RateLimited {
                without_token: true,
            } => t!("settings-plugin-community-rate-limited-hint").to_owned(),
            Self::RateLimited {
                without_token: false,
            } => t!("settings-plugin-community-rate-limited").to_owned(),
            Self::Offline => t!("settings-plugin-community-offline").to_owned(),
            Self::Other(reason) => t!(
                "settings-plugin-community-load-failed",
                reason = reason.as_str()
            ),
        }
    }
}

/// 后台获取并解析社区插件列表的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommunityOutcome {
    /// 获取并解析成功。
    Loaded(Vec<CommunityPlugin>),
    /// 获取或解析失败。
    Failed(CommunityError),
}

/// 窗口内缓存的社区插件列表状态。
#[derive(Debug, Default)]
enum CommunityStatus {
    #[default]
    Idle,
    Loading,
    Loaded(Vec<CommunityPlugin>),
    Failed(CommunityError),
}

/// 窗口内社区插件子视图与缓存状态。
#[derive(Debug, Default)]
pub(super) struct CommunityState {
    open: bool,
    request_id: u64,
    status: CommunityStatus,
}

fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn sanitize_plain_text(raw: &str, max_chars: usize) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(max_chars * 4));
    let mut pending_space = false;
    for ch in raw.chars() {
        if matches!(ch, '\r' | '\n' | '\t' | ' ') {
            if !cleaned.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if ch.is_control() || is_bidi_control(ch) {
            continue;
        }
        if pending_space {
            cleaned.push(' ');
            pending_space = false;
        }
        cleaned.push(ch);
    }
    let mut chars = cleaned.chars();
    let mut out = String::new();
    for _ in 0..max_chars {
        if let Some(ch) = chars.next() {
            out.push(ch);
        } else {
            return out;
        }
    }
    if chars.next().is_some() {
        out = out.trim_end().to_owned();
        out.push('…');
    }
    out
}

fn parse_pushed_date(raw: &str) -> String {
    let bytes = raw.as_bytes();
    if bytes.len() >= 10
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return raw[..10].to_owned();
    }
    String::new()
}

/// 解析 GitHub 仓库搜索接口的 JSON 响应体，返回经过校验与清理的社区插件列表。
///
/// 响应体超过 [`MAX_RESPONSE_BYTES`]、不是有效 UTF-8、不是 JSON 对象或缺少 `items` 数组时
/// 返回错误。单条记录缺少必需字段或网址无效时跳过该条。
///
/// # Errors
///
/// 响应体超出大小上限或格式不符合搜索结果列表时返回 [`CommunityError::Other`]。
pub(crate) fn parse_search_response(body: &[u8]) -> Result<Vec<CommunityPlugin>, CommunityError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(CommunityError::Other(Failure::Invalid.message()));
    }
    let text =
        std::str::from_utf8(body).map_err(|_| CommunityError::Other(Failure::Invalid.message()))?;
    let root =
        Json::parse(text).ok_or_else(|| CommunityError::Other(Failure::Invalid.message()))?;
    let items = root
        .get("items")
        .and_then(Json::as_array)
        .ok_or_else(|| CommunityError::Other(Failure::Invalid.message()))?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(full_name) = item
            .get("full_name")
            .and_then(Json::as_str)
            .map(|text| sanitize_plain_text(text, MAX_NAME_CHARS))
            .filter(|text| !text.is_empty())
        else {
            continue;
        };
        let Some(html_url) = item
            .get("html_url")
            .and_then(Json::as_str)
            .filter(|url| valid_git_url(url))
            .map(str::to_owned)
        else {
            continue;
        };
        let Some(clone_url) = item
            .get("clone_url")
            .and_then(Json::as_str)
            .filter(|url| valid_git_url(url))
            .map(str::to_owned)
        else {
            continue;
        };
        let description = item
            .get("description")
            .and_then(Json::as_str)
            .map(|text| sanitize_plain_text(text, MAX_DESCRIPTION_CHARS))
            .unwrap_or_default();
        let stars = item
            .get("stargazers_count")
            .and_then(Json::as_number)
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map_or(0, |value| value as u64);
        let pushed_at = item
            .get("pushed_at")
            .and_then(Json::as_str)
            .map(parse_pushed_date)
            .unwrap_or_default();
        out.push(CommunityPlugin {
            full_name,
            description,
            stars,
            pushed_at,
            html_url,
            clone_url,
        });
    }
    Ok(out)
}

fn fetch_community_plugins() -> CommunityOutcome {
    let limit = MAX_RESPONSE_BYTES as u64;
    match github::api_get(SEARCH_URL, &[], FETCH_TIMEOUT, limit)
        .and_then(|body| parse_search_response(&body))
    {
        Ok(plugins) => CommunityOutcome::Loaded(plugins),
        Err(error) => CommunityOutcome::Failed(error),
    }
}

fn format_meta(stars: u64, pushed_at: &str) -> String {
    if pushed_at.is_empty() {
        t!("settings-plugin-community-stars", stars = stars)
    } else {
        t!(
            "settings-plugin-community-meta",
            stars = stars,
            date = pushed_at
        )
    }
}

impl App {
    /// 返回插件页当前是否处于社区插件列表子视图。
    pub(crate) fn community_open(&self) -> bool {
        self.plugins_enabled() && self.settings.listed.community.open
    }

    /// 返回社区插件列表当前是否正在加载。
    pub(crate) fn community_loading(&self) -> bool {
        self.plugins
            .as_ref()
            .is_some_and(|plugins| matches!(plugins.community.status, CommunityStatus::Loading))
    }

    /// 打开设置页的社区插件列表子视图，首次打开时在后台请求列表。
    pub(crate) fn open_community_plugins(&mut self) {
        if !self.plugins_enabled() {
            return;
        }
        let should_fetch = {
            let plugins = self.plugins.get_or_insert_with(Box::default);
            plugins.community.open = true;
            matches!(plugins.community.status, CommunityStatus::Idle)
        };
        self.settings.scroll = 0.0;
        self.settings.selected = Setting::CommunityBack;
        if should_fetch {
            self.refresh_community_plugins();
        } else {
            self.refresh_community_view();
            self.request_redraw();
        }
    }

    /// 退出社区插件列表子视图，返回已安装插件页并保留内存缓存。
    pub(crate) fn close_community_plugins(&mut self) {
        let was_open = self
            .plugins
            .as_mut()
            .is_some_and(|plugins| std::mem::replace(&mut plugins.community.open, false));
        if !was_open && !self.settings.listed.community.open {
            return;
        }
        self.settings.listed.community.open = false;
        self.settings.scroll = 0.0;
        if matches!(
            self.settings.selected,
            Setting::CommunityBack
                | Setting::CommunityRefresh
                | Setting::CommunityStatus
                | Setting::CommunityRetry
                | Setting::CommunityPlugin(_)
        ) {
            self.settings.selected = Setting::InstallPlugin;
        }
        self.settings.cache = None;
        self.settings.scroll_base = None;
        self.request_redraw();
    }

    /// 重新向 GitHub 请求社区插件列表。
    pub(crate) fn refresh_community_plugins(&mut self) {
        if !self.plugins_enabled() {
            return;
        }
        let request_id = {
            let plugins = self.plugins.get_or_insert_with(Box::default);
            plugins.community.request_id += 1;
            plugins.community.status = CommunityStatus::Loading;
            plugins.community.request_id
        };
        self.refresh_community_view();
        self.request_redraw();
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let outcome = fetch_community_plugins();
                let _ = proxy.send_event(UserEvent::CommunityPluginsLoaded(
                    request_id,
                    Box::new(outcome),
                ));
            });
        }
    }

    /// 接收后台社区插件列表请求的结果，忽略过期或模块关闭后的结果。
    pub(in crate::app) fn community_plugins_loaded(
        &mut self,
        request_id: u64,
        outcome: CommunityOutcome,
    ) {
        if !self.plugins_enabled() {
            return;
        }
        let Some(plugins) = &mut self.plugins else {
            return;
        };
        if plugins.community.request_id != request_id {
            return;
        }
        plugins.community.status = match outcome {
            CommunityOutcome::Loaded(list) => CommunityStatus::Loaded(list),
            CommunityOutcome::Failed(error) => CommunityStatus::Failed(error),
        };
        self.refresh_community_view();
        self.request_redraw();
    }

    /// 将当前社区插件列表缓存同步到设置布局数据中。
    pub(in crate::app) fn refresh_community_view(&mut self) {
        let Some(plugins) = &self.plugins else {
            self.settings.listed.community = CommunityListed::default();
            return;
        };
        let view = match &plugins.community.status {
            CommunityStatus::Idle | CommunityStatus::Loading => CommunityView::Loading,
            CommunityStatus::Failed(error) => CommunityView::Error(error.message()),
            CommunityStatus::Loaded(items) => CommunityView::Loaded(
                items
                    .iter()
                    .map(|item| CommunityPluginRow {
                        full_name: item.full_name.clone(),
                        description: item.description.clone(),
                        meta: format_meta(item.stars, &item.pushed_at),
                        html_url: item.html_url.clone(),
                        installed: self.state.has_plugin_source_url(&item.clone_url),
                    })
                    .collect(),
            ),
        };
        let open = plugins.community.open;
        let count = match &view {
            CommunityView::Loaded(rows) => rows.len(),
            _ => 0,
        };
        self.settings.listed.community = CommunityListed { open, view };
        if let Setting::CommunityPlugin(index) = self.settings.selected
            && (!open || index >= count)
        {
            self.settings.selected = if open {
                Setting::CommunityBack
            } else {
                Setting::InstallPlugin
            };
        }
        if self.settings.open {
            self.settings.cache = None;
            self.settings.scroll_base = None;
        }
    }

    fn community_plugin_at(&self, index: usize) -> Option<&CommunityPlugin> {
        let CommunityStatus::Loaded(items) = &self.plugins.as_ref()?.community.status else {
            return None;
        };
        items.get(index)
    }

    /// 返回第 `index` 个社区插件是否已记录在 `pluginSources` 中。
    pub(crate) fn community_plugin_installed(&self, index: usize) -> bool {
        self.community_plugin_at(index)
            .is_some_and(|item| self.state.has_plugin_source_url(&item.clone_url))
    }

    /// 在浏览器中打开第 `index` 个社区插件的仓库主页。
    pub(in crate::app) fn open_community_plugin_url(&mut self, index: usize) {
        if let Some(url) = self
            .community_plugin_at(index)
            .map(|item| item.html_url.clone())
        {
            self.open_community_page(&url);
        }
    }

    /// 通过已有的 Git 安装流程安装第 `index` 个社区插件。
    pub(in crate::app) fn install_community_plugin(&mut self, index: usize) {
        let Some(url) = self
            .community_plugin_at(index)
            .map(|item| item.clone_url.clone())
        else {
            return;
        };
        if self.state.has_plugin_source_url(&url) {
            return;
        }
        self.install_plugin_from_git_url(&url);
    }

    /// 返回第 `index` 个社区插件行的菜单项。
    pub(in crate::app) fn community_plugin_menu_entries(&self, index: usize) -> Vec<MenuEntry> {
        let Some(item) = self.community_plugin_at(index) else {
            return Vec::new();
        };
        let installed = self.state.has_plugin_source_url(&item.clone_url);
        vec![
            MenuEntry::Item(MenuCommand::InstallCommunityPlugin, !installed),
            MenuEntry::Item(MenuCommand::OpenCommunityPluginUrl, true),
            MenuEntry::Item(MenuCommand::ViewCommunityReadme, true),
            MenuEntry::Item(MenuCommand::ViewCommunityOverview, true),
        ]
    }

    /// 在第 `index` 个社区插件行的「⋯」按钮下方弹出菜单。
    pub(in crate::app) fn open_community_plugin_menu(&mut self, index: usize) {
        if self.community_plugin_at(index).is_none() {
            return;
        }
        let target = MenuTarget::CommunityPlugin(index);
        if let Some(row) = self.settings_layout().row(Setting::CommunityPlugin(index)) {
            let anchor = crate::layout::plugin_menu_rect(row.control);
            self.open_context_menu(target, menu_below(anchor));
        }
    }

    #[cfg(test)]
    pub(crate) fn load_community_body_for_test(&mut self, body: &[u8]) {
        let id = self
            .plugins
            .as_ref()
            .map_or(0, |plugins| plugins.community.request_id);
        let outcome = match parse_search_response(body) {
            Ok(list) => CommunityOutcome::Loaded(list),
            Err(error) => CommunityOutcome::Failed(error),
        };
        self.community_plugins_loaded(id, outcome);
    }

    #[cfg(test)]
    pub(crate) fn fail_community_for_test(&mut self, error: CommunityError) {
        let id = self
            .plugins
            .as_ref()
            .map_or(0, |plugins| plugins.community.request_id);
        self.community_plugins_loaded(id, CommunityOutcome::Failed(error));
    }

    #[cfg(test)]
    pub(crate) fn community_fetch_count_for_test(&self) -> u64 {
        self.plugins
            .as_ref()
            .map_or(0, |plugins| plugins.community.request_id)
    }
}
