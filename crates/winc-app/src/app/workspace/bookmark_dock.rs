//! 底部面板的「书签」标签：把当前文档的书签钉在终端面板里（`⌥⌘L` 的浮窗仍然保留）。
//!
//! 与「在文件中查找」的底部面板同一套结构（见 [`crate::app::workspace::search_dialog`]）：`docked`
//! 记标签是否留着，`in_panel` 记此刻是不是它在显示。不同之处是列表始终按当前文档重建
//! （[`App::sync_bookmark_dock`]）：换标签、增删书签、编辑让书签行移动时都跟着变，不像浮窗那样
//! 用一次就被关掉。

use super::*;
use crate::app::editor::definition::{Place, Places, PlacesKind};
use crate::app::terminal::{Dock, header_height};
use crate::app::{PICKER_PAD, PICKER_ROW};
use crate::layout::PickerParts;
use winc_syntax::LineState;

/// 底部面板「书签」标签的状态；关掉标签后保留，下次打开沿用选中项。
#[derive(Default)]
pub struct BookmarkDock {
    /// 标签留着：点了终端标签以后仍然可以点回来。
    pub(crate) docked: bool,
    /// 底部面板此刻显示的是「书签」而不是终端。
    pub(crate) in_panel: bool,
    /// 当前文档的书签；没有标签时为 `None`。
    pub(crate) places: Option<Places>,
    /// 列出全部条目的序号（`places.items` 的下标），供 [`PlacesView::of`] 使用。
    pub(crate) hits: Vec<usize>,
    pub(crate) selected: usize,
    pub(crate) scroll: f32,
    /// 右侧预览的内容（选中的书签周围的几行），见 [`super::context::Context`]。
    context: Option<super::context::Context>,
    /// 列表依据的文档。
    doc: Option<DocumentId>,
    /// 列表依据的文档版本与书签行：两者都没变时不重建。
    stamp: Option<(u64, Vec<usize>)>,
}

/// 底部面板里此刻显示的面板标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelDock {
    /// 「在文件中查找」的结果。
    Search,
    /// 当前文档的书签。
    Bookmarks,
}

/// 「书签」标签的各部件位置。
#[derive(Debug, Clone, Copy)]
pub(crate) struct BookmarkDockParts {
    /// 标题行：「书签」、文件与数量。
    pub header: Rect,
    /// 左边的列表，按位置浮窗的行排布；只有 `list` 有内容。
    pub list: PickerParts,
    /// 右边的预览：选中的书签周围的几行，与「搜索」标签同一种排法。
    pub preview: Rect,
}

/// 「书签」标签中可以点击的部位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BookmarkDockPart {
    /// 标题行。
    Header,
    /// 列表中的一行，参数是它在 `hits` 中的序号。
    Row(usize),
    /// 其余部分。
    Body,
}

impl App {
    /// 底部面板正在显示「书签」标签。
    pub(crate) fn docked_bookmark_shown(&self) -> bool {
        self.bookmark_dock.docked
            && self.bookmark_dock.in_panel
            && self.terminal.dock_visible(Dock::Primary)
    }

    /// 底部面板里此刻显示的面板标签：搜索、书签，或者都没有（显示终端）。
    pub(crate) fn docked_panel(&self) -> Option<PanelDock> {
        if self.docked_search_shown() {
            Some(PanelDock::Search)
        } else if self.docked_bookmark_shown() {
            Some(PanelDock::Bookmarks)
        } else {
            None
        }
    }

    /// 返回「书签」标签的各部件位置；没有显示时返回 `None`。
    ///
    /// 与「搜索」标签同一张卡片：标签栏下面先是标题行（高 [`BAR_HEIGHT`]），再是列表，行放整数
    /// 行、上下各留 [`PICKER_PAD`]。
    pub(crate) fn bookmark_dock_parts(&self) -> Option<BookmarkDockParts> {
        if !self.docked_bookmark_shown() {
            return None;
        }
        let card = self.layout.terminal;
        let top = card.y + header_height(card);
        let header = Rect::new(
            card.x,
            top,
            card.w,
            BAR_HEIGHT.min((card.bottom() - top).max(0.0)),
        );
        // 左边是列表，右边是选中书签周围的几行：与「搜索」标签同一套排法（列表占 55%）。
        let top = header.bottom();
        let split = (card.x + card.w * 0.55).round();
        let room = (card.bottom() - top - 2.0 * PICKER_PAD).max(0.0);
        let rows = (room / PICKER_ROW).floor().max(0.0);
        let list = Rect::new(
            card.x,
            top + PICKER_PAD,
            (split - card.x).max(0.0),
            (rows * PICKER_ROW).min(room),
        );
        let list = PickerParts {
            bar: header,
            actions: Rect::new(card.x, top, 0.0, 0.0),
            list,
            footer: Rect::new(card.x, card.bottom(), 0.0, 0.0),
        };
        let preview = Rect::new(
            split,
            top,
            (card.right() - split).max(0.0),
            (card.bottom() - top).max(0.0),
        );
        Some(BookmarkDockParts {
            header,
            list,
            preview,
        })
    }

    /// 返回「书签」标签中 (`x`, `y`) 处的部位；没有显示或不在其中时返回 `None`。
    pub(crate) fn bookmark_dock_part_at(&self, x: f32, y: f32) -> Option<BookmarkDockPart> {
        let parts = self.bookmark_dock_parts()?;
        if !self.layout.terminal.contains(x, y) || y < parts.header.y {
            return None;
        }
        if parts.header.contains(x, y) {
            return Some(BookmarkDockPart::Header);
        }
        let row = parts
            .list
            .list
            .contains(x, y)
            .then(|| parts.list.row_at(y, self.bookmark_dock.scroll))
            .flatten()
            .filter(|&i| i < self.bookmark_dock.hits.len());
        Some(row.map_or(BookmarkDockPart::Body, BookmarkDockPart::Row))
    }

    /// 处理在「书签」标签中部位 `part` 上按下鼠标左键：单击选中，双击跳到那一行。
    pub(in crate::app) fn press_bookmark_dock(&mut self, part: BookmarkDockPart, x: f32, y: f32) {
        match part {
            BookmarkDockPart::Row(i) => {
                let double = self.click_count(x, y) == 2;
                self.focus = Focus::BookmarkDock;
                self.bookmark_dock_select(i);
                if double {
                    self.bookmark_dock_accept();
                }
            }
            _ => self.focus = Focus::BookmarkDock,
        }
        self.request_redraw();
    }

    /// 按当前文档重建「书签」标签的列表：换标签、增删书签、编辑让书签行移动时都跟上。
    ///
    /// 没有变化时（文档、内容版本和书签行都相同）什么也不做。
    pub(crate) fn sync_bookmark_dock(&mut self) {
        if !self.bookmark_dock.docked {
            return;
        }
        let origin = self.relative_name();
        let (doc, stamp, items) = match self.editor.active() {
            Some(doc) => {
                let lines: Vec<usize> = if doc.shows_text() && doc.title.is_none() {
                    doc.bookmark_lines().to_vec()
                } else {
                    Vec::new()
                };
                let items: Vec<Place> = (lines.iter())
                    .map(|&line| Place {
                        path: doc.path.clone().unwrap_or_default(),
                        relative: doc.name().into_owned(),
                        line,
                        col: None,
                        protocol_range: None,
                        preview: doc.bookmark_preview(line),
                        marks: Vec::new(),
                    })
                    .collect();
                (Some(doc.id), (doc.revision, lines), items)
            }
            None => (None, (0, Vec::new()), Vec::new()),
        };
        let same = self.bookmark_dock.doc == doc;
        if same && self.bookmark_dock.stamp.as_ref() == Some(&stamp) {
            return;
        }
        {
            let d = &mut self.bookmark_dock;
            d.doc = doc;
            d.stamp = Some(stamp);
            d.places = Some(Places::bookmarks(origin, items));
            d.hits = (0..d.places.as_ref().map_or(0, |p| p.items.len())).collect();
            if !same {
                d.selected = 0;
                d.scroll = 0.0;
            }
            let count = d.hits.len();
            d.selected = d.selected.min(count.saturating_sub(1));
            d.context = None;
        }
        self.clamp_bookmark_dock_scroll();
        self.request_redraw();
    }

    /// 把列表的滚动量收进「全部行都能滚完」的范围。
    fn clamp_bookmark_dock_scroll(&mut self) {
        let Some(parts) = self.bookmark_dock_parts() else {
            return;
        };
        let count = self.bookmark_dock.hits.len();
        let max = (count as f32 * PICKER_ROW - parts.list.list.h).max(0.0);
        self.bookmark_dock.scroll = self.bookmark_dock.scroll.clamp(0.0, max);
    }

    /// 把书签列表放进底部面板：关掉浮窗、打开面板（没开时）、焦点进入列表。
    pub(in crate::app) fn dock_bookmarks(&mut self) {
        self.close_picker();
        self.reveal_terminal_dock(Dock::Primary);
        self.ensure_terminal_panel_group();
        let group = self.terminal.dock_groups(Dock::Primary).next();
        if let Some(group) = group {
            self.focus_terminal_group(group);
        }
        self.bookmark_dock.docked = true;
        self.bookmark_dock.in_panel = true;
        self.search_dialog.in_panel = false;
        if !self.terminal.primary.open {
            self.set_terminal_open(true);
            if self.terminal.height <= 0.0 {
                self.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
            }
        }
        self.sync_bookmark_dock();
        self.focus = Focus::BookmarkDock;
        self.relayout();
        let selected = self.bookmark_dock.selected;
        self.bookmark_dock_select(selected);
        self.request_redraw();
    }

    /// 在底部面板中显示「书签」标签，焦点放进列表（点标签时）。
    pub(in crate::app) fn show_docked_bookmarks(&mut self) {
        self.reveal_terminal_dock(Dock::Primary);
        self.ensure_terminal_panel_group();
        let group = self.terminal.dock_groups(Dock::Primary).next();
        if let Some(group) = group {
            self.focus_terminal_group(group);
        }
        self.bookmark_dock.docked = true;
        self.bookmark_dock.in_panel = true;
        self.search_dialog.in_panel = false;
        self.sync_bookmark_dock();
        self.focus = Focus::BookmarkDock;
        self.request_redraw();
    }

    /// 关闭底部面板的「书签」标签；面板里既没有终端、也没有「搜索」标签时一起收起。
    pub(in crate::app) fn close_docked_bookmarks(&mut self) {
        {
            let d = &mut self.bookmark_dock;
            d.docked = false;
            d.in_panel = false;
            d.places = None;
            d.hits.clear();
            d.doc = None;
            d.stamp = None;
            d.context = None;
        }
        if self.focus == Focus::BookmarkDock {
            self.focus = Focus::Editor;
        }
        if !self.search_dialog.docked && !self.terminal.dock_has_tabs(Dock::Primary) {
            self.set_terminal_open(false);
        }
        self.relayout();
        self.request_redraw();
    }

    /// 选中第 `index` 条并滚动到可见；超出范围时停在两端。
    pub(in crate::app) fn bookmark_dock_select(&mut self, index: usize) {
        let count = self.bookmark_dock.hits.len();
        if count == 0 {
            return;
        }
        let index = index.min(count - 1);
        let Some(parts) = self.bookmark_dock_parts() else {
            return;
        };
        let list = parts.list.list;
        let d = &mut self.bookmark_dock;
        d.selected = index;
        let top = index as f32 * PICKER_ROW;
        if top < d.scroll {
            d.scroll = top;
        } else if top + PICKER_ROW > d.scroll + list.h {
            d.scroll = top + PICKER_ROW - list.h;
        }
        self.request_redraw();
    }

    /// 列表一页的行数。
    pub(in crate::app) fn bookmark_dock_page(&self) -> usize {
        let Some(parts) = self.bookmark_dock_parts() else {
            return 1;
        };
        ((parts.list.list.h / PICKER_ROW).floor() as usize)
            .saturating_sub(1)
            .max(1)
    }

    /// 滚动列表 `dy`（逻辑像素，向下为正）。
    pub(in crate::app) fn scroll_bookmark_dock(&mut self, dy: f32) {
        let Some(parts) = self.bookmark_dock_parts() else {
            return;
        };
        let max = (self.bookmark_dock.hits.len() as f32 * PICKER_ROW - parts.list.list.h).max(0.0);
        self.bookmark_dock.scroll = (self.bookmark_dock.scroll + dy).clamp(0.0, max);
        self.request_redraw();
    }

    /// 返回选中的书签周围的几行（选中的行号、首行的行号、各行文字、首行行首的高亮状态），按需
    /// 从文档或磁盘读取并缓存；与「在文件中查找」的预览共用这一份读取（见 [`super::context`]）。
    pub(crate) fn bookmark_dock_context(
        &mut self,
    ) -> Option<(usize, usize, Vec<String>, LineState)> {
        let (path, line) = {
            let d = &self.bookmark_dock;
            let place = d.places.as_ref()?.items.get(*d.hits.get(d.selected)?)?;
            (place.path.clone(), place.line)
        };
        let count = self.bookmark_dock_preview_lines();
        if let Some(cached) = self
            .bookmark_dock
            .context
            .as_ref()
            .and_then(|c| c.cached(&path, line, count))
        {
            return Some(cached);
        }
        let (first, lines, state) =
            super::context::read(&mut self.editor.documents, &path, line, count);
        self.bookmark_dock.context = Some(super::context::Context {
            at: (path, line),
            taken: count,
            first,
            lines: lines.clone(),
            state,
        });
        (!lines.is_empty()).then_some((line, first, lines, state))
    }

    /// 「书签」标签右侧的预览放得下的行数。
    pub(crate) fn bookmark_dock_preview_lines(&self) -> usize {
        let h = self
            .bookmark_dock_parts()
            .map_or(0.0, |parts| parts.preview.h)
            - 2.0 * super::search_dialog::PREVIEW_PAD;
        // 最后一行可能只露出一部分，也要取来（见 `draw_context`）。
        (h / self.fonts.line_height).ceil().max(1.0) as usize
    }

    /// 跳到选中的书签所在行；面板留着、焦点留在列表里（与浮窗回车的区别）。
    pub(in crate::app) fn bookmark_dock_accept(&mut self) {
        let line = self
            .bookmark_dock
            .hits
            .get(self.bookmark_dock.selected)
            .and_then(|&i| self.bookmark_dock.places.as_ref()?.items.get(i))
            .map(|place| place.line);
        let Some(line) = line else {
            return;
        };
        if self.editor.active().is_none() {
            return;
        }
        self.focus = Focus::BookmarkDock;
        self.when_loaded(move |app| app.go_to(line, 0, 0));
        self.request_redraw();
    }

    /// 位置浮窗里列出的正是书签：`⌘↩` 把这份列表放到面板里。
    pub(crate) fn bookmarks_listed(&self) -> bool {
        self.overlays.picker.open
            && self
                .overlays
                .picker
                .places
                .as_ref()
                .is_some_and(|places| places.kind == PlacesKind::Bookmarks)
    }

    /// 返回书签浮窗底栏右端「在底部显示」按钮的位置；不是书签浮窗时返回 `None`。
    pub(crate) fn places_dock_button(&self) -> Option<Rect> {
        if !self.bookmarks_listed() {
            return None;
        }
        let parts = crate::app::workspace::picker::picker_parts(self, self.layout.picker);
        dock_button(parts.footer)
    }
}

/// 浮窗底栏 `footer` 右端的「在底部显示」按钮：贴着右边留 12，与底栏同高居中。
///
/// 绘制时按这一份几何画、命中时按同一份几何判断（见 [`App::places_dock_button`]）。
pub(crate) fn dock_button(footer: Rect) -> Option<Rect> {
    if footer.h <= 0.0 {
        return None;
    }
    let side = crate::theme::BUTTON_SMALL;
    let y = footer.y + (footer.h - side) / 2.0;
    Some(Rect::new(footer.right() - 12.0 - side, y, side, side))
}
