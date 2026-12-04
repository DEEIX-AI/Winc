//! 底部面板与对话框右侧预览的内容：选中处周围的几行。
//!
//! 「在文件中查找」和「书签」两个面板的预览共用这里的读取与缓存：已经从磁盘读入的文档用内存
//! 里的文本；没打开的文件才去读磁盘，过大的文件不为几行预览读进内存。

use std::path::{Path, PathBuf};

use winc_core::Lines;
use winc_editor::Document;
use winc_syntax::LineState;

use super::search_dialog::CONTEXT_STATE_BUDGET;

/// 缓存的预览内容：选中处周围的几行，按（路径，行号，行数）判断能否沿用。
pub(crate) struct Context {
    /// 选中处的路径和行号。
    pub(crate) at: (PathBuf, usize),
    /// 要取的行数；文件较短时多于 `lines` 的行数。
    pub(crate) taken: usize,
    /// 首行的行号。
    pub(crate) first: usize,
    pub(crate) lines: Vec<String>,
    /// 首行行首的高亮状态：跨行的结构（块注释、Vue 的 `<script>`）中的行据此着色。
    pub(crate) state: LineState,
}

impl Context {
    /// 缓存对 `path` 第 `line` 行、`count` 行以内够用时取出来：`(选中行, 首行, 各行, 首行行首状态)`。
    ///
    /// 上次没有读到内容的（各行为空）也返回 `None`，不在每一帧重新读取。
    pub(crate) fn cached(
        &self,
        path: &Path,
        line: usize,
        count: usize,
    ) -> Option<(usize, usize, Vec<String>, LineState)> {
        let usable = self.at.0 == path && self.at.1 == line && self.taken >= count;
        (usable && !self.lines.is_empty())
            .then(|| (line, self.first, self.lines.clone(), self.state))
    }
}

/// 读出 `path` 第 `line` 行周围 `count` 行，返回 `(首行行号, 各行, 首行行首的高亮状态)`。
///
/// 文档已经读入内存时用它的文本（行首状态按编辑区的做法推算）；没打开的文件才去读磁盘，超过
/// [`winc_editor::LARGE_FILE`] 的文件不读，返回空。
pub(crate) fn read(
    documents: &mut [Document],
    path: &Path,
    line: usize,
    count: usize,
) -> (usize, Vec<String>, LineState) {
    let first = line.saturating_sub(count / 2);
    let open = (documents.iter_mut()).find(|doc| doc.path.as_deref() == Some(path));
    let (lines, state) = match open {
        Some(doc) => {
            let state = (doc.highlight_state(first, CONTEXT_STATE_BUDGET))
                .unwrap_or_else(|| doc.approx_highlight_state(first));
            let text = doc.text();
            let lines = (first..(first + count).min(text.line_count()))
                .map(|l| text.line_content(l).slice().to_string())
                .collect();
            (lines, state)
        }
        // 过大的文件不为几行预览读进内存；读不到的与之相同，记为没有内容。
        None => {
            let small = |m: winc_backend::fs::Metadata| m.len <= winc_editor::LARGE_FILE;
            let bytes = (winc_backend::fs::metadata(path).is_ok_and(small))
                .then(|| winc_backend::fs::read(path).ok())
                .flatten()
                .unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            let lines = text.lines().skip(first).take(count);
            let lines = lines.map(str::to_owned).collect();
            let language = winc_syntax::detect(&winc_editor::display_name(path));
            // 推算只用到首行之前的内容。
            let end = match first {
                0 => 0,
                n => (text.match_indices('\n').nth(n - 1)).map_or(text.len(), |(i, _)| i + 1),
            };
            let rope = ropey::Rope::from_str(&text[..end]);
            let state =
                winc_editor::line_highlight_states(&rope, language, &[first], CONTEXT_STATE_BUDGET);
            (lines, state[0])
        }
    };
    (first, lines, state)
}
