//! 代码插件提供的行号栏图标：`winc/setGutterIcons` 按文档和版本提交图标，点击时发出
//! `winc/gutterClicked` 或弹出原生菜单。
//!
//! 图标按 `(文档, 插件)` 分开保存，多个插件在同一行放置图标时互不覆盖：单图标且无菜单时直接
//! 通知所属插件，多图标或带菜单时弹出合并后的原生菜单，选择后通知对应插件。

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Weak};

use cpui_render::{Color, Rect};
use winc_config::Json;
use winc_config::plugin::ButtonIcon;
use winc_editor::{Document, DocumentId};

use super::messages::{Inbound, MAX_INTEGER, Reason, integer, plain, valid_id};
use super::nodes::{self, MAX_ID, MAX_TOOLTIP, PageIcons};
use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuLabel, MenuTarget, menu_below};
use crate::app::lsp::Shift;
use crate::app::plugins::pages::{ButtonImage, SpanColor};

/// 单条 `winc/setGutterIcons` 消息及每个插件在单个文档中最多保留的图标数。
pub(super) const MAX_ICONS: usize = 2_000;
/// 单个行号栏图标的菜单最多包含的条目数。
pub(super) const MAX_MENU_ITEMS: usize = 32;
/// 行号栏菜单条目标题最多保留的字符数。
pub(super) const MAX_MENU_TITLE: usize = 200;

/// 行号栏图标的着色方式：语义主题色或显式颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GutterColor {
    /// 主题默认柔和前景色。
    Default,
    /// 主题强调色。
    Accent,
    /// 成功/运行色（如绿色）。
    Success,
    /// 警告色。
    Warning,
    /// 错误色。
    Error,
    /// 信息提示色。
    Info,
    /// 次要柔和色。
    Muted,
    /// `#rrggbb` 或 `ansi:<name>`。
    Span(SpanColor),
}

impl GutterColor {
    /// 按当前主题调色板解析为绘制颜色。
    pub(crate) fn resolve(self, palette: &winc_theme::Palette) -> Color {
        match self {
            Self::Default | Self::Muted => palette.text_muted,
            Self::Accent | Self::Info => palette.accent,
            Self::Success => palette.git_added,
            Self::Warning => palette.warning,
            Self::Error => palette.error,
            Self::Span(SpanColor::Ansi(n)) => palette.ansi[usize::from(n) & 15],
            Self::Span(SpanColor::Rgb(rgb)) => Color::hex(rgb),
        }
    }
}

/// 行号栏图标的图形来源：内置矢量图标或插件目录中的 SVG。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum GutterArt {
    /// Winc 内置线条图标，首帧即可直接绘制。
    Line(crate::icons::Icon),
    /// 插件目录中的 SVG 图标，按需在后台着色缓存。
    Svg(ButtonImage),
}

impl GutterArt {
    fn bytes(&self) -> usize {
        match self {
            Self::Line(_) => 0,
            Self::Svg(image) => image.bytes(),
        }
    }
}

/// 行号栏图标的菜单条目。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GutterMenuItem {
    /// 插件内唯一标识，点击后在 `winc/gutterClicked.item` 中回传。
    pub(crate) id: String,
    /// 菜单中显示的文字。
    pub(crate) title: String,
    /// 可选图标。
    pub(crate) icon: Option<GutterArt>,
    /// 是否禁用。
    pub(crate) disabled: bool,
}

impl GutterMenuItem {
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.id.capacity()
            + self.title.capacity()
            + self.icon.as_ref().map_or(0, GutterArt::bytes)
    }
}

/// 插件在某一行注册的一个行号栏图标。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GutterIcon {
    /// 插件内唯一标识，点击后在 `winc/gutterClicked.id` 中回传。
    pub(crate) id: String,
    /// 提交版本中的 0 起始行号。
    pub(crate) line: usize,
    /// 图标图形。
    pub(crate) icon: GutterArt,
    /// 图标颜色。
    pub(crate) color: GutterColor,
    /// 悬停提示，空串表示没有。
    pub(crate) tooltip: String,
    /// 悬停提示左侧的可选图标。
    pub(crate) tooltip_icon: Option<GutterArt>,
    /// 悬停提示左侧图标的颜色。
    pub(crate) tooltip_icon_color: GutterColor,
    /// 可选点击菜单；为空时单击直接触发 `winc/gutterClicked`。
    pub(crate) menu: Vec<GutterMenuItem>,
}

impl GutterIcon {
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.id.capacity()
            + self.tooltip.capacity()
            + self.icon.bytes()
            + self.tooltip_icon.as_ref().map_or(0, GutterArt::bytes)
            + self.menu.capacity() * size_of::<GutterMenuItem>()
            + self.menu.iter().map(GutterMenuItem::bytes).sum::<usize>()
    }
}

/// `winc/setGutterIcons` 解码后的消息。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct GutterIconsUpdate {
    /// 文档标识。
    document: u64,
    /// 图标对应的文档版本。
    revision: u64,
    /// 按行号升序排列的图标列表。
    icons: Vec<GutterIcon>,
}

/// 换算到当前文档版本后、附带所属插件的一条行号栏图标。
#[derive(Debug, Clone)]
pub(crate) struct ResolvedGutterIcon {
    /// 所属插件标识。
    pub(crate) plugin: String,
    /// 图标数据（`line` 为当前文档中的 0 起始行号）。
    pub(crate) icon: GutterIcon,
}

/// 当前文档版本下按行号归并后的可见行号栏图标表，供绘制与点击共用。
#[derive(Debug, Default)]
pub(crate) struct VisibleGutterIcons {
    /// 按 0 起始行号严格升序排列的各行图标组，每行至少有一项。
    pub(crate) lines: Vec<(usize, Vec<ResolvedGutterIcon>)>,
}

impl VisibleGutterIcons {
    /// 返回第 `line` 行（从 0 起）的全部插件图标；该行没有时返回 `None`。
    pub(crate) fn at(&self, line: usize) -> Option<&[ResolvedGutterIcon]> {
        let index = self.lines.binary_search_by_key(&line, |&(at, _)| at).ok()?;
        Some(self.lines[index].1.as_slice())
    }
}

/// 点击行号栏图标弹出的原生菜单中的一项，记录需要通知的插件与回调参数。
#[derive(Debug, Clone)]
pub(crate) struct GutterMenuEntry {
    /// 所属插件标识。
    pub(crate) plugin: String,
    /// 文档标识。
    pub(crate) document: DocumentId,
    /// 点击时的文档版本。
    pub(crate) revision: u64,
    /// 点击时的 0 起始行号。
    pub(crate) line: usize,
    /// 图标标识。
    pub(crate) id: String,
    /// 菜单条目标识；来自单动作图标时为 `None`。
    pub(crate) item: Option<String>,
    /// 菜单中显示的文字。
    pub(crate) title: String,
    /// 可选图标。
    pub(crate) icon: Option<GutterArt>,
    /// 图标着色。
    pub(crate) color: GutterColor,
    /// 是否禁用。
    pub(crate) disabled: bool,
    /// 所属插件分组是否在此项之前加分隔线。
    pub(crate) separator_before: bool,
}

#[derive(Debug)]
struct Provider {
    owner: Weak<()>,
    revision: u64,
    lines: usize,
    icons: Vec<GutterIcon>,
}

impl Provider {
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.icons.capacity() * size_of::<GutterIcon>()
            + self.icons.iter().map(GutterIcon::bytes).sum::<usize>()
    }
}

#[derive(Debug, Default)]
struct VisibleCache {
    stamp: Option<(u64, u64)>,
    resolved: Arc<VisibleGutterIcons>,
}

/// 单个文档上全部插件的行号栏图标，按插件标识升序保存。
#[derive(Debug, Default)]
pub(super) struct GutterIcons {
    providers: BTreeMap<String, Provider>,
    visible: RefCell<VisibleCache>,
}

impl GutterIcons {
    pub(super) fn contains(&self, plugin: &str) -> bool {
        self.providers.contains_key(plugin)
    }

    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>()
            + self
                .providers
                .iter()
                .map(|(name, p)| name.capacity() + p.bytes() + 64)
                .sum::<usize>()
    }
}

/// 从 JSON 解析图标图形：内置图标直接取线条图标，相对路径经 `PageIcons` 读取 SVG。
fn read_art(value: &Json, icons: &PageIcons) -> Option<GutterArt> {
    let icon = ButtonIcon::from_json(value)?;
    match icon {
        ButtonIcon::Builtin(name) => {
            crate::app::plugins::interface::builtin_icon(name).map(GutterArt::Line)
        }
        ButtonIcon::File(_) => icons.get(value).map(GutterArt::Svg),
    }
}

/// 解析可选颜色字段。
fn read_color(value: Option<&Json>) -> Result<GutterColor, ()> {
    let Some(value) = value else {
        return Ok(GutterColor::Default);
    };
    if *value == Json::Null {
        return Ok(GutterColor::Default);
    }
    let Some(text) = value.as_str() else {
        return Err(());
    };
    Ok(match text {
        "default" => GutterColor::Default,
        "accent" => GutterColor::Accent,
        "success" => GutterColor::Success,
        "warning" => GutterColor::Warning,
        "error" => GutterColor::Error,
        "info" => GutterColor::Info,
        "muted" => GutterColor::Muted,
        _ => GutterColor::Span(nodes::color(Some(value)).ok_or(())?),
    })
}

/// 读取 `winc/setGutterIcons` 的参数，在读取线程中调用。
pub(super) fn set_gutter_icons(params: &Json, icons: &PageIcons) -> Result<Inbound, Reason> {
    const METHOD: &str = "winc/setGutterIcons";
    let bad = |field| Reason::BadParams {
        method: METHOD,
        field,
    };
    let document =
        integer(params.get("document"), 0.0, MAX_INTEGER).ok_or_else(|| bad("document"))?;
    let revision =
        integer(params.get("revision"), 0.0, MAX_INTEGER).ok_or_else(|| bad("revision"))?;
    let list = (params.get("icons").and_then(Json::as_array))
        .filter(|items| items.len() <= MAX_ICONS)
        .ok_or_else(|| bad("icons"))?;
    let mut seen_ids = HashSet::with_capacity(list.len());
    let mut parsed = Vec::with_capacity(list.len());
    for entry in list {
        let Some(id) = entry
            .get("id")
            .and_then(Json::as_str)
            .filter(|id| valid_id(id) && id.chars().nth(MAX_ID).is_none())
        else {
            return Err(bad("icons"));
        };
        if !seen_ids.insert(id) {
            return Err(bad("icons"));
        }
        let Some(line) = integer(entry.get("line"), 1.0, MAX_INTEGER)
            .and_then(|n| usize::try_from(n).ok())
            .map(|n| n - 1)
        else {
            return Err(bad("icons"));
        };
        let Some(icon_value) = entry.get("icon") else {
            return Err(bad("icons"));
        };
        let Some(art) = read_art(icon_value, icons) else {
            return Err(bad("icons"));
        };
        let color = read_color(entry.get("color")).map_err(|()| bad("icons"))?;
        let tooltip = match entry.get("tooltip") {
            None | Some(Json::Null) => String::new(),
            Some(Json::String(text)) => plain(text, MAX_TOOLTIP, true).trim().to_owned(),
            Some(_) => return Err(bad("icons")),
        };
        let tooltip_icon = match entry.get("tooltipIcon") {
            None | Some(Json::Null) => None,
            Some(val) => Some(read_art(val, icons).ok_or_else(|| bad("icons"))?),
        };
        let tooltip_icon_color =
            read_color(entry.get("tooltipIconColor")).map_err(|()| bad("icons"))?;
        let menu = match entry.get("menu") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) if items.len() <= MAX_MENU_ITEMS => {
                let mut item_ids = HashSet::with_capacity(items.len());
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let Some(item_id) = item
                        .get("id")
                        .and_then(Json::as_str)
                        .filter(|id| valid_id(id) && id.chars().nth(MAX_ID).is_none())
                    else {
                        return Err(bad("icons"));
                    };
                    if !item_ids.insert(item_id) {
                        return Err(bad("icons"));
                    }
                    let Some(title) = item
                        .get("title")
                        .and_then(Json::as_str)
                        .map(|text| plain(text, MAX_MENU_TITLE, false).trim().to_owned())
                        .filter(|text| !text.is_empty())
                    else {
                        return Err(bad("icons"));
                    };
                    let item_icon = match item.get("icon") {
                        None | Some(Json::Null) => None,
                        Some(val) => Some(read_art(val, icons).ok_or_else(|| bad("icons"))?),
                    };
                    let disabled = match item.get("disabled") {
                        None | Some(Json::Null) => false,
                        Some(Json::Bool(flag)) => *flag,
                        Some(_) => return Err(bad("icons")),
                    };
                    out.push(GutterMenuItem {
                        id: item_id.to_owned(),
                        title,
                        icon: item_icon,
                        disabled,
                    });
                }
                out
            }
            Some(_) => return Err(bad("icons")),
        };
        parsed.push(GutterIcon {
            id: id.to_owned(),
            line,
            icon: art,
            color,
            tooltip,
            tooltip_icon,
            tooltip_icon_color,
            menu,
        });
    }
    parsed.sort_by_key(|item| item.line);
    Ok(Inbound::SetGutterIcons(GutterIconsUpdate {
        document,
        revision,
        icons: parsed,
    }))
}

/// 移去插件 `plugin` 为文档 `id` 提供的行号栏图标；该文档不再有其他提供方时同时释放条目。
pub(super) fn forget_gutter_icons(
    all: &mut HashMap<DocumentId, GutterIcons>,
    id: DocumentId,
    plugin: &str,
) {
    let remove = if let Some(entry) = all.get_mut(&id) {
        if entry.providers.remove(plugin).is_some() {
            *entry.visible.get_mut() = VisibleCache::default();
        }
        entry.providers.is_empty()
    } else {
        false
    };
    if remove {
        all.remove(&id);
    }
}

impl App {
    /// 以插件 `plugin` 按 `update` 给出的行号栏图标替换它此前在该文档上的图标。
    pub(super) fn code_set_gutter_icons(&mut self, plugin: &str, update: GutterIconsUpdate) {
        let id = DocumentId(update.document);
        let Some(plugins) = self.plugins.as_mut() else {
            return;
        };
        let Some(process) = plugins.code.running.get_mut(plugin) else {
            return;
        };
        let followed = process
            .followed
            .get_mut(&id)
            .filter(|_| self.editor.document(id).is_some());
        let Some(followed) = followed else {
            let text = t!(
                "plugin-log-code-marks-unfollowed",
                document = update.document
            );
            return self.code_log(plugin, &text);
        };
        if followed.refresh != decorations::Refresh::Current {
            return;
        }
        let sent = followed.sent.iter().find(|&&(at, _)| at == update.revision);
        let Some(&(_, count)) = sent else {
            return;
        };
        if followed
            .gutter_marked
            .is_some_and(|last| update.revision < last)
        {
            return;
        }
        followed.gutter_marked = Some(update.revision);
        let mut icons = update.icons;
        icons.retain(|item| item.line < count);
        let all = &mut plugins.code.gutter_icons;
        if icons.is_empty() {
            forget_gutter_icons(all, id, plugin);
        } else {
            let entry = all.entry(id).or_default();
            entry.providers.insert(
                plugin.to_owned(),
                Provider {
                    owner: Arc::downgrade(&process.owner),
                    revision: update.revision,
                    lines: count,
                    icons,
                },
            );
            *entry.visible.get_mut() = VisibleCache::default();
        }
        plugins.code.trim(id, &self.editor);
        self.request_redraw();
    }

    /// 返回文档 `doc` 当前版本下全部插件合并后的行号栏图标表；没有任何插件提供图标时为 `None`。
    pub(crate) fn visible_plugin_gutter_icons(
        &self,
        doc: &Document,
    ) -> Option<Arc<VisibleGutterIcons>> {
        let code = &self.plugins.as_ref()?.code;
        let entry = code.gutter_icons.get(&doc.id)?;
        let stamp = (doc.revision, code.mark_epoch);
        let mut cache = entry.visible.borrow_mut();
        if cache.stamp == Some(stamp) {
            return (!cache.resolved.lines.is_empty()).then(|| Arc::clone(&cache.resolved));
        }
        let mut grouped: BTreeMap<usize, Vec<ResolvedGutterIcon>> = BTreeMap::new();
        for (plugin, provider) in &entry.providers {
            if provider.owner.strong_count() == 0 {
                continue;
            }
            let shift = if provider.revision == doc.revision {
                None
            } else {
                let Some(shift) = doc
                    .byte_span_since(provider.revision)
                    .and_then(|edit| Shift::new(doc.text().rope()?, &edit, provider.lines))
                else {
                    continue;
                };
                Some(shift)
            };
            for icon in &provider.icons {
                let line = match shift {
                    None => icon.line,
                    Some(shift) => match shift.forward(icon.line) {
                        Some((moved, usize::MAX)) => moved,
                        _ => continue,
                    },
                };
                let mut resolved = icon.clone();
                resolved.line = line;
                grouped.entry(line).or_default().push(ResolvedGutterIcon {
                    plugin: plugin.clone(),
                    icon: resolved,
                });
            }
        }
        let resolved = Arc::new(VisibleGutterIcons {
            lines: grouped.into_iter().collect(),
        });
        cache.stamp = Some(stamp);
        cache.resolved = Arc::clone(&resolved);
        (!resolved.lines.is_empty()).then_some(resolved)
    }

    /// 返回当前文档第 `line` 行插件行号栏图标的悬停提示文字。
    pub(crate) fn plugin_gutter_tooltip(&self, line: usize) -> Option<String> {
        let doc = self.editor.active()?;
        let visible = self.visible_plugin_gutter_icons(doc)?;
        let items = visible.at(line)?;
        let first = items.first()?;
        let label = if !first.icon.tooltip.is_empty() {
            first.icon.tooltip.clone()
        } else if let Some(first_menu) = first.icon.menu.first() {
            first_menu.title.clone()
        } else {
            self.plugin_display_name(&first.plugin)
        };
        if items.len() == 1 {
            Some(label)
        } else {
            let more = items.len() - 1;
            Some(t!(
                "plugin-gutter-more",
                first = label.as_str(),
                count = more
            ))
        }
    }

    /// 返回当前文档第 `line` 行插件行号栏图标的悬停提示左侧可选图标及着色。
    pub(crate) fn plugin_gutter_tooltip_icon(
        &self,
        line: usize,
    ) -> Option<(GutterArt, GutterColor)> {
        let doc = self.editor.active()?;
        let visible = self.visible_plugin_gutter_icons(doc)?;
        let first = visible.at(line)?.first()?;
        let art = first.icon.tooltip_icon.clone()?;
        Some((art, first.icon.tooltip_icon_color))
    }

    /// 点击了当前文档第 `line` 行的插件行号栏图标：单个无菜单图标直接通知插件，其余弹出合并菜单。
    pub(in crate::app) fn click_plugin_gutter(&mut self, line: usize, button: Rect) {
        let Some((doc_id, revision, items)) = self.editor.active().and_then(|doc| {
            let visible = self.visible_plugin_gutter_icons(doc)?;
            let items = visible.at(line)?.to_vec();
            Some((doc.id, doc.revision, items))
        }) else {
            return;
        };
        if items.len() == 1 && items[0].icon.menu.is_empty() {
            let entry = &items[0];
            self.dispatch_gutter_click(&entry.plugin, doc_id, revision, line, &entry.icon.id, None);
            return;
        }
        let mut menu_entries = Vec::new();
        let mut prev_plugin: Option<&str> = None;
        for resolved in &items {
            let need_sep = prev_plugin.is_some_and(|prev| prev != resolved.plugin.as_str());
            if resolved.icon.menu.is_empty() {
                let title = if !resolved.icon.tooltip.is_empty() {
                    resolved.icon.tooltip.clone()
                } else {
                    resolved.icon.id.clone()
                };
                menu_entries.push(GutterMenuEntry {
                    plugin: resolved.plugin.clone(),
                    document: doc_id,
                    revision,
                    line,
                    id: resolved.icon.id.clone(),
                    item: None,
                    title,
                    icon: Some(resolved.icon.icon.clone()),
                    color: resolved.icon.color,
                    disabled: false,
                    separator_before: need_sep,
                });
            } else {
                for (idx, item) in resolved.icon.menu.iter().enumerate() {
                    menu_entries.push(GutterMenuEntry {
                        plugin: resolved.plugin.clone(),
                        document: doc_id,
                        revision,
                        line,
                        id: resolved.icon.id.clone(),
                        item: Some(item.id.clone()),
                        title: item.title.clone(),
                        icon: item
                            .icon
                            .clone()
                            .or_else(|| Some(resolved.icon.icon.clone())),
                        color: resolved.icon.color,
                        disabled: item.disabled,
                        separator_before: idx == 0 && (need_sep || !menu_entries.is_empty()),
                    });
                }
            }
            prev_plugin = Some(resolved.plugin.as_str());
        }
        if menu_entries.is_empty() {
            return;
        }
        if let Some(plugins) = self.plugins.as_mut() {
            plugins.code.gutter_menu = menu_entries;
        }
        self.open_context_menu(MenuTarget::PluginGutter, menu_below(button));
    }

    /// 构造行号栏图标菜单的条目列表。
    pub(in crate::app) fn plugin_gutter_menu_entries(&self) -> Vec<MenuEntry> {
        let Some(entries) = self.plugins.as_ref().map(|p| p.code.gutter_menu.as_slice()) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            if entry.separator_before && !out.is_empty() {
                out.push(MenuEntry::Separator);
            }
            out.push(MenuEntry::Item(
                MenuCommand::PluginGutterItem(index),
                !entry.disabled,
            ));
        }
        out
    }

    /// 返回行号栏图标菜单第 `index` 项的标签。
    pub(in crate::app) fn plugin_gutter_menu_label(&self, index: usize) -> MenuLabel {
        let Some(entry) = self
            .plugins
            .as_ref()
            .and_then(|p| p.code.gutter_menu.get(index))
        else {
            return MenuLabel::plain("");
        };
        MenuLabel::plain(&entry.title)
    }

    /// 返回行号栏图标菜单第 `index` 项的线条图标（若是内置图标）。
    pub(in crate::app) fn plugin_gutter_menu_icon(&self, index: usize) -> Option<&GutterMenuEntry> {
        self.plugins
            .as_ref()
            .and_then(|p| p.code.gutter_menu.get(index))
    }

    /// 选中行号栏图标菜单第 `index` 项并通知所属插件。
    pub(in crate::app) fn run_plugin_gutter_menu_item(&mut self, index: usize) {
        let Some(entry) = self
            .plugins
            .as_ref()
            .and_then(|p| p.code.gutter_menu.get(index))
            .cloned()
        else {
            return;
        };
        if entry.disabled {
            return;
        }
        self.dispatch_gutter_click(
            &entry.plugin,
            entry.document,
            entry.revision,
            entry.line,
            &entry.id,
            entry.item.as_deref(),
        );
    }

    /// 记录用户交互并向插件 `plugin` 发送 `winc/gutterClicked` 通知。
    fn dispatch_gutter_click(
        &mut self,
        plugin: &str,
        document: DocumentId,
        revision: u64,
        line: usize,
        id: &str,
        item: Option<&str>,
    ) {
        self.code_interacted(plugin);
        let params = Json::object([
            ("document", Json::Number(document.0 as f64)),
            ("revision", Json::Number(revision as f64)),
            ("line", Json::Number((line + 1) as f64)),
            ("id", Json::String(id.to_owned())),
            (
                "item",
                item.map_or(Json::Null, |item| Json::String(item.to_owned())),
            ),
        ]);
        self.code_send(plugin, "winc/gutterClicked", params);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

    fn json_doc(app: &mut App, path: &std::path::Path, text: &str) -> DocumentId {
        winc_backend::fs::write(path, text.as_bytes()).unwrap();
        app.open_path(path);
        app.editor.active().unwrap().id
    }

    #[test]
    fn gutter_icons_merge_across_plugins_shift_on_edits_and_dispatch() {
        let dir = tempfile::tempdir().unwrap();
        let root = winc_config::files::canonicalize(dir.path()).unwrap();
        let mut app = App::for_test(Editor::default(), Config::default());
        app.plugins = Some(Box::default());
        app.editor.workspace = Some(winc_editor::Workspace::open(&root).unwrap());

        let matched = root.join("package.json");
        let skipped = root.join("other.json");
        let other_id = json_doc(&mut app, &skipped, "{\n  \"a\": 1\n}\n");
        let pkg_id = json_doc(
            &mut app,
            &matched,
            "{\n  \"dev\": \"vite\",\n  \"test\": \"vitest\"\n}\n",
        );

        app.code_fake_document_patterns("acme.alpha", &["package.json"]);
        app.code_fake_documents("acme.beta", &["json"]);
        app.code_fake_start("acme.alpha", "test");
        app.code_fake_start("acme.beta", "test");
        app.code_documents_tick(Instant::now());

        let alpha_sent = app.code_fake_sent("acme.alpha");
        assert!(
            alpha_sent.iter().any(|m| m.contains("winc/documentOpened")
                && m.contains(&format!("\"document\":{}", pkg_id.0))),
            "pattern plugin should follow matching file"
        );
        assert!(
            !alpha_sent
                .iter()
                .any(|m| m.contains(&format!("\"document\":{}", other_id.0))),
            "pattern plugin must ignore non-matching file"
        );
        let _ = app.code_fake_sent("acme.beta");

        let rev = app.editor.document(pkg_id).unwrap().revision;
        app.code_message(
            "acme.alpha",
            &format!(
                r#"{{"method":"winc/setGutterIcons","params":{{"document":{},"revision":{},"icons":[
                    {{"id":"dev","line":2,"icon":"winc:run","color":"success","tooltip":"Run dev","tooltipIcon":"winc:terminal","tooltipIconColor":"accent"}},
                    {{"id":"test","line":3,"icon":"winc:test","color":"accent","tooltip":"Run test"}}
                ]}}}}"#,
                pkg_id.0, rev
            ),
        );
        app.code_message(
            "acme.beta",
            &format!(
                r#"{{"method":"winc/setGutterIcons","params":{{"document":{},"revision":{},"icons":[
                    {{"id":"inspect","line":2,"icon":"winc:debug","color":"warning","tooltip":"Inspect dev","menu":[
                        {{"id":"profile","title":"Profile dev"}}
                    ]}}
                ]}}}}"#,
                pkg_id.0, rev
            ),
        );

        // Both plugins coexist on line 2 (0-based line 1) without overwriting.
        let doc = app.editor.document(pkg_id).unwrap();
        let visible = app.visible_plugin_gutter_icons(doc).unwrap();
        let line2 = visible.at(1).unwrap();
        assert_eq!(line2.len(), 2);
        assert_eq!(line2[0].plugin, "acme.alpha");
        assert_eq!(line2[1].plugin, "acme.beta");
        assert!(app.plugin_gutter_tooltip(1).unwrap().contains("Run dev"));
        assert_eq!(
            app.plugin_gutter_tooltip_icon(1),
            Some((
                GutterArt::Line(crate::icons::Icon::Terminal),
                GutterColor::Accent
            ))
        );
        assert_eq!(app.plugin_gutter_tooltip_icon(2), None);

        // Single-action icon on line 3 (0-based line 2) dispatches directly.
        app.click_plugin_gutter(2, Rect::new(0.0, 40.0, 16.0, 20.0));
        let alpha_clicks = app.code_fake_sent("acme.alpha");
        assert_eq!(alpha_clicks.len(), 1);
        let click_json = Json::parse(&alpha_clicks[0]).unwrap();
        assert_eq!(
            click_json.get("method").and_then(Json::as_str),
            Some("winc/gutterClicked")
        );
        let params = click_json.get("params").unwrap();
        assert_eq!(params.get("line").and_then(Json::as_number), Some(3.0));
        assert_eq!(params.get("id").and_then(Json::as_str), Some("test"));
        assert_eq!(params.get("item"), Some(&Json::Null));

        // Multi-plugin line 2 (0-based line 1) opens combined popup menu with separator.
        app.click_plugin_gutter(1, Rect::new(0.0, 20.0, 16.0, 20.0));
        assert_eq!(
            app.overlays.context_menu.as_ref().map(|m| &m.target),
            Some(&MenuTarget::PluginGutter)
        );
        let entries = app.plugin_gutter_menu_entries();
        assert!(matches!(
            entries.as_slice(),
            [
                MenuEntry::Item(MenuCommand::PluginGutterItem(0), true),
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::PluginGutterItem(1), true),
            ]
        ));
        assert_eq!(app.plugin_gutter_menu_label(0).title, "Run dev");
        assert_eq!(app.plugin_gutter_menu_label(1).title, "Profile dev");

        // Choosing the second plugin's menu item dispatches only to acme.beta with item id.
        app.run_menu_command(MenuCommand::PluginGutterItem(1));
        assert!(app.code_fake_sent("acme.alpha").is_empty());
        let beta_clicks = app.code_fake_sent("acme.beta");
        assert_eq!(beta_clicks.len(), 1);
        let beta_params = Json::parse(&beta_clicks[0]).unwrap();
        let beta_params = beta_params.get("params").unwrap();
        assert_eq!(
            beta_params.get("id").and_then(Json::as_str),
            Some("inspect")
        );
        assert_eq!(
            beta_params.get("item").and_then(Json::as_str),
            Some("profile")
        );

        // Editing above line 2 shifts icons down by one line.
        app.editor.document_mut(pkg_id).unwrap().selection = winc_core::Selection::point(0);
        app.run(winc_editor::Command::Insert("\n".into()));
        let shifted = app
            .visible_plugin_gutter_icons(app.editor.document(pkg_id).unwrap())
            .unwrap();
        assert!(shifted.at(1).is_none());
        assert_eq!(shifted.at(2).unwrap().len(), 2);
        assert_eq!(shifted.at(3).unwrap().len(), 1);

        // Stopping acme.alpha removes its icons while preserving acme.beta's icon.
        app.code_fake_stop("acme.alpha");
        let remaining = app
            .visible_plugin_gutter_icons(app.editor.document(pkg_id).unwrap())
            .unwrap();
        assert_eq!(remaining.at(2).unwrap().len(), 1);
        assert_eq!(remaining.at(2).unwrap()[0].plugin, "acme.beta");
        assert!(remaining.at(3).is_none());
    }
}
