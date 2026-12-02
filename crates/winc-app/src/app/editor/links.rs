//! 源代码中的链接：`⌘` 单击（其他平台为 `Ctrl` 单击）、右键菜单和命令打开光标处的网址、
//! Markdown 链接或维基链接；按住修饰键时鼠标下的链接加下划线。接入语言服务器的文档中，鼠标下
//! 可以转到定义的名字同样加下划线。

use super::*;
use winc_editor::links::{Target as LinkTarget, link_at};
use winc_i18n::t;
use winc_preview::markdown::syntax::WIKI;
use winc_syntax::TokenKind;

/// 查找链接时一行最多读取的字符数；更长的行不查找。
///
/// 取自调参：远长于常见的网址和 Markdown 行，限制鼠标每次移动时读取的文字。
const LINE_MAX: usize = 4096;

/// 源代码中的一处链接。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextLink {
    /// 所在的文档及其版本号；文档修改后位置不再有效。
    pub doc: DocumentId,
    pub revision: u64,
    /// 链接的起止位置（字符偏移）。
    pub from: usize,
    pub to: usize,
    /// 地址，写法同预览中链接的地址：维基链接以 [`WIKI`] 开头；为 `None` 时是名字，单击转到
    /// 定义。
    pub url: Option<String>,
    /// 指向带行号的源文件位置（解析后的路径，目标行/列/范围）；网址/Markdown/维基链接为 `None`。
    pub location: Option<(PathBuf, winc_editor::goto::TargetPos)>,
}

impl App {
    /// 打开链接的修饰键是否按下：macOS 上是 `⌘`，其他平台是 `Ctrl`。
    pub(in crate::app) fn link_modifier(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        }
    }

    /// 返回当前文档中位置 `pos` 处的链接；Markdown 链接和维基链接只在 Markdown 文件中查找。
    pub(in crate::app) fn text_link_at(&self, pos: usize) -> Option<TextLink> {
        let doc = self.editor.active().filter(|doc| doc.shows_text())?;
        let text = doc.text();
        let (line, col) = text.pos_to_line_col(pos);
        let len = text.line_len(line);
        if len > LINE_MAX {
            return None;
        }
        let start = pos - col;
        let content = doc.text_range(start, start + len)?;
        let markdown = doc.highlighter.language().id == "markdown";
        let link = link_at(&content, col, markdown)?;
        let (url, location) = match link.target {
            LinkTarget::Address(address) => (address, None),
            LinkTarget::Wiki(name) => (format!("{WIKI}{name}"), None),
            LinkTarget::Location { path, pos } => {
                if winc_backend::names_host(&path) {
                    return None;
                }
                let raw = PathBuf::from(&path);
                if winc_backend::is_remote(&raw) {
                    return None;
                }
                let host_context = doc.path.as_deref().or_else(|| self.editor.root());
                let remote_host = host_context.is_some_and(winc_backend::is_remote);
                let has_windows_drive = |s: &str| {
                    let b = s.as_bytes();
                    b.len() >= 3
                        && b[0].is_ascii_alphabetic()
                        && b[1] == b':'
                        && matches!(b[2], b'/' | b'\\')
                };
                if remote_host && has_windows_drive(&path) {
                    return None;
                }
                let candidates_for = |rel_or_abs: &Path| -> Vec<PathBuf> {
                    let mut list = Vec::new();
                    if remote_host {
                        let Some(s) = rel_or_abs.to_str() else {
                            return list;
                        };
                        if let Some(parent) = doc.path.as_deref().and_then(Path::parent)
                            && let Some(p) = winc_backend::resolve(parent, s)
                        {
                            list.push(p);
                        }
                        if let Some(root) = self.editor.root()
                            && let Some(p) = winc_backend::resolve(root, s)
                            && !list.contains(&p)
                        {
                            list.push(p);
                        }
                        return list;
                    }
                    let translated = match host_context {
                        Some(ctx) => winc_editor::wsl::from_terminal(ctx, rel_or_abs.to_path_buf()),
                        None => rel_or_abs.to_path_buf(),
                    };
                    if translated.is_absolute() {
                        list.push(translated);
                        return list;
                    }
                    if let Some(parent) = doc.path.as_deref().and_then(Path::parent) {
                        list.push(parent.join(&translated));
                    }
                    if let Some(root) = self.editor.root() {
                        let p = root.join(&translated);
                        if !list.contains(&p) {
                            list.push(p);
                        }
                    }
                    list
                };
                let mut candidates = candidates_for(&raw);
                let is_abs = raw.is_absolute() || path.starts_with('/');
                if !is_abs && let Some(stripped) = winc_editor::goto::strip_diff_prefix(&raw) {
                    for p in candidates_for(stripped) {
                        if !candidates.contains(&p) {
                            candidates.push(p);
                        }
                    }
                }
                let resolved = candidates
                    .into_iter()
                    .find(|p| self.terminal_target(p, true) && !self.is_folder(p))?;
                (path, Some((resolved, pos)))
            }
        };
        Some(TextLink {
            doc: doc.id,
            revision: doc.revision,
            from: start + link.cols.start,
            to: start + link.cols.end,
            url: Some(url),
            location,
        })
    }

    /// 返回接入语言服务器的文档中位置 `pos` 处的名字；关键字、注释、字符串和数字中的不算。
    fn definition_name_at(&self, pos: usize) -> Option<TextLink> {
        let doc = (self.editor.active()).filter(|doc| doc.shows_text() && doc.lsp_attached())?;
        let text = doc.text();
        let (line, col) = text.pos_to_line_col(pos);
        let len = text.line_len(line);
        if len > LINE_MAX {
            return None;
        }
        let start = pos - col;
        let chars: Vec<char> = doc.text_range(start, start + len)?.chars().collect();
        let language = doc.highlighter.language();
        let range = language.name_range(&chars, col)?;
        let mut tokens = Vec::new();
        winc_syntax::highlight_line(
            language,
            &chars,
            doc.known_highlight_state(line)?,
            &mut tokens,
        );
        let kind = tokens
            .iter()
            .find(|t| (t.start..t.end).contains(&range.start));
        if kind.is_some_and(|t| {
            matches!(
                t.kind,
                TokenKind::Keyword
                    | TokenKind::Comment
                    | TokenKind::String
                    | TokenKind::Escape
                    | TokenKind::Number
            )
        }) {
            return None;
        }
        Some(TextLink {
            doc: doc.id,
            revision: doc.revision,
            from: start + range.start,
            to: start + range.end,
            url: None,
            location: None,
        })
    }

    /// 返回光标处的链接。
    pub(in crate::app) fn link_at_caret(&self) -> Option<TextLink> {
        let caret = self.editor.active()?.selection.head;
        self.text_link_at(caret)
    }

    /// 打开光标处的链接，返回光标是否在链接上。
    pub(in crate::app) fn open_link_at_caret(&mut self) -> bool {
        let Some(link) = self.link_at_caret() else {
            return false;
        };
        if let Some((path, pos)) = link.location {
            self.open_path(&path);
            self.jump_to_target(pos);
        } else {
            let Some(url) = link.url else {
                return false;
            };
            self.open_link(&url);
        }
        true
    }

    /// 打开光标处的链接；光标不在链接上时提示。
    pub(in crate::app) fn open_caret_link(&mut self) {
        if !self.open_link_at_caret() {
            self.flash(t!("editor-no-link"));
        }
    }

    /// 记下按住修饰键时鼠标下的链接或名字，供绘制下划线；鼠标移动、修饰键变化时调用。
    pub(in crate::app) fn update_text_link(&mut self) {
        let (x, y) = self.pointer.mouse;
        let link = (self.link_modifier() && self.over_editor_text())
            .then(|| self.pos_at(x, y))
            .flatten()
            .and_then(|pos| (self.text_link_at(pos)).or_else(|| self.definition_name_at(pos)));
        if self.pointer.link != link {
            self.pointer.link = link;
            self.request_redraw();
        }
    }

    /// 当前活动 Markdown 文档中是否存在与 `anchor` 匹配的标题。
    pub(in crate::app) fn has_markdown_heading(&self, anchor: &str) -> bool {
        let Some(doc) = self
            .editor
            .active()
            .filter(|doc| doc.highlighter.language().id == "markdown")
        else {
            return false;
        };
        let Some(text) = doc.text_range(0, usize::MAX) else {
            return false;
        };
        let wanted = crate::app::preview::markdown::percent_decode(anchor).to_lowercase();
        winc_preview::markdown::parse(&text)
            .heading_keys()
            .into_iter()
            .flatten()
            .any(|key| key == wanted)
    }

    /// 在源代码中跳到锚点 `anchor` 对应的标题行，返回是否找到；锚点的算法同预览。
    pub(in crate::app) fn go_to_heading(&mut self, anchor: &str) -> bool {
        let Some(text) = self
            .editor
            .active()
            .and_then(|doc| doc.text_range(0, usize::MAX))
        else {
            return false;
        };
        let wanted = crate::app::preview::markdown::percent_decode(anchor).to_lowercase();
        let keys = winc_preview::markdown::parse(&text).heading_keys();
        let Some(nth) = (keys.iter().flatten()).position(|key| *key == wanted) else {
            return false;
        };
        // 第 `nth` 个标题所在的行：1 到 6 个 `#` 加空白开头的行，或下一行全是 `=`、`-` 的行；
        // 代码块中的除外。
        let lines: Vec<&str> = text.lines().collect();
        let ruled = |line: &str| {
            let line = line.trim();
            !line.is_empty() && (line.bytes().all(|b| b == b'=') || line.bytes().all(|b| b == b'-'))
        };
        let mut fenced = false;
        let mut heading = |at: usize| {
            let line = lines[at].trim_start();
            if line.starts_with("```") || line.starts_with("~~~") {
                fenced = !fenced;
                return false;
            }
            let title = line.trim_start_matches('#');
            let level = line.len() - title.len();
            let atx = (1..=6).contains(&level) && !title.starts_with(|c: char| !c.is_whitespace());
            let underlined = level == 0
                && !line.is_empty()
                && !ruled(line)
                && lines.get(at + 1).is_some_and(|next| ruled(next));
            !fenced && (atx || underlined)
        };
        let Some(line) = (0..lines.len()).filter(|&at| heading(at)).nth(nth) else {
            return false;
        };
        self.go_to(line, 0, 0);
        true
    }
}
