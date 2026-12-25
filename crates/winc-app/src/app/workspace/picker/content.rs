//! 快速打开里的 `%文字`。搜索任务只随本次输入存活，侧栏和查找对话框可以同时搜索。

use winc_editor::{FileResult, LineMatch, ProjectSearch, Query};

use super::*;
use crate::app::workspace::global::SEARCH_DELAY;

pub(super) struct ContentSearch {
    engine: ProjectSearch,
    due: Option<Instant>,
    /// 用户移动过选中项时，记住文件和文件内的匹配序号。新文件可能插在它之前。
    picked: Option<(PathBuf, usize)>,
}

impl ContentSearch {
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

    pub(super) fn schedule_content_search(&mut self) {
        self.hits.clear();
        self.index.forget_query();
        let due = (self.input.text() != "%").then(|| Instant::now() + SEARCH_DELAY);
        self.content = Some(Box::new(ContentSearch {
            engine: ProjectSearch::default(),
            due,
            picked: None,
        }));
    }

    /// 正在按正文查找时，返回这次查询的结果和是否还在等输入停顿。
    pub(crate) fn content_search(&self) -> Option<(&ProjectSearch, bool)> {
        let search = self.content.as_ref()?;
        Some((&search.engine, search.due.is_some()))
    }

    pub(crate) fn content_row(&self, row: usize) -> Option<(&FileResult, &LineMatch)> {
        let (file, index) = self.content.as_ref()?.occurrence(&self.hits, row)?;
        Some((file, file.matches.get(index)?))
    }

    pub(super) fn remember_content_selection(&mut self) {
        if let Some(search) = &mut self.content
            && search.engine.is_running()
            && let Some((file, index)) = search.occurrence(&self.hits, self.selected)
        {
            search.picked = Some((file.path.clone(), index));
        }
    }

    fn poll_content_results(&mut self) -> bool {
        let Some(search) = &mut self.content else {
            return false;
        };
        if !search.engine.poll() {
            return false;
        }

        self.hits.clear();
        for (i, file) in search.engine.results.iter().enumerate() {
            if let Some((path, index)) = &search.picked
                && *path == file.path
            {
                self.selected = self.hits.len() + index;
            }
            self.hits.extend(std::iter::repeat_n(i, file.matches.len()));
        }
        true
    }
}

impl App {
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
            let engine = self.start_picker_search(picker.input.text().strip_prefix('%')?);
            let search = self.overlays.picker.content.as_mut()?;
            search.due = None;
            search.engine = engine;
            self.request_redraw();
        }

        let selected = self.overlays.picker.selected;
        if self.overlays.picker.poll_content_results() {
            if selected != self.overlays.picker.selected {
                self.relayout();
                self.picker_reveal();
            }
            self.request_redraw();
        }
        let search = self.overlays.picker.content.as_ref()?;
        search.engine.is_running().then_some(now + GLOBAL_POLL)
    }

    pub(super) fn accept_content_match(&mut self) {
        let picker = &self.overlays.picker;
        let Some((file, found)) = picker.content_row(picker.selected) else {
            return;
        };
        let (path, line, cols) = (file.path.clone(), found.line, found.cols.clone());
        self.close_picker();
        self.open_search_match(&path, line, cols.start, cols.len());
    }
}
