//! 代码插件在文档各行上显示的标注：行尾的文字与行号栏的图标，由 `winc/setDecorations` 设置，
//! 点击时发出 `winc/decorationClicked` 或弹出原生菜单。
//!
//! 标注按文档保存，文档关闭或进程停止时去掉，与颜色和行标记共用字节限额。没有标注的文档绘制时
//! 只多一次空表的查询。

use std::collections::HashSet;

use cpui_render::{Color, Rect};
use winc_config::plugin::ButtonIcon;
use winc_editor::{Document, DocumentId};

use super::messages::{Inbound, MAX_INTEGER, Reason, integer, plain, valid_id};
use super::nodes::{self, PageIcons};
use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuLabel, MenuTarget, menu_below};
use crate::app::lsp::Shift;
use crate::app::plugins::interface::builtin_icon;
use crate::app::plugins::pages::{ButtonImage, SpanColor, Tone};
use crate::icons::Icon;

const METHOD: &str = "winc/setDecorations";
/// 一条消息中最多的标注数。
pub(super) const MAX_ITEMS: usize = 10_000;
/// 行尾文字最多保留的字符数。
pub(super) const MAX_TEXT: usize = 200;
/// 悬停提示最多保留的字符数。
pub(super) const MAX_TOOLTIP: usize = 1000;
/// 单条标注的菜单最多包含的条目数。
pub(super) const MAX_MENU_ITEMS: usize = 32;
/// 标注菜单条目标题最多保留的字符数。
pub(super) const MAX_MENU_TITLE: usize = 200;

/// 标注图标或文字的显式颜色：语义主题色、`#rrggbb` 或 `ansi:<name>`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoteColor {
    /// 主题默认柔和前景色。
    Default,
    /// 主题强调色。
    Accent,
    /// 成功/运行色。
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

impl NoteColor {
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

    fn from_tone(tone: Option<Tone>) -> Self {
        match tone {
            Some(Tone::Info) => Self::Info,
            Some(Tone::Success) => Self::Success,
            Some(Tone::Warning) => Self::Warning,
            Some(Tone::Error) => Self::Error,
            None => Self::Default,
        }
    }
}

/// 标注图标的图形来源：内置矢量图标或插件目录中的 SVG。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NoteArt {
    /// Winc 内置线条图标。
    Line(Icon),
    /// 插件目录中的 SVG 图标。
    Svg(ButtonImage),
}

impl NoteArt {
    fn bytes(&self) -> usize {
        match self {
            Self::Line(_) => 0,
            Self::Svg(image) => image.bytes(),
        }
    }
}

/// 标注点击菜单中的一项。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NoteMenuItem {
    /// 插件内唯一标识，选择后在 `winc/decorationClicked.item` 中回传。
    pub(crate) id: Box<str>,
    /// 菜单中显示的文字。
    pub(crate) title: Box<str>,
    /// 可选图标。
    pub(crate) icon: Option<NoteArt>,
    /// 是否禁用。
    pub(crate) disabled: bool,
}

impl NoteMenuItem {
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.id.len()
            + self.title.len()
            + self.icon.as_ref().map_or(0, NoteArt::bytes)
    }
}

/// 点击标注弹出的原生菜单中的一项，记录需要通知的插件与回调参数。
#[derive(Debug, Clone)]
pub(crate) struct NoteMenuEntry {
    /// 所属插件标识。
    pub(crate) plugin: String,
    /// 文档标识。
    pub(crate) document: DocumentId,
    /// 点击时的文档版本。
    pub(crate) revision: u64,
    /// 点击时的 0 起始行号。
    pub(crate) line: usize,
    /// 标注标识。
    pub(crate) id: Box<str>,
    /// 菜单条目标识；来自单动作标注时为 `None`。
    pub(crate) item: Option<Box<str>>,
    /// 菜单中显示的文字。
    pub(crate) title: Box<str>,
    /// 可选图标。
    pub(crate) icon: Option<NoteArt>,
    /// 图标着色。
    pub(crate) color: NoteColor,
    /// 是否禁用。
    pub(crate) disabled: bool,
    /// 所属插件分组是否在此项之前加分隔线。
    pub(crate) separator_before: bool,
}

/// 一行上的一个标注，行尾文字与图标至少有一个。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Note {
    /// 标注版本中的行，从 0 起。
    line: usize,
    /// 行尾的文字，空串表示没有。
    pub(crate) text: Box<str>,
    /// 行号栏的图标。
    pub(crate) icon: Option<NoteArt>,
    /// 文字与图标的语义色调，没有时用淡色。
    pub(crate) tone: Option<Tone>,
    /// 显式颜色，设置时优先于 `tone`。
    pub(crate) color: Option<NoteColor>,
    /// 悬停提示，空串表示没有。
    tooltip: Box<str>,
    /// 悬停提示左侧的可选图标。
    tooltip_icon: Option<NoteArt>,
    /// 悬停提示左侧图标的颜色。
    tooltip_icon_color: Option<NoteColor>,
    /// 点击时发回的标识，没有时不能点击。
    id: Option<Box<str>>,
    /// 可选点击菜单；为空时单击直接发出 `winc/decorationClicked`。
    menu: Vec<NoteMenuItem>,
}

impl Note {
    /// 鼠标指着标注时是否有提示或可以点击。
    pub(crate) fn responds(&self) -> bool {
        self.id.is_some() || !self.tooltip.is_empty()
    }

    fn effective_color(&self) -> NoteColor {
        self.color
            .unwrap_or_else(|| NoteColor::from_tone(self.tone))
    }

    fn bytes(&self) -> usize {
        self.text.len()
            + self.tooltip.len()
            + self.id.as_ref().map_or(0, |id| id.len())
            + self.icon.as_ref().map_or(0, NoteArt::bytes)
            + self.tooltip_icon.as_ref().map_or(0, NoteArt::bytes)
            + self.menu.capacity() * size_of::<NoteMenuItem>()
            + self.menu.iter().map(NoteMenuItem::bytes).sum::<usize>()
    }
}

/// 屏幕上一个标注的位置信息，鼠标据此找到它。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoteKey {
    /// 标注所属的一次 `winc/setDecorations` 的序号。
    serial: u64,
    /// 在该次标注中的序号。
    index: usize,
    /// 当前文本中的行，从 0 起。
    line: usize,
    /// 是否为行号栏图标（为假时为行尾文字）。
    pub(crate) gutter: bool,
}

impl NoteKey {
    /// 返回指向同一标注行号栏图标的键。
    pub(crate) fn as_gutter(self) -> Self {
        Self {
            gutter: true,
            ..self
        }
    }
}

/// `winc/setDecorations` 的内容。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct NotesUpdate {
    document: u64,
    revision: u64,
    /// 按行排列，同一行内保持给出的先后。
    items: Vec<Note>,
}

/// 一个插件为一个文档给出的标注。
#[derive(Debug)]
struct Provider {
    owner: std::sync::Weak<()>,
    serial: u64,
    /// 标注对应的文档版本。
    revision: u64,
    /// 该版本文本的行数。
    lines: usize,
    items: Vec<Note>,
}

/// 一个文档的标注，按插件标识排列。
#[derive(Debug, Default)]
pub(super) struct Notes(BTreeMap<String, Provider>);

impl Notes {
    pub(super) fn contains(&self, name: &str) -> bool {
        (self.0.get(name)).is_some_and(|provider| provider.owner.strong_count() != 0)
    }

    pub(super) fn bytes(&self) -> usize {
        (self.0.iter())
            .map(|(name, provider)| {
                name.capacity()
                    + 256
                    + provider.items.capacity() * size_of::<Note>()
                    + provider.items.iter().map(Note::bytes).sum::<usize>()
            })
            .sum()
    }
}

/// 去掉插件 `plugin` 为文档 `id` 给出的标注。
pub(super) fn forget_notes(notes: &mut HashMap<DocumentId, Notes>, id: DocumentId, plugin: &str) {
    if let Some(entry) = notes.get_mut(&id) {
        entry.0.remove(plugin);
        if entry.0.is_empty() {
            notes.remove(&id);
        }
    }
}

/// 一帧中绘制的标注：各插件的标注与标注版本之后的修改。
#[derive(Debug, Default)]
pub(crate) struct ShownNotes<'a>(Vec<(&'a Provider, Option<Shift>)>);

impl<'a> ShownNotes<'a> {
    /// 当前文本第 `line` 行上的标注。
    pub(crate) fn on(&self, line: usize) -> impl Iterator<Item = (NoteKey, &'a Note)> {
        self.0.iter().flat_map(move |&(provider, shift)| {
            let marked = match shift {
                None => Some(line),
                // 整行移到别处的标注只显示在移到的行上。
                Some(shift) => (shift.map(line).map(|(marked, _)| marked))
                    .filter(|&at| shift.forward(at).is_some_and(|(back, _)| back == line)),
            };
            let items = &provider.items;
            let range = marked.map_or(0..0, |marked| {
                items.partition_point(|note| note.line < marked)
                    ..items.partition_point(|note| note.line <= marked)
            });
            range.map(move |index| {
                let key = NoteKey {
                    serial: provider.serial,
                    index,
                    line,
                    gutter: false,
                };
                (key, &items[index])
            })
        })
    }
}

/// 从 JSON 读取图标图形：内置图标直接取线条图标，相对路径经 `PageIcons` 读取 SVG。
fn read_art(value: &Json, icons: &PageIcons) -> Option<NoteArt> {
    match ButtonIcon::from_json(value)? {
        ButtonIcon::Builtin(name) => builtin_icon(name).map(NoteArt::Line),
        ButtonIcon::File(_) => icons.get(value).map(NoteArt::Svg),
    }
}

/// 从 JSON 读取可选颜色。
fn read_color(value: &Json) -> Option<NoteColor> {
    let text = value.as_str()?;
    Some(match text {
        "default" => NoteColor::Default,
        "accent" => NoteColor::Accent,
        "success" => NoteColor::Success,
        "warning" => NoteColor::Warning,
        "error" => NoteColor::Error,
        "info" => NoteColor::Info,
        "muted" => NoteColor::Muted,
        _ => NoteColor::Span(nodes::color(Some(value))?),
    })
}

/// 读取一个标注。
fn note(item: &Json, icons: &PageIcons) -> Option<Note> {
    let line = integer(item.get("line"), 1.0, MAX_INTEGER)?;
    let text = |key, max, multiline| match item.get(key) {
        None | Some(Json::Null) => Some(Box::default()),
        Some(Json::String(text)) => Some(Box::from(plain(text, max, multiline).trim())),
        Some(_) => None,
    };
    let icon = match item.get("icon") {
        None | Some(Json::Null) => None,
        Some(icon) => Some(read_art(icon, icons)?),
    };
    let tone = match item.get("tone") {
        None | Some(Json::Null) => None,
        Some(tone) => Some(Tone::parse(tone.as_str()?)?),
    };
    let color = match item.get("color") {
        None | Some(Json::Null) => None,
        Some(color) => Some(read_color(color)?),
    };
    let tooltip_icon = match item.get("tooltipIcon") {
        None | Some(Json::Null) => None,
        Some(val) => Some(read_art(val, icons)?),
    };
    let tooltip_icon_color = match item.get("tooltipIconColor") {
        None | Some(Json::Null) => None,
        Some(val) => Some(read_color(val)?),
    };
    let id = match item.get("id") {
        None | Some(Json::Null) => None,
        Some(id) => Some(Box::from(id.as_str().filter(|id| valid_id(id))?)),
    };
    let menu = match item.get("menu") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(entries)) if entries.len() <= MAX_MENU_ITEMS => {
            if !entries.is_empty() && id.is_none() {
                return None;
            }
            let mut seen = HashSet::with_capacity(entries.len());
            let mut parsed = Vec::with_capacity(entries.len());
            for entry in entries {
                let item_id = entry
                    .get("id")
                    .and_then(Json::as_str)
                    .filter(|s| valid_id(s))?;
                if !seen.insert(item_id) {
                    return None;
                }
                let title = entry
                    .get("title")
                    .and_then(Json::as_str)
                    .map(|s| plain(s, MAX_MENU_TITLE, false).trim().to_owned())
                    .filter(|s| !s.is_empty())?;
                let icon = match entry.get("icon") {
                    None | Some(Json::Null) => None,
                    Some(val) => Some(read_art(val, icons)?),
                };
                let disabled = match entry.get("disabled") {
                    None | Some(Json::Null) => false,
                    Some(Json::Bool(flag)) => *flag,
                    Some(_) => return None,
                };
                parsed.push(NoteMenuItem {
                    id: Box::from(item_id),
                    title: Box::from(title),
                    icon,
                    disabled,
                });
            }
            parsed
        }
        Some(_) => return None,
    };
    let note = Note {
        line: usize::try_from(line).ok()? - 1,
        text: text("text", MAX_TEXT, false)?,
        icon,
        tone,
        color,
        tooltip: text("tooltip", MAX_TOOLTIP, true)?,
        tooltip_icon,
        tooltip_icon_color,
        id,
        menu,
    };
    (note.icon.is_some() || !note.text.is_empty()).then_some(note)
}

/// 读取 `winc/setDecorations` 的参数。
pub(super) fn set_decorations(params: &Json, icons: &PageIcons) -> Result<Inbound, Reason> {
    let bad = |field| Reason::BadParams {
        method: METHOD,
        field,
    };
    let number = |field| integer(params.get(field), 0.0, MAX_INTEGER).ok_or_else(|| bad(field));
    let mut items = (params.get("items").and_then(Json::as_array))
        .filter(|items| items.len() <= MAX_ITEMS)
        .and_then(|items| {
            items
                .iter()
                .map(|each| note(each, icons))
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(|| bad("items"))?;
    items.sort_by_key(|note| note.line);
    Ok(Inbound::SetDecorations(NotesUpdate {
        document: number("document")?,
        revision: number("revision")?,
        items,
    }))
}

impl App {
    /// 以 `update` 替换插件 `plugin` 为文档给出的标注。版本须是最近发给插件的版本之一，且不早于
    /// 此前标注的版本，否则忽略。插件没有跟踪该文档时写入输出记录。
    pub(super) fn code_set_decorations(&mut self, plugin: &str, update: NotesUpdate) {
        let id = DocumentId(update.document);
        let Some(plugins) = self.plugins.as_mut() else {
            return;
        };
        let code = &mut plugins.code;
        let Some(process) = code.running.get_mut(plugin) else {
            return;
        };
        let followed = (process.followed.get_mut(&id))
            .filter(|_| self.editor.plugin_document_index(id).is_some());
        let Some(followed) = followed else {
            let text = t!(
                "plugin-log-code-decorations-unfollowed",
                document = update.document
            );
            return self.code_log(plugin, &text);
        };
        if followed.refresh != decorations::Refresh::Current {
            return;
        }
        let sent = followed.sent.iter().find(|&&(at, _)| at == update.revision);
        let Some(&(_, lines)) = sent else {
            return;
        };
        if (followed.annotated).is_some_and(|last| update.revision < last) {
            return;
        }
        followed.annotated = Some(update.revision);
        let mut items = update.items;
        items.truncate(items.partition_point(|note| note.line < lines));
        if items.is_empty() {
            forget_notes(&mut code.notes, id, plugin);
        } else {
            code.note_serial += 1;
            let provider = Provider {
                owner: Arc::downgrade(&process.owner),
                serial: code.note_serial,
                revision: update.revision,
                lines,
                items,
            };
            let notes = code.notes.entry(id).or_default();
            notes.0.insert(plugin.to_owned(), provider);
        }
        code.trim(id, &self.editor);
        self.request_redraw();
    }

    /// 文档 `doc` 这一帧要绘制的标注，没有时为空。
    pub(crate) fn plugin_notes(&self, doc: &Document) -> ShownNotes<'_> {
        let notes = (self.plugins.as_ref()).and_then(|p| p.code.notes.get(&doc.id));
        let Some(notes) = notes else {
            return ShownNotes::default();
        };
        let shown = (notes.0.values())
            .filter(|provider| provider.owner.strong_count() != 0)
            .filter_map(|provider| {
                if provider.revision == doc.revision {
                    return Some((provider, None));
                }
                let edit = doc.byte_span_since(provider.revision)?;
                let shift = Shift::new(doc.text().rope()?, &edit, provider.lines)?;
                Some((provider, Some(shift)))
            });
        ShownNotes(shown.collect())
    }

    /// 文档 `doc` 第 `line` 行（从 0 起）上所有带行号栏图标的标注，按插件标识升序。
    fn gutter_notes_on<'a>(&'a self, doc: &Document, line: usize) -> Vec<(&'a str, &'a Note)> {
        let Some(notes) = self
            .plugins
            .as_ref()
            .and_then(|p| p.code.notes.get(&doc.id))
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (plugin, provider) in &notes.0 {
            if provider.owner.strong_count() == 0 {
                continue;
            }
            let marked = if provider.revision == doc.revision {
                Some(line)
            } else if let Some(edit) = doc.byte_span_since(provider.revision)
                && let Some(rope) = doc.text().rope()
                && let Some(shift) = Shift::new(rope, &edit, provider.lines)
            {
                shift
                    .map(line)
                    .map(|(at, _)| at)
                    .filter(|&at| shift.forward(at).is_some_and(|(back, _)| back == line))
            } else {
                None
            };
            let Some(marked) = marked else {
                continue;
            };
            let from = provider.items.partition_point(|n| n.line < marked);
            let to = provider.items.partition_point(|n| n.line <= marked);
            for note in &provider.items[from..to] {
                if note.icon.is_some() {
                    out.push((plugin.as_str(), note));
                }
            }
        }
        out
    }

    /// 当前文档中 `key` 所指的标注及其插件。标注已被替换或进程已停止时为 `None`。
    fn plugin_note(&self, key: NoteKey) -> Option<(&str, &Note)> {
        let notes = &self.plugins.as_ref()?.code.notes;
        let (plugin, provider) = (notes.get(&self.editor.active()?.id)?.0.iter())
            .find(|(_, provider)| provider.serial == key.serial)?;
        (provider.owner.strong_count() != 0)
            .then(|| Some((plugin.as_str(), provider.items.get(key.index)?)))?
    }

    /// `key` 所指的标注是否可以点击。
    pub(in crate::app) fn plugin_note_clickable(&self, key: NoteKey) -> bool {
        if key.gutter {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            return self
                .gutter_notes_on(doc, key.line)
                .iter()
                .any(|(_, note)| note.id.is_some());
        }
        (self.plugin_note(key)).is_some_and(|(_, note)| note.id.is_some())
    }

    /// `key` 所指的标注的悬停提示及其位置，没有提示时为 `None`。
    pub(crate) fn plugin_note_tip(&self, key: NoteKey) -> Option<(Rect, String)> {
        let (x, y) = self.mouse();
        let shown = |(rect, at): &&(Rect, NoteKey)| *at == key && rect.contains(x, y);
        let rect = self.hits.plugin_notes.iter().find(shown)?.0;
        if key.gutter {
            let doc = self.editor.active()?;
            let items = self.gutter_notes_on(doc, key.line);
            let first = items
                .iter()
                .map(|(_, note)| note.tooltip.as_ref())
                .find(|tip| !tip.is_empty())?;
            let text = if items.len() > 1 {
                t!("plugin-gutter-more", first = first, count = items.len() - 1)
            } else {
                first.to_owned()
            };
            return Some((rect, text));
        }
        let (_, note) = self.plugin_note(key)?;
        (!note.tooltip.is_empty()).then(|| (rect, note.tooltip.to_string()))
    }

    /// `key` 所指的标注的悬停提示前置图标及着色，没有时为 `None`。
    pub(crate) fn plugin_note_tooltip_icon(&self, key: NoteKey) -> Option<(NoteArt, NoteColor)> {
        let note = if key.gutter {
            let doc = self.editor.active()?;
            let items = self.gutter_notes_on(doc, key.line);
            items
                .iter()
                .map(|(_, n)| *n)
                .find(|n| !n.tooltip.is_empty())?
        } else {
            self.plugin_note(key)?.1
        };
        let art = note.tooltip_icon.clone()?;
        let color = note.tooltip_icon_color.unwrap_or(NoteColor::Default);
        Some((art, color))
    }

    /// 向插件 `plugin` 发送 `winc/decorationClicked` 通知并授予一次用户交互许可。
    fn send_decoration_clicked(
        &mut self,
        plugin: &str,
        doc: DocumentId,
        revision: u64,
        line: usize,
        id: &str,
        item: Option<&str>,
    ) {
        let number = |n: u64| Json::Number(n as f64);
        let mut fields = vec![
            ("document", number(doc.0)),
            ("revision", number(revision)),
            ("line", number(line as u64 + 1)),
            ("id", Json::String(id.to_owned())),
        ];
        if let Some(item) = item {
            fields.push(("item", Json::String(item.to_owned())));
        }
        self.code_interacted(plugin);
        self.code_send(plugin, "winc/decorationClicked", Json::object(fields));
    }

    /// 点击了 `key` 所指的标注：记下用户的操作并发出 `winc/decorationClicked` 或弹出原生菜单，
    /// 返回标注是否可以点击。
    pub(in crate::app) fn plugin_note_clicked(&mut self, key: NoteKey) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let (doc_id, revision) = (doc.id, doc.revision);
        let anchor = self
            .hits
            .plugin_notes
            .iter()
            .find(|(_, at)| *at == key)
            .map(|(rect, _)| *rect)
            .unwrap_or_default();

        if key.gutter {
            let clickable: Vec<(String, Note)> = self
                .gutter_notes_on(doc, key.line)
                .into_iter()
                .filter(|(_, note)| note.id.is_some())
                .map(|(plugin, note)| (plugin.to_owned(), note.clone()))
                .collect();
            let Some((first_plugin, first)) = clickable.first() else {
                return false;
            };
            if clickable.len() == 1 && first.menu.is_empty() {
                if let Some(id) = first.id.as_deref() {
                    self.send_decoration_clicked(
                        first_plugin,
                        doc_id,
                        revision,
                        key.line,
                        id,
                        None,
                    );
                }
                return true;
            }
            let entries = build_menu_entries(&clickable, doc_id, revision, key.line);
            if entries.is_empty() {
                return false;
            }
            if let Some(plugins) = self.plugins.as_mut() {
                plugins.code.note_menu = entries;
            }
            self.open_context_menu(MenuTarget::PluginNote, menu_below(anchor));
            return true;
        }

        let Some((plugin, note)) = self.plugin_note(key) else {
            return false;
        };
        let Some(id) = note.id.clone() else {
            return false;
        };
        let plugin = plugin.to_owned();
        if note.menu.is_empty() {
            self.send_decoration_clicked(&plugin, doc_id, revision, key.line, &id, None);
            return true;
        }
        let entries = build_menu_entries(&[(plugin, note.clone())], doc_id, revision, key.line);
        if entries.is_empty() {
            return false;
        }
        if let Some(plugins) = self.plugins.as_mut() {
            plugins.code.note_menu = entries;
        }
        self.open_context_menu(MenuTarget::PluginNote, menu_below(anchor));
        true
    }

    /// 返回当前打开的插件标注菜单中的全部条目。
    pub(in crate::app) fn plugin_note_menu_entries(&self) -> Vec<MenuEntry> {
        let Some(entries) = self.plugins.as_ref().map(|p| &p.code.note_menu) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            if entry.separator_before && !out.is_empty() {
                out.push(MenuEntry::Separator);
            }
            out.push(MenuEntry::Item(
                MenuCommand::PluginNoteItem(index),
                !entry.disabled,
            ));
        }
        out
    }

    /// 返回插件标注菜单第 `index` 项的显示标签。
    pub(in crate::app) fn plugin_note_menu_label(&self, index: usize) -> MenuLabel {
        let Some(entry) = self
            .plugins
            .as_ref()
            .and_then(|p| p.code.note_menu.get(index))
        else {
            return MenuLabel::plain("");
        };
        MenuLabel::plain(&entry.title)
    }

    /// 返回插件标注菜单第 `index` 项的条目（含图标与着色）。
    pub(in crate::app) fn plugin_note_menu_icon(&self, index: usize) -> Option<&NoteMenuEntry> {
        self.plugins
            .as_ref()
            .and_then(|p| p.code.note_menu.get(index))
    }

    /// 执行用户从插件标注菜单中选择的第 `index` 项。
    pub(in crate::app) fn run_plugin_note_menu_item(&mut self, index: usize) {
        let Some(entry) = self
            .plugins
            .as_ref()
            .and_then(|p| p.code.note_menu.get(index))
            .cloned()
        else {
            return;
        };
        if entry.disabled {
            return;
        }
        self.send_decoration_clicked(
            &entry.plugin,
            entry.document,
            entry.revision,
            entry.line,
            &entry.id,
            entry.item.as_deref(),
        );
    }
}

/// 将同一行上的可点击标注及其子菜单合并为原生菜单条目列表，不同插件之间加入分隔线。
fn build_menu_entries(
    items: &[(String, Note)],
    document: DocumentId,
    revision: u64,
    line: usize,
) -> Vec<NoteMenuEntry> {
    let mut entries = Vec::new();
    let mut previous_plugin: Option<&str> = None;
    for (plugin, note) in items {
        let Some(id) = note.id.as_ref() else {
            continue;
        };
        let mut need_sep = previous_plugin.is_some_and(|prev| prev != plugin.as_str());
        let color = note.effective_color();
        if note.menu.is_empty() {
            let title: Box<str> = if !note.tooltip.is_empty() {
                Box::from(note.tooltip.lines().next().unwrap_or(note.tooltip.as_ref()))
            } else if !note.text.is_empty() {
                note.text.clone()
            } else {
                id.clone()
            };
            entries.push(NoteMenuEntry {
                plugin: plugin.clone(),
                document,
                revision,
                line,
                id: id.clone(),
                item: None,
                title,
                icon: note.icon.clone(),
                color,
                disabled: false,
                separator_before: need_sep,
            });
            previous_plugin = Some(plugin.as_str());
        } else {
            for menu_item in &note.menu {
                entries.push(NoteMenuEntry {
                    plugin: plugin.clone(),
                    document,
                    revision,
                    line,
                    id: id.clone(),
                    item: Some(menu_item.id.clone()),
                    title: menu_item.title.clone(),
                    icon: menu_item.icon.clone().or_else(|| note.icon.clone()),
                    color,
                    disabled: menu_item.disabled,
                    separator_before: need_sep,
                });
                need_sep = false;
            }
            previous_plugin = Some(plugin.as_str());
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorations_support_menus_tooltip_icons_multi_plugin_merge_and_document_patterns() {
        let dir = tempfile::tempdir().unwrap();
        let root = winc_config::files::canonicalize(dir.path()).unwrap();
        let pkg = root.join("package.json");
        let other = root.join("data.json");
        winc_backend::fs::write(
            &pkg,
            b"{\n  \"dev\": \"vite\",\n  \"build\": \"vite build\"\n}\n",
        )
        .unwrap();
        winc_backend::fs::write(&other, b"{\"a\": 1}\n").unwrap();

        let mut app = App::for_test(Editor::default(), Config::default());
        app.plugins = Some(Box::default());
        app.editor.workspace = Some(winc_editor::Workspace::open(&root).unwrap());
        app.open_path(&pkg);
        let pkg_id = app.editor.active().unwrap().id;
        app.open_path(&other);
        let other_id = app.editor.active().unwrap().id;
        app.editor.active = app.editor.documents.iter().position(|d| d.id == pkg_id);

        app.code_fake_document_patterns("acme.a", &["package.json"]);
        app.code_fake_documents("acme.b", &["json"]);
        app.code_fake_start("acme.a", "test");
        app.code_fake_start("acme.b", "test");
        app.code_tick(Instant::now());

        let opened_a = app.code_fake_sent("acme.a");
        assert!(
            opened_a
                .iter()
                .any(|m| m.contains("winc/documentOpened") && m.contains("package.json")),
            "expected package.json to open for acme.a: {opened_a:?}"
        );
        assert!(
            !opened_a.iter().any(|m| m.contains("data.json")),
            "data.json must not match documentPatterns [\"package.json\"]: {opened_a:?}"
        );
        let _ = app.code_fake_sent("acme.b");

        let rev = app.editor.document(pkg_id).unwrap().revision;
        // acme.a registers a decoration with color, tooltipIcon, tooltipIconColor, and a menu on line 2,
        // plus a direct-click decoration on line 3.
        app.code_message(
            "acme.a",
            &format!(
                r##"{{"jsonrpc":"2.0","method":"winc/setDecorations","params":{{"document":{},"revision":{},"items":[
                    {{"line":2,"icon":"winc:run","color":"#4ec9b0","tooltip":"Run dev","tooltipIcon":"winc:run","tooltipIconColor":"success","id":"dev","menu":[
                        {{"id":"run","title":"Run dev","icon":"winc:run"}},
                        {{"id":"debug","title":"Debug dev","disabled":true}}
                    ]}},
                    {{"line":3,"icon":"winc:run","tone":"success","tooltip":"Run build","id":"build"}}
                ]}}}}"##,
                pkg_id.0, rev
            ),
        );
        // acme.b also places a gutter icon on line 2 to test multi-plugin merging.
        app.code_message(
            "acme.b",
            &format!(
                r#"{{"jsonrpc":"2.0","method":"winc/setDecorations","params":{{"document":{},"revision":{},"items":[
                    {{"line":2,"icon":"winc:run","tooltip":"Profile dev","id":"prof"}}
                ]}}}}"#,
                pkg_id.0, rev
            ),
        );
        // Unfollowed document for acme.a is ignored.
        app.code_message(
            "acme.a",
            &format!(
                r#"{{"jsonrpc":"2.0","method":"winc/setDecorations","params":{{"document":{},"revision":0,"items":[
                    {{"line":1,"icon":"winc:run","id":"nope"}}
                ]}}}}"#,
                other_id.0
            ),
        );

        let doc = app.editor.document(pkg_id).unwrap();
        let notes = app.plugin_notes(doc);
        let line2_key = notes.on(1).next().unwrap().0.as_gutter();
        let line3_key = notes.on(2).next().unwrap().0.as_gutter();

        // Hover tooltip & tooltip icon on line 2 (multi-plugin merged count).
        let rect = Rect::new(0.0, 20.0, 16.0, 20.0);
        app.hits.plugin_notes.push((rect, line2_key));
        app.pointer.mouse = (8.0, 30.0);
        let (_, tip) = app.plugin_note_tip(line2_key).unwrap();
        assert_eq!(tip, t!("plugin-gutter-more", first = "Run dev", count = 1));
        assert_eq!(
            app.plugin_note_tooltip_icon(line2_key),
            Some((NoteArt::Line(Icon::Play), NoteColor::Success))
        );
        assert_eq!(app.plugin_note_tooltip_icon(line3_key), None);

        // Single gutter icon without menu on line 3 triggers winc/decorationClicked directly.
        assert!(app.plugin_note_clicked(line3_key));
        let sent = app.code_fake_sent("acme.a");
        assert!(
            sent.iter().any(|m| m.contains("winc/decorationClicked")
                && m.contains(r#""id":"build""#)
                && !m.contains(r#""item""#)),
            "{sent:?}"
        );

        // Multi-plugin + menu on line 2 opens native menu with separator between plugins.
        assert!(app.plugin_note_clicked(line2_key));
        assert_eq!(
            app.overlays.context_menu.as_ref().map(|m| &m.target),
            Some(&MenuTarget::PluginNote)
        );
        let entries = app.plugin_note_menu_entries();
        assert_eq!(
            entries,
            vec![
                MenuEntry::Item(MenuCommand::PluginNoteItem(0), true),
                MenuEntry::Item(MenuCommand::PluginNoteItem(1), false),
                MenuEntry::Separator,
                MenuEntry::Item(MenuCommand::PluginNoteItem(2), true),
            ]
        );
        assert_eq!(app.plugin_note_menu_label(0).title, "Run dev");
        assert_eq!(app.plugin_note_menu_label(2).title, "Profile dev");

        // Selecting menu item 0 sends winc/decorationClicked with item:"run" to acme.a.
        app.run_menu_command(MenuCommand::PluginNoteItem(0));
        let sent_a = app.code_fake_sent("acme.a");
        assert!(
            sent_a.iter().any(|m| m.contains("winc/decorationClicked")
                && m.contains(r#""id":"dev""#)
                && m.contains(r#""item":"run""#)),
            "{sent_a:?}"
        );

        // Re-open the menu and select merged item 2 -> dispatches to acme.b without item.
        assert!(app.plugin_note_clicked(line2_key));
        app.run_menu_command(MenuCommand::PluginNoteItem(2));
        let sent_b = app.code_fake_sent("acme.b");
        assert!(
            sent_b.iter().any(|m| m.contains("winc/decorationClicked")
                && m.contains(r#""id":"prof""#)
                && !m.contains(r#""item""#)),
            "{sent_b:?}"
        );
    }
}
