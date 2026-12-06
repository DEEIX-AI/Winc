//! 源代码中的链接：`⌘` 单击（其他平台为 `Ctrl` 单击）、右键菜单和命令打开光标处的网址、
//! Markdown 链接或维基链接；按住修饰键时鼠标下的链接加下划线。接入语言服务器的文档中，鼠标下
//! 可以转到定义的名字同样加下划线；未接入服务器的代码文件也按名字识别。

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

    /// 返回窗口坐标 (`x`, `y`) 实际落到的字符位置；鼠标在行尾空白或末行之下时返回 `None`。
    fn hover_pos_at(&self, x: f32, y: f32) -> Option<usize> {
        let doc = self.editor.active()?;
        let (row, cell) = self.row_and_cell(x, y)?;
        if row < 0.0 || cell < 0.0 || row as usize >= doc.row_count() {
            return None;
        }
        let (row, cell) = (row as usize, cell.floor() as usize);
        let tab_width = self.editor.active_tab_width();
        if doc.is_wrapping() {
            let (line, _) = doc.line_and_part(row);
            if doc.text().line_len(line) > LINE_MAX {
                return None;
            }
            let pos = doc.pos_in_row(row, cell, tab_width);
            let (line, col) = doc.text().pos_to_line_col(pos);
            return (col < doc.text().line_len(line)).then_some(pos);
        }
        let line = doc.line_of_row(row);
        let line_len = doc.text().line_len(line);
        if line_len > LINE_MAX || cell >= doc.col_to_cell(line, line_len, tab_width) {
            return None;
        }
        let mut col = doc.cell_to_col(line, cell, tab_width);
        if col > 0 && cell < doc.col_to_cell(line, col, tab_width) {
            col -= 1;
        }
        (col < line_len).then(|| doc.text().line_col_to_pos(line, col))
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
        let url = match link.target {
            LinkTarget::Address(address) => address,
            LinkTarget::Wiki(name) => format!("{WIKI}{name}"),
        };
        Some(TextLink {
            doc: doc.id,
            revision: doc.revision,
            from: start + link.cols.start,
            to: start + link.cols.end,
            url: Some(url),
        })
    }

    /// 返回位置 `pos` 处可转到定义的名字；关键字、注释、字符串、数字和标记中的不算。
    ///
    /// 未接入语言服务器时，标记语言只在嵌入的代码中查找；这一行的高亮状态尚未推算到时
    /// 返回 `None`，推算到之后由 [`App::refresh_hover`] 重算。
    fn definition_name_at(&self, pos: usize) -> Option<TextLink> {
        let doc = self.editor.active().filter(|doc| doc.shows_text())?;
        let language = doc.highlighter.language();
        let lsp = doc.lsp_attached();
        if !lsp && !language.has_definitions() {
            return None;
        }
        let text = doc.text();
        let (line, col) = text.pos_to_line_col(pos);
        let len = text.line_len(line);
        if len > LINE_MAX {
            return None;
        }
        let start = pos - col;
        let line_text = doc.text_range(start, start + len)?;
        let state = if doc.is_large() {
            doc.known_highlight_state(line)?
        } else {
            doc.exact_highlight_state(line)?
        };
        let embedded = super::definition::embedded_language_at(doc, line, col, &line_text);
        if !lsp && language.is_markup() && embedded.is_none() {
            return None;
        }
        let chars: Vec<char> = line_text.chars().collect();
        let range = embedded
            .unwrap_or(language)
            .name_range(&chars, col)
            .filter(|r| r.contains(&col))?;
        let mut tokens = Vec::new();
        winc_syntax::highlight_text(language, &line_text, state, &mut tokens);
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
        })
    }

    /// 返回光标处的链接。
    pub(in crate::app) fn link_at_caret(&self) -> Option<TextLink> {
        let caret = self.editor.active()?.selection.head;
        self.text_link_at(caret)
    }

    /// 打开光标处的链接，返回光标是否在链接上。
    pub(in crate::app) fn open_link_at_caret(&mut self) -> bool {
        let Some(url) = self.link_at_caret().and_then(|link| link.url) else {
            return false;
        };
        self.open_link(&url);
        true
    }

    /// 打开光标处的链接；光标不在链接上时提示。
    pub(in crate::app) fn open_caret_link(&mut self) {
        if !self.open_link_at_caret() {
            self.flash(t!("editor-no-link"));
        }
    }

    /// 记下按住修饰键时鼠标下的链接或名字，供绘制下划线；鼠标移动、修饰键变化时调用，按住
    /// 修饰键时每绘制完一帧也调用（见 [`App::refresh_hover`]）。返回链接是否变化。
    pub(in crate::app) fn update_text_link(&mut self) -> bool {
        let (x, y) = self.pointer.mouse;
        let link = self
            .link_modifier()
            .then(|| {
                self.in_hovered_pane(|app| {
                    app.over_editor_text()
                        .then(|| app.hover_pos_at(x, y))
                        .flatten()
                        .and_then(|pos| {
                            app.text_link_at(pos)
                                .or_else(|| app.definition_name_at(pos))
                        })
                })
            })
            .flatten();
        let changed = self.pointer.link != link;
        if changed {
            self.pointer.link = link;
            self.request_redraw();
        }
        changed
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
