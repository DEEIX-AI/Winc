//! 快速打开里的 `%文字`。搜索任务只随本次输入存活，侧栏和查找对话框可以同时搜索。

use winc_editor::{FileResult, LineMatch, ProjectSearch, Query};

use super::*;
use crate::app::workspace::global::SEARCH_DELAY;

#[derive(Default)]
pub(super) struct ContentSearch {
    /// 列出的结果。
    engine: ProjectSearch,
    /// 改词之后的搜索，有结果或搜完时换下 `engine`。此前留着旧结果，列表不会先收起再展开。
    next: Option<ProjectSearch>,
    due: Option<Instant>,
    /// 用户移动过选中项时，记住文件和文件内的匹配序号。新文件可能插在它之前。
    picked: Option<(PathBuf, usize)>,
}

impl ContentSearch {
    /// 当前文字是否还没有结果。此时列出的是改词之前的结果，不能打开。
    fn is_pending(&self) -> bool {
        self.due.is_some() || self.next.is_some()
    }

    /// 同一文件的各处匹配相邻，例如 `[0, 0, 1, 1, 1]` 的第 4 行是文件 1 的第 2 处匹配。
    fn occurrence(&self, hits: &[usize], row: usize) -> Option<(&FileResult, usize)> {
        let file = *hits.get(row)?;
        let first = hits.partition_point(|&i| i < file);
        Some((self.engine.results.get(file)?, row - first))
    }
}

impl Picker {
    pub(super) fn drop_content_search(&mut self) {
        if self.content.take().is_some() {
            self.hits.clear();
        }
    }

    /// 返回要查找的文字。`%` 后习惯性输入的一个空格不算，例如 `% foo` 查找 `foo`。
    fn content_query(&self) -> &str {
        let text = self.input.text().strip_prefix('%').unwrap_or_default();
        text.strip_prefix(' ').unwrap_or(text)
    }

    pub(super) fn schedule_content_search(&mut self) {
        self.index.forget_query();
        let empty = self.content_query().is_empty();
        if empty || self.content.is_none() {
            self.hits.clear();
            self.content = None;
        }

        let search = self.content.get_or_insert_default();
        search.engine.stop();
        search.next = None;
        search.due = (!empty).then(|| Instant::now() + SEARCH_DELAY);
    }

    /// 正在按正文查找时，返回列出的结果，以及当前文字是否还没有结果（列出的是改词之前的）。
    pub(crate) fn content_search(&self) -> Option<(&ProjectSearch, bool)> {
        let search = self.content.as_ref()?;
        Some((&search.engine, search.is_pending()))
    }

    pub(crate) fn content_row(&self, row: usize) -> Option<(&FileResult, &LineMatch)> {
        let (file, index) = self.content.as_ref()?.occurrence(&self.hits, row)?;
        Some((file, file.matches.get(index)?))
    }

    pub(super) fn remember_content_selection(&mut self) {
        if let Some(search) = &mut self.content
            && let Some((file, index)) = search.occurrence(&self.hits, self.selected)
        {
            search.picked = Some((file.path.clone(), index));
        }
    }

    /// 收取后台送来的结果，列表有变化时返回选中项下移的行数。
    fn poll_content_results(&mut self) -> Option<usize> {
        let search = self.content.as_mut()?;
        if let Some(next) = &mut search.next {
            next.poll();
            if next.is_running() && next.results.is_empty() {
                return None;
            }
            search.engine = search.next.take()?;
            search.picked = None;
            self.selected = 0;
            self.scroll = 0.0;
        } else if !search.engine.poll() {
            return None;
        }
        Some(self.list_content_rows())
    }

    /// 按结果重新排列各行，返回选中项下移的行数：搜索途中只会插入新文件，选中项不会上移。
    fn list_content_rows(&mut self) -> usize {
        let Some(search) = &self.content else {
            return 0;
        };
        let before = self.selected;
        self.hits.clear();
        for (i, file) in search.engine.results.iter().enumerate() {
            if let Some((path, index)) = &search.picked
                && *path == file.path
            {
                self.selected = self.hits.len() + index;
            }
            self.hits.extend(std::iter::repeat_n(i, file.matches.len()));
        }
        self.selected.saturating_sub(before)
    }
}

impl App {
    /// 是否正在按正文查找，即快速打开的输入框以 `%` 开头。
    pub(super) fn picker_searches_content(&self) -> bool {
        self.picker_in_text_mode() && self.overlays.picker.input.text().starts_with('%')
    }

    fn start_picker_search(&self, text: &str) -> ProjectSearch {
        let query = Query {
            text: text.to_owned(),
            ..Query::default()
        };
        let proxy = self.link.proxy.clone();
        let wake = move || {
            if let Some(proxy) = &proxy {
                let _ = proxy.send_event(UserEvent::Searched);
            }
        };

        let mut engine = ProjectSearch::default();
        if let Some(root) = self.editor.root() {
            engine.set_extra_folders(self.extra_folders());
            engine.start(root, &query, self.dirty_ropes(), wake);
        } else {
            let (files, untitled) = self.open_search_documents();
            engine.start_in_open(None, &query, files, untitled, wake);
        }
        engine
    }

    /// 到期后启动搜索，分批收取结果，返回下一次需要唤醒的时刻。
    pub(in crate::app) fn poll_picker_search(&mut self, now: Instant) -> Option<Instant> {
        let picker = &self.overlays.picker;
        if let Some(due) = picker.content.as_ref()?.due {
            if now < due {
                return Some(due);
            }
            let next = self.start_picker_search(picker.content_query());
            let search = self.overlays.picker.content.as_mut()?;
            search.due = None;
            search.next = Some(next);
            self.request_redraw();
        }

        if let Some(moved) = self.overlays.picker.poll_content_results() {
            self.content_rows_changed(moved);
        }
        let search = self.overlays.picker.content.as_ref()?;
        let running = search.next.as_ref().unwrap_or(&search.engine).is_running();
        running.then_some(now + GLOBAL_POLL)
    }

    /// 列表变化后重新布局。选中项下移了 `moved` 行时滚动量同样移动，屏幕上的行不动。
    fn content_rows_changed(&mut self, moved: usize) {
        self.relayout();
        let scroll = self.overlays.picker.scroll + moved as f32 * PICKER_ROW;
        self.set_pane_scroll(ScrollTarget::Picker, scroll);
        self.request_redraw();
    }

    pub(super) fn accept_content_match(&mut self) {
        if let Some(search) = &mut self.overlays.picker.content
            && search.is_pending()
        {
            // 旧结果不能打开。还在等输入停顿时，回车使搜索马上开始。
            let now = Instant::now();
            search.due = search.due.map(|_| now);
            self.poll_picker_search(now);
            return;
        }

        let picker = &self.overlays.picker;
        let Some((file, found)) = picker.content_row(picker.selected) else {
            return;
        };
        let (path, line, cols) = (file.path.clone(), found.line, found.cols.clone());
        self.close_picker();
        // 与文件列表相同：选的是符号链接还是真实路径，文件树就定位到哪一项。
        self.editor.choose_spelling(&path);
        self.open_search_match(&path, line, cols.start, cols.len());
    }
}

#[cfg(test)]
impl App {
    /// 模拟搜索途中又收到一个文件，`file` 排在已有结果之前。
    pub(in crate::app) fn content_result_arrives(&mut self, file: FileResult) {
        let picker = &mut self.overlays.picker;
        picker
            .content
            .as_mut()
            .unwrap()
            .engine
            .results
            .insert(0, file);
        let moved = picker.list_content_rows();
        self.content_rows_changed(moved);
    }
}
