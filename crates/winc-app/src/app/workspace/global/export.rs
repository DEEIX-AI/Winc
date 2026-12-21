//! 复制搜索结果、生成搜索结果文档，定位文档中各行对应的源文件。

use winc_core::text::line_slice;

use super::*;

impl App {
    /// 把当前全局搜索结果的全部匹配行（同一行多处匹配仅输出一次）复制到剪贴板。
    pub(in crate::app) fn copy_all_global_search_results(&mut self) {
        let text = self.collect_engine_lines(&self.panels.global.engine);
        self.copy_search_text(text);
    }

    /// 把非空的搜索结果文本写入剪贴板并给出轻提示。
    pub(in crate::app::workspace) fn copy_search_text(&mut self, text: String) {
        if text.is_empty() {
            return;
        }
        self.set_clipboard(text, false);
        self.flash(t!("workspace-search-line-copied"));
    }

    /// 把第 `index` 个结果行（匹配行）所在那一行的文字复制到剪贴板，不带行尾。
    ///
    /// 预览去掉了行首空白、可能截去两端，所以取原文：文件打开着时取文档里的（可能还没保存），
    /// 否则读磁盘上的文件；都取不到（超大文件、刚被删掉）时才用预览。
    pub(super) fn copy_result_line(&mut self, index: usize) {
        let Some(&ResultRow::Match(f, m)) = self.panels.global.rows().get(index) else {
            return;
        };
        let file = &self.panels.global.engine.results[f];
        let found = &file.matches[m];
        let text = self
            .line_text(&file.path, found.line)
            .unwrap_or_else(|| found.preview.clone());
        self.set_clipboard(text, false);
        self.flash(t!("workspace-search-line-copied"));
    }

    /// 将当前全局搜索结果按文件与行号整理后打开到新的可编辑未命名标签页，便于二次搜索、编辑或保存。
    ///
    /// 已打开文档和较小的本地文件会读出完整行文（避免日志长行被侧栏预览截断），远端或超大文件
    /// 回退到预览文本，不阻塞界面线程。
    pub(in crate::app) fn open_search_results_in_editor(&mut self) {
        if !self
            .panels
            .global
            .engine
            .results
            .iter()
            .any(|f| !f.matches.is_empty())
        {
            return;
        }
        let query = self.panels.global.query.text().to_owned();
        let (text, targets) = self.format_engine_results(&self.panels.global.engine, &query);
        self.open_formatted_search_results(&query, &text, targets);
    }

    /// 将已整理好的搜索结果文本打开到新的可编辑未命名标签页，并记录各行对应的原始位置。
    pub(in crate::app::workspace) fn open_formatted_search_results(
        &mut self,
        query: &str,
        text: &str,
        targets: Vec<Option<SearchEditorTarget>>,
    ) {
        let title = search_editor_title(query);
        let index = self.editor.open_untitled_with(&title, text);
        let doc = &self.editor.documents[index];
        let (id, revision) = (doc.id, doc.revision);
        let open: HashSet<DocumentId> = self.editor.documents.iter().map(|d| d.id).collect();
        self.panels
            .global
            .result_editors
            .retain(|doc_id, _| open.contains(doc_id));
        if !targets.is_empty() {
            self.panels.global.result_editors.insert(
                id,
                SearchEditorLinks {
                    revision,
                    lines: targets,
                },
            );
        }
        self.set_focus(Focus::Editor);
        self.relayout();
        self.ensure_caret_visible();
        self.request_redraw();
    }

    /// 返回当前结果标签页中字符位置 `pos` 所在行对应的原始文件、行号和列号；文档已被编辑、
    /// 不是结果标签页或该行不可跳转时返回 `None`。
    pub(in crate::app) fn search_result_target_at(
        &self,
        pos: usize,
    ) -> Option<(PathBuf, Option<usize>, usize)> {
        let doc = self.editor.active()?;
        let links = self
            .panels
            .global
            .result_editors
            .get(&doc.id)
            .filter(|links| links.revision == doc.revision)?;
        let (line, col) = doc.text().pos_to_line_col(pos);
        let target = links.lines.get(line)?.as_ref()?;
        let col = match (target.line, target.text_col) {
            (Some(_), Some(start)) => col.saturating_sub(start),
            _ => 0,
        };
        Some((target.path.clone(), target.line, col))
    }

    /// 打开结果标签页中一行对应的原始文件；有行号时把光标放到第 `line` 行第 `col` 列（从 0 起）。
    pub(in crate::app) fn open_search_result_target(
        &mut self,
        path: &Path,
        line: Option<usize>,
        col: usize,
    ) {
        let then = move |app: &mut App| {
            if let Some(line) = line {
                app.jump_to(line, col, 0);
            }
        };
        if untitled_id(path).is_some() {
            self.open_untitled_result(path, then);
        } else {
            self.open_path_then(path, then);
        }
    }

    /// 将搜索结果整理为按文件分组、行号右对齐的纯文本（同一行多处匹配仅输出一次），同时返回
    /// 每一行对应的原始位置。
    pub(in crate::app::workspace) fn format_engine_results(
        &self,
        engine: &ProjectSearch,
        query: &str,
    ) -> (String, Vec<Option<SearchEditorTarget>>) {
        use std::fmt::Write;

        let files = engine
            .results
            .iter()
            .filter(|f| !f.matches.is_empty())
            .count();
        let total: usize = engine.results.iter().map(|f| f.matches.len()).sum();
        let more = if engine.is_truncated() || engine.gave_up() || engine.remote_failed() {
            "+"
        } else {
            ""
        };
        let summary = t!(
            "workspace-search-summary",
            files = files,
            total = total,
            more = more
        );
        let mut out = String::new();
        let mut targets = Vec::new();
        let single = query.replace('\r', "").replace('\n', "↵");
        if single.is_empty() {
            let _ = writeln!(out, "# {summary}");
        } else {
            let _ = writeln!(out, "# {summary} — {single}");
        }
        targets.push(None);
        let mut budget = EXPORT_MAX_TOTAL_BYTES;
        for file in engine.results.iter() {
            if file.matches.is_empty() {
                continue;
            }
            out.push('\n');
            targets.push(None);
            let _ = writeln!(out, "{}:", file.relative);
            targets.push(Some(SearchEditorTarget {
                path: file.path.clone(),
                line: None,
                text_col: None,
            }));
            let max_line = file.matches.last().map_or(1, |m| m.line + 1);
            let width = max_line.to_string().len().max(2);
            self.visit_file_match_lines(file, &mut budget, |line_idx, text, full| {
                let prefix = format!("  {:>width$}: ", line_idx + 1);
                let _ = writeln!(out, "{prefix}{text}");
                targets.push(Some(SearchEditorTarget {
                    path: file.path.clone(),
                    line: Some(line_idx),
                    text_col: full.then_some(prefix.len()),
                }));
            });
        }
        (out, targets)
    }

    /// 收集搜索结果中全部匹配行的原文（同一行多处匹配仅输出一次），按换行拼接。
    pub(in crate::app) fn collect_engine_lines(&self, engine: &ProjectSearch) -> String {
        let mut out = String::new();
        let mut budget = EXPORT_MAX_TOTAL_BYTES;
        for file in engine.results.iter() {
            if file.matches.is_empty() {
                continue;
            }
            self.visit_file_match_lines(file, &mut budget, |_, text, _| {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(text);
            });
        }
        out
    }

    /// 按行去重遍历 `file` 中的所有匹配行，优先取已打开文档或小文件的完整原文，否则回退到预览；
    /// 回调第三个参数表示是否为完整行文（未因侧栏预览被截断）。
    fn visit_file_match_lines(
        &self,
        file: &winc_editor::FileResult,
        budget: &mut u64,
        mut emit: impl FnMut(usize, &str, bool),
    ) {
        let open_doc = self.result_document(&file.path);
        let disk_text = if open_doc.is_none()
            && untitled_id(&file.path).is_none()
            && !winc_backend::is_remote(&file.path)
        {
            winc_backend::fs::metadata(&file.path)
                .ok()
                .filter(|meta| meta.len <= EXPORT_MAX_FILE_BYTES && meta.len <= *budget)
                .and_then(|meta| {
                    let bytes = winc_backend::fs::read(&file.path).ok()?;
                    *budget = budget.saturating_sub(meta.len);
                    Some(winc_editor::encoding::decode_unknown(&bytes).0)
                })
        } else {
            None
        };
        let disk_lines: Option<Vec<&str>> = disk_text.as_deref().map(|t| t.lines().collect());
        let mut last_line = None;
        for m in &file.matches {
            if last_line == Some(m.line) {
                continue;
            }
            last_line = Some(m.line);
            let line = if let Some(doc) = open_doc {
                let text = doc.text();
                (m.line < text.line_count()).then(|| {
                    text.line_prefix(m.line, winc_core::text::MAX_LINE_BYTES)
                        .slice()
                        .to_string()
                })
            } else if let Some(lines) = &disk_lines {
                lines.get(m.line).map(|s| (*s).to_owned())
            } else {
                None
            };
            let full = line.is_some();
            let text = line.as_deref().unwrap_or(&m.preview);
            emit(m.line, text, full);
        }
    }

    /// 返回文件 `path` 第 `line` 行（从 0 起）的文字，不带行尾；见 [`Self::copy_result_line`]。
    pub(in crate::app::workspace) fn line_text(&self, path: &Path, line: usize) -> Option<String> {
        if let Some(doc) = self.result_document(path) {
            let rope = doc.text().rope()?;
            return (line < rope.len_lines()).then(|| line_slice(rope, line).to_string());
        }
        // 未命名文档的键不是路径；远端文件或超过上限的大文件不在界面线程整篇读盘。
        if untitled_id(path).is_some() || winc_backend::is_remote(path) {
            return None;
        }
        let meta = winc_backend::fs::metadata(path).ok()?;
        if meta.len > EXPORT_MAX_FILE_BYTES {
            return None;
        }
        let bytes = winc_backend::fs::read(path).ok()?;
        let (text, _) = winc_editor::encoding::decode_unknown(&bytes);
        text.lines().nth(line).map(str::to_owned)
    }

    /// 同 [`Self::line_text`]，但按 `lines` 的路径缓存读盘（HIGH-2）：同一次复制/导出里每个文件
    /// 最多读一次，读之前过 [`EXPORT_MAX_FILE_BYTES`]（单文件）与 [`EXPORT_MAX_TOTAL_BYTES`]
    /// （本次操作累计）预算；远端工作区、未命名文档、超预算与读失败都不读盘、返回 `None`，
    /// 调用方回退到 `place.preview`——与平铺路径的 `visit_file_match_lines` 同一套保护。
    ///
    /// 取行按 [`ExportText`] 的行起始表二分定位，不再每次从文件头逐行扫（同一次导出里行号靠后
    /// 的匹配要扫过前面每一行，残留 O(匹配数 × 行数)）。
    pub(in crate::app::workspace) fn cached_line_text(
        &self,
        lines: &mut ExportLines,
        path: &Path,
        line: usize,
    ) -> Option<String> {
        if let Some(doc) = self.result_document(path) {
            let rope = doc.text().rope()?;
            return (line < rope.len_lines()).then(|| line_slice(rope, line).to_string());
        }
        // 未命名文档的键不是路径，不读磁盘；远端工作区不能在界面线程上同步读（原先逐处读会
        // 卡在 SSH 上，见 HIGH-2）。
        if untitled_id(path).is_some() || winc_backend::is_remote(path) {
            return None;
        }
        if let Some(entry) = lines.files.get(path) {
            return entry
                .as_ref()
                .and_then(|text| text.line(line).map(str::to_owned));
        }
        let entry = read_export_file(path, &mut lines.budget);
        let found = entry
            .as_ref()
            .and_then(|text| text.line(line).map(str::to_owned));
        lines.files.insert(path.to_path_buf(), entry);
        found
    }
}

/// 一次复制/导出期间按路径缓存的文件内容（HIGH-2）：记录分支原先逐处整文件 `fs::read`，同一
/// 个文件的每一行都重读一遍、没有预算、也不判远端。
pub(crate) struct ExportLines {
    /// 已经读出来的文件内容；`None` 表示这个文件本次不读（远端、超预算、读失败）。
    files: HashMap<PathBuf, Option<ExportText>>,
    /// 本次操作还剩的读盘预算（字节）。
    budget: u64,
}

impl Default for ExportLines {
    fn default() -> Self {
        Self {
            files: HashMap::new(),
            budget: EXPORT_MAX_TOTAL_BYTES,
        }
    }
}

/// 读出来的文件文字与它的行起始下标：同一次导出里按行取文时二分定位（HIGH-2），不再每次
/// `lines().nth(line)` 从文件头逐行扫。
struct ExportText {
    text: String,
    /// 每行首字节的下标，切分与 `str::lines()` 完全一致（换行符不计入行内，`\r\n` 的 `\r`
    /// 归上一行；文件末尾没有换行时最后一行也算一行）。
    starts: Vec<usize>,
}

impl ExportText {
    fn new(text: String) -> Self {
        let mut starts = Vec::new();
        let mut at = 0;
        for (index, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(at);
                at = index + 1;
            }
        }
        // `lines()` 不产出末尾换行后面的空行。
        if at < text.len() {
            starts.push(at);
        }
        Self { text, starts }
    }

    /// 第 `line` 行（从 0 起）的文字，与 `text.lines().nth(line)` 一致。
    fn line(&self, line: usize) -> Option<&str> {
        let start = *self.starts.get(line)?;
        let end = match self.starts.get(line + 1) {
            // 下一行从换行符后面开始：本行到换行符为止。
            Some(&next) => next - 1,
            // 最后一行：到行尾换行为止，没有换行就到文件尾。
            None => self.text[start..]
                .find('\n')
                .map_or(self.text.len(), |at| start + at),
        };
        let raw = &self.text[start..end];
        // 行尾是 `\r\n` 时把 `\r` 一并去掉；没有行尾换行（文件末行）时它是行内文字。
        if end < self.text.len() && self.text.as_bytes()[end] == b'\n' {
            Some(raw.strip_suffix('\r').unwrap_or(raw))
        } else {
            Some(raw)
        }
    }
}

/// 读 `path` 的全部文字供一次导出/复制使用：过单文件与剩余预算，超了或读不出来返回 `None`。
fn read_export_file(path: &Path, budget: &mut u64) -> Option<ExportText> {
    let meta = winc_backend::fs::metadata(path).ok()?;
    if meta.len > EXPORT_MAX_FILE_BYTES || meta.len > *budget {
        return None;
    }
    let bytes = winc_backend::fs::read(path).ok()?;
    *budget = budget.saturating_sub(meta.len);
    let (text, _) = winc_editor::encoding::decode_unknown(&bytes);
    Some(ExportText::new(text))
}

/// 导出或复制搜索结果时，单个离线文件与一次操作读取原文的字节上限。
pub(in crate::app::workspace) const EXPORT_MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub(in crate::app::workspace) const EXPORT_MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;

/// 生成搜索结果标签页的标题：把多行查询压为单行，并在过长时截断。
fn search_editor_title(query: &str) -> String {
    const MAX_CHARS: usize = 24;
    let single = query.replace(['\r', '\n'], " ");
    let trimmed = single.trim();
    if trimmed.is_empty() {
        return t!("workspace-sidebar-search").to_owned();
    }
    let mut chars = trimmed.chars();
    let short: String = chars.by_ref().take(MAX_CHARS).collect();
    let shown = if chars.next().is_some() {
        format!("{short}…")
    } else {
        short
    };
    t!("workspace-search-editor-title", query = shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 行切分与 `str::lines()` 逐行一致（含 `\r\n`、空行、末尾无换行与结尾孤立 `\r`）：按行取文
    /// 换成行起始表二分后，导出文本不能有一个字节的差别。
    #[test]
    fn export_text_lines_match_str_lines() {
        for text in [
            "a\nb\n",
            "a\r\nb\r\n",
            "",
            "\n",
            "a\n\nb",
            "no newline",
            "trailing\r",
            "a\r\n\nb\r",
            "第\n二\n行\n",
        ] {
            let split = ExportText::new(text.to_owned());
            for line in 0..text.lines().count() + 2 {
                assert_eq!(
                    split.line(line),
                    text.lines().nth(line),
                    "{text:?} 的第 {line} 行"
                );
            }
        }
    }

    /// 读盘过预算：预算不够、超过单文件上限都不读盘也不扣预算；读了就按文件大小扣。
    #[test]
    fn read_export_file_honors_budget_and_the_single_file_cap() {
        let dir = tempfile::tempdir().unwrap();
        let small = dir.path().join("small.log");
        std::fs::write(&small, "one\ntwo\n").unwrap();
        let len = std::fs::metadata(&small).unwrap().len();

        // 预算不够：不读盘，预算原样留着（调用方回退 place.preview）。
        let mut budget = len - 1;
        assert!(read_export_file(&small, &mut budget).is_none());
        assert_eq!(budget, len - 1, "没读就不扣预算");

        // 预算够：读一次并按文件大小扣。
        let mut budget = 1024;
        let text = read_export_file(&small, &mut budget).expect("预算够就读得出来");
        assert_eq!(text.line(1), Some("two"));
        assert_eq!(budget, 1024 - len);

        // 超过单文件上限（稀疏文件撑到 8MB+1，不落盘）：不读盘、不扣预算。
        let big = dir.path().join("big.log");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(EXPORT_MAX_FILE_BYTES + 1).unwrap();
        let mut budget = u64::MAX;
        assert!(read_export_file(&big, &mut budget).is_none());
        assert_eq!(budget, u64::MAX, "超上限的文件一个字节都不读");

        // 不存在的文件读不出来，同样返回 None。
        let mut budget = 1024;
        assert!(read_export_file(&dir.path().join("missing.log"), &mut budget).is_none());
        assert_eq!(budget, 1024);
    }

    /// 同一次导出里按路径缓存：同一文件的多处匹配只读一次盘（预算只扣一次），预算耗尽与远端
    /// 路径都不再读盘、返回 `None`，调用方回退 `place.preview`（HIGH-2）。
    #[test]
    fn cached_line_text_reads_each_file_once_and_falls_back_when_out_of_budget() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.log");
        let second = dir.path().join("second.log");
        std::fs::write(&first, "first one\nfirst two\nfirst three\n").unwrap();
        std::fs::write(&second, "second one\n").unwrap();
        let first_len = std::fs::metadata(&first).unwrap().len();

        let app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );
        let mut lines = ExportLines::default();
        assert_eq!(
            app.cached_line_text(&mut lines, &first, 1).as_deref(),
            Some("first two")
        );
        let after_first = lines.budget;
        assert_eq!(
            after_first,
            EXPORT_MAX_TOTAL_BYTES - first_len,
            "读一次按文件大小扣预算"
        );
        // 同一文件的第二处匹配：直接取缓存，不再扣预算（原先逐处整文件读）。
        assert_eq!(
            app.cached_line_text(&mut lines, &first, 2).as_deref(),
            Some("first three")
        );
        assert_eq!(lines.budget, after_first, "同一个文件只读一次盘");

        // 预算耗尽：后面的文件读不出来，返回 None 由调用方回退预览。
        lines.budget = 0;
        assert!(app.cached_line_text(&mut lines, &second, 0).is_none());
        assert_eq!(lines.budget, 0);

        // 远端路径：一个字节都不读（原先逐处读会卡在界面线程的同步 SSH 上），预算原样留着。
        lines.budget = 4096;
        let remote = winc_backend::virtual_path(
            &winc_backend::Target::new("myhost").expect("合法的连接目标"),
            b"/share/notes.log",
        );
        assert!(winc_backend::is_remote(&remote), "构造出的应是远端路径");
        assert!(app.cached_line_text(&mut lines, &remote, 0).is_none());
        assert_eq!(lines.budget, 4096, "远端路径不读盘也不扣预算");
    }
}
