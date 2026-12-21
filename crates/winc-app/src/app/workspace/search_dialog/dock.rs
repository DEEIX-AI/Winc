//! 辅助栏的搜索结果标签、固定的书签和位置列表，以及结果的复制与导出。

use super::*;
use crate::app::workspace::global::ExportLines;

impl App {
    /// 返回正在显示的结果列表的区域、滚动量和全部行的高度，供滚动条使用；对话框和辅助栏的
    /// 「搜索」标签都没有显示时返回 `None`。
    pub(crate) fn search_results_extent(&self) -> Option<(Rect, f32, f32)> {
        if !self.search_dialog.open && !self.docked_search_shown() {
            return None;
        }
        let list = self.shown_list().list;
        let d = &self.search_dialog;
        // 记录模式下列的是三层行，行数按摊平后的 `dock_rows` 算。
        let rows = if self.search_records_list() {
            d.dock_rows.len()
        } else {
            d.hits.len()
        };
        Some((list, d.scroll, rows as f32 * PICKER_ROW))
    }

    /// 右键菜单 `index` 指向的那处匹配：记录模式下是 `dock_rows` 的下标（记录行、文件行取该层
    /// 的第一处匹配），否则是平铺列表的下标。
    pub(crate) fn dock_place_at(&self, index: usize) -> Option<&Place> {
        if self.search_records_list() {
            let row = *self.search_dialog.dock_rows.get(index)?;
            self.search_dialog.row_first_place(row)
        } else {
            self.search_dialog.places.as_ref()?.items.get(index)
        }
    }

    /// 当前选中的那处匹配：记录模式下是光标所在的匹配行（记录行、文件行取该层的第一处匹配，
    /// 光标停在上面时「复制」照常有内容），否则是平铺列表里选中的那条。
    pub(crate) fn current_dock_place(&self) -> Option<&Place> {
        if self.search_records_list() {
            let row = *self
                .search_dialog
                .dock_rows
                .get(self.search_dialog.dock_cursor)?;
            self.search_dialog.row_first_place(row)
        } else {
            self.search_dialog
                .places
                .as_ref()?
                .items
                .get(self.search_dialog.selected)
        }
    }

    /// 正在显示的结果列表：对话框打开时是对话框中的，否则是辅助栏中的。
    pub(super) fn shown_list(&self) -> PickerParts {
        match self.docked_parts() {
            Some(dock) if !self.search_dialog.open => dock.list,
            _ => self.search_dialog_parts().list,
        }
    }

    /// 把结果放进面板的「搜索」标签并关闭对话框（`⌘↩`，Windows、Linux 上为 `Ctrl+↩`）。
    pub(in crate::app) fn dock_search_results(&mut self) {
        self.close_search_dialog();
        self.search_dialog.docked = true;
        self.reveal_result_tab();
    }

    /// 打开辅助标签所在的面板，显示列出的结果标签，焦点放进结果列表。
    fn reveal_result_tab(&mut self) {
        let dock = self.aux_tab_dock(crate::app::AuxTab::Result(self.search_dialog.pinned));
        self.yield_aux_panel(dock);
        self.reveal_aux_panel(dock);
        self.search_dialog.in_panel = true;
        // 标签刚变可见：流式期间被可见性守卫跳过的同步在这里补上（HIGH-1(b)），接下来的
        // 滚动对齐、选中与预览都按全量结果走。
        self.catch_up_search_results();
        self.set_focus(Focus::SearchDock);
        self.relayout();
        let selected = self.search_dialog.selected;
        self.search_dialog_select(selected);
        self.request_redraw();
    }

    /// 打开或聚焦辅助栏中的「搜索」标签（`FocusSearchResults`，N++ 的 `F7`）：对话框开着时先关掉，
    /// 结果标签换成正在显示的「搜索」标签，焦点放进结果列表。还没有这个标签（一次查找都没停靠过）
    /// 时什么都不做，与 N++ 首次 Find All 之前禁用 F7 一致。红线：这是本批新增的动作，记录开关
    /// 关着时同样什么都不做。
    pub(in crate::app) fn focus_search_results(&mut self) {
        if self.config.search_records != Some(true) {
            return;
        }
        if !self.search_dialog.docked && self.search_dialog.pinned.is_none() {
            return;
        }
        if self.search_dialog.open {
            self.close_search_dialog();
        }
        self.show_result_tab(None);
    }

    /// 把位置浮窗列出的书签、用法或定义放进面板，关闭浮窗（浮窗中 `⌘↩`，Windows、Linux 上为
    /// `Ctrl+↩`，或标题行的「在面板中显示」）。每种条目一个标签，已有同种的标签时换掉其中的条目。
    ///
    /// 列出的是浮窗中的全部条目，不受筛选文字影响；之后的修改不再反映到列表中（书签除外），与
    /// 查找结果相同。
    pub(in crate::app) fn pin_places(&mut self) {
        let Some(places) = self.overlays.picker.places.clone() else {
            return;
        };
        let kind = places.kind;
        // 浮窗中的书签按打开浮窗时的当前文档排列。
        let bookmarks = (kind == PlacesKind::Bookmarks).then(|| PinnedBookmarks {
            first: self.overlays.picker.doc,
            digest: Some(self.bookmarks_digest()),
        });
        self.close_picker();
        let list = Listed {
            // 用法和定义标出名字；书签没有标记，预览中只铺选中行的底色。
            lens: (places.items.iter())
                .map(|place| place.marks.first().map_or(0, |mark| mark.len()))
                .collect(),
            hits: (0..places.items.len()).collect(),
            places: Some(places),
            bookmarks,
            ..Listed::default()
        };
        self.list_results();
        let pins = &mut self.search_dialog.pins;
        match pins.iter_mut().find(|(k, _)| *k == kind) {
            Some(pin) => pin.1 = list,
            None => pins.push((kind, list)),
        }
        self.list_pinned(kind);
        self.reveal_result_tab();
    }

    /// 辅助栏列出的是书签时，工作区中的书签增删、有书签的文档修改，或文件打开、关闭之后重新
    /// 列出：行号随修改移动，选中项超出范围时停在最后一条。没有变化时不做任何事，每次唤醒时
    /// 调用。
    pub(super) fn refresh_pinned_bookmarks(&mut self) {
        let Some(pinned) = self.search_dialog.pinned_bookmarks else {
            return;
        };
        let digest = self.bookmarks_digest();
        if pinned.digest == Some(digest) {
            return;
        }
        let items = self.bookmark_places(pinned.first);
        let now = PinnedBookmarks {
            digest: Some(digest),
            ..pinned
        };
        let d = &mut self.search_dialog;
        d.lens = vec![0; items.len()];
        d.hits = (0..items.len()).collect();
        d.selected = d.selected.min(items.len().saturating_sub(1));
        // 预览按（路径，行号）缓存：书签的行号不变而文字改了时同样要重新取。
        d.context = None;
        if let Some(places) = &mut d.places {
            places.set_items(items);
        }
        d.pinned_bookmarks = Some(now);
        self.request_redraw();
    }

    /// 列出查找结果：列出的是放进面板的条目时换下来存回它的标签。面板显示着该标签而没有「搜索」
    /// 标签时改为显示终端。
    pub(super) fn list_results(&mut self) {
        let d = &mut self.search_dialog;
        let Some(kind) = d.pinned.take() else {
            return;
        };
        if let Some(at) = d.pins.iter().position(|(k, _)| *k == kind) {
            let mut list = std::mem::take(&mut d.pins[at].1);
            d.swap_list(&mut list);
            d.pins[at].1 = list;
        }
        if !d.docked {
            d.in_panel = false;
        }
        d.version = None;
        self.sync_search_dialog(false);
    }

    /// 列出放进面板的 `kind` 条目，查找结果换下来存着。
    pub(super) fn list_pinned(&mut self, kind: PlacesKind) {
        if self.search_dialog.pinned == Some(kind) {
            return;
        }
        self.list_results();
        let d = &mut self.search_dialog;
        let Some(at) = d.pins.iter().position(|(k, _)| *k == kind) else {
            return;
        };
        let mut list = std::mem::take(&mut d.pins[at].1);
        d.swap_list(&mut list);
        d.pins[at].1 = list;
        d.pinned = Some(kind);
        self.refresh_pinned_bookmarks();
    }

    /// 面板里的结果标签，按标签栏上的顺序：「搜索」标签在前，其余按放进来的先后。
    pub(crate) fn result_tabs(&self) -> Vec<ResultTab> {
        let d = &self.search_dialog;
        let pins = d.pins.iter().map(|(kind, _)| Some(*kind));
        d.docked.then_some(None).into_iter().chain(pins).collect()
    }

    /// 在面板中显示结果标签 `tab`，焦点放进结果列表。显示放进来的条目时关闭对话框：对话框只列出
    /// 查找结果。
    pub(in crate::app) fn show_result_tab(&mut self, tab: ResultTab) {
        match tab {
            None => self.list_results(),
            Some(kind) => {
                if self.search_dialog.open {
                    self.close_search_dialog();
                }
                self.list_pinned(kind);
            }
        }
        self.reveal_result_tab();
    }

    /// 关闭结果标签 `tab`。关闭的是正在显示的标签时改为显示余下的最后一个辅助标签；没有了时
    /// 显示终端，面板里也没有终端时一起收起（见 [`App::after_aux_tab_closed`]）。
    pub(in crate::app) fn close_result_tab(&mut self, tab: ResultTab) {
        let shown = self.docked_search_shown() && self.search_dialog.pinned == tab;
        match tab {
            None => self.search_dialog.docked = false,
            Some(kind) => {
                if self.search_dialog.pinned == Some(kind) {
                    self.list_results();
                }
                self.search_dialog.pins.retain(|(k, _)| *k != kind);
            }
        }
        let dock = self.aux_tab_dock(crate::app::AuxTab::Result(tab));
        if shown {
            self.search_dialog.in_panel = false;
        }
        if shown && !self.search_dialog.open {
            return self.after_aux_tab_closed(dock);
        }
        if shown || !self.has_aux_tabs_in(dock) {
            if self.focus_in_docked_search() {
                self.set_focus(Focus::Editor);
            }
            if !self.terminal.dock_has_tabs(dock) && !self.has_aux_tabs_in(dock) {
                self.set_dock_open(dock, false);
            }
        }
        self.relayout();
        self.request_redraw();
    }

    /// 辅助标签所在的面板正在显示结果标签。
    pub(crate) fn docked_search_shown(&self) -> bool {
        let d = &self.search_dialog;
        let dock = self.aux_tab_dock(crate::app::AuxTab::Result(d.pinned));
        (d.docked || d.pinned.is_some()) && d.in_panel && self.terminal.dock_visible(dock)
    }

    /// 显示结果标签的面板的卡片。
    pub(crate) fn results_card(&self) -> Rect {
        let tab = crate::app::AuxTab::Result(self.search_dialog.pinned);
        self.terminal_dock_card(self.aux_tab_dock(tab))
    }

    /// 返回面板中结果标签各部件的位置；没有显示时返回 `None`。
    pub(crate) fn docked_parts(&self) -> Option<DockParts> {
        if !self.docked_search_shown() {
            return None;
        }
        let card = self.results_card();
        let top = card.y + crate::app::terminal::header_height(card);
        let body = Rect::new(card.x, top, card.w, (card.bottom() - top).max(0.0));
        use crate::app::{PICKER_PAD, PICKER_TEXT_X};
        use winc_theme::{BAR_HEIGHT, BUTTON_GAP, BUTTON_SMALL};
        let summary = Rect::new(body.x, body.y, body.w, BAR_HEIGHT);
        let side = BUTTON_SMALL;
        let square = |right: f32| {
            let y = summary.y + (summary.h - side) / 2.0;
            Rect::new(right - side, y, side, side)
        };
        let open_in_editor = square(summary.right() - 12.0);
        let copy_all = square(open_in_editor.x - BUTTON_GAP);
        let actions_divider = Rect::new(
            copy_all.x - 6.0,
            summary.y + (summary.h - 14.0) / 2.0,
            1.0,
            14.0,
        );
        let regex = square(actions_divider.x - 6.0);
        let word = square(regex.x - BUTTON_GAP);
        let case = square(word.x - BUTTON_GAP);
        // 「停止」夹在查询（和它的统计文字）与搜索选项之间；只有记录开关打开时才占位（红线：关
        // 开关时查询框仍一直排到搜索选项），占了位之后位置一直留着：搜索开始、结束时整行不跳动。
        let records = self.search_records_on();
        let stop = if records {
            square(case.x - BUTTON_GAP)
        } else {
            Rect::default()
        };
        let x = body.x + PICKER_TEXT_X;
        let query_right = if records { stop.x } else { case.x };
        let query = Rect::new(x, summary.y, (query_right - 12.0 - x).max(0.0), summary.h);
        let split = (body.x + body.w * 0.55).round();
        // 列表放整数行，第一行与预览的第一行齐平。
        let top = summary.bottom();
        let room = (body.bottom() - top - 2.0 * PICKER_PAD).max(0.0);
        let rows = (room / PICKER_ROW).floor().max(1.0);
        let list = PickerParts {
            bar: summary,
            actions: Rect::new(body.x, top, 0.0, 0.0),
            list: Rect::new(body.x, top + PICKER_PAD, split - body.x, rows * PICKER_ROW),
            footer: Rect::new(body.x, body.bottom(), 0.0, 0.0),
        };
        let preview = Rect::new(
            split,
            top,
            body.right() - split,
            (body.bottom() - top).max(0.0),
        );
        Some(DockParts {
            summary,
            query,
            options: [case, word, regex],
            stop,
            actions_divider,
            copy_all,
            open_in_editor,
            list,
            preview,
        })
    }

    /// 返回辅助栏的「搜索」标签中 (`x`, `y`) 处的部位；没有显示或不在其中时返回 `None`。列出的是
    /// 位置浮窗放进来的条目时，顶部一行只是标题，没有查询框和搜索选项。
    pub(crate) fn docked_part_at(&self, x: f32, y: f32) -> Option<DialogPart> {
        let dock = self.docked_parts()?;
        let card = self.results_card();
        if !card.contains(x, y) || y < dock.summary.y {
            return None;
        }
        if dock.open_in_editor.contains(x, y) {
            return Some(DialogPart::OpenInEditor);
        }
        if dock.copy_all.contains(x, y) {
            return Some(DialogPart::CopyAll);
        }
        // 「停止」只在记录开关打开、且搜索进行中时才点得到（红线：关开关时这块留白仍是查询框的
        // 一部分）。
        if self.search_records_on() && self.search_dialog.searching() && dock.stop.contains(x, y) {
            return Some(DialogPart::StopSearch);
        }
        let searching = self.search_dialog.pinned.is_none();
        if let Some(i) = (dock.options.iter().position(|r| r.contains(x, y))).filter(|_| searching)
        {
            return Some(DialogPart::Option(i));
        }
        if dock.summary.contains(x, y) {
            return Some(if searching {
                DialogPart::Query
            } else {
                DialogPart::Body
            });
        }
        // 记录模式下一行是 `dock_rows` 的一条，其余仍是平铺列表里的一条。
        let rows = if self.search_records_list() {
            self.search_dialog.dock_rows.len()
        } else {
            self.search_dialog.hits.len()
        };
        let row = (dock.list.list.contains(x, y))
            .then(|| dock.list.row_at(y, self.search_dialog.scroll))
            .flatten()
            .filter(|&i| i < rows);
        Some(row.map_or(DialogPart::Body, DialogPart::Row))
    }

    /// 处理在辅助栏的「搜索」标签中部位 `part` 上按下鼠标左键：查询框放进焦点，开关切换，单击
    /// 一行选中，双击打开；记录模式下按行的种类分派（见 [`App::press_dock_record_row`]）。
    pub(in crate::app) fn press_docked_search(&mut self, part: DialogPart, x: f32, y: f32) {
        self.refresh_dock_rows();
        match part {
            DialogPart::Query => {
                // 对话框与查询框共用同一段文字，先关掉对话框，点击按这里的框定位。
                if self.search_dialog.open {
                    self.close_search_dialog();
                }
                self.set_focus(Focus::SearchDialog);
                self.click_field(x, y);
                return self.request_redraw();
            }
            DialogPart::Option(i) => {
                let buttons = [PanelButton::Case, PanelButton::Word, PanelButton::Regex];
                self.toggle_search_dialog_option(buttons[i]);
                return;
            }
            DialogPart::CopyAll => {
                self.copy_all_docked_results();
                return;
            }
            DialogPart::StopSearch => {
                self.stop_search_dialog();
                return;
            }
            DialogPart::OpenInEditor => {
                self.open_docked_results_in_editor();
                return;
            }
            DialogPart::Row(i) => {
                self.set_focus(Focus::SearchDock);
                let double = self.click_count(x, y) == 2;
                if self.search_records_list() {
                    return self.press_dock_record_row(i, double);
                }
                self.search_dialog_select(i);
                if double {
                    self.search_dialog_accept();
                }
            }
            _ => self.set_focus(Focus::SearchDock),
        }
        self.request_redraw();
    }

    /// 辅助栏结果标签中是否有可复制/可导出的结果。
    pub(crate) fn docked_has_results(&self) -> bool {
        let d = &self.search_dialog;
        if d.stale {
            return false;
        }
        // 记录模式下冻结的记录也算结果：活动记录搜空了也还能导出它们。全是 0 命中的空记录时没有
        // 什么可复制、可导出的，按钮保持灰着。
        if self.search_records_list() {
            return !d.hits.is_empty() || (d.frozen.iter()).any(|record| record.matches > 0);
        }
        !d.hits.is_empty()
    }

    /// 复制辅助栏结果列表中当前选中项所在行的完整文字。
    pub(in crate::app) fn copy_docked_search_line(&mut self) {
        // 冻结记录里的行（含它的记录行、文件行）不受活动记录淡显的影响。
        let frozen = self.search_records_list()
            && (self
                .search_dialog
                .dock_rows
                .get(self.search_dialog.dock_cursor))
            .is_some_and(|row| row.record() > 0);
        if self.search_dialog.stale && !frozen {
            return;
        }
        let Some(place) = self.current_dock_place().cloned() else {
            return;
        };
        let text = self
            .place_line_text(&place)
            .unwrap_or_else(|| place.preview.clone());
        self.copy_search_text(text);
    }

    /// 复制辅助栏结果列表中的全部匹配行（同一行多处匹配仅输出一次）。
    pub(in crate::app) fn copy_all_docked_results(&mut self) {
        // 导出不按行号取，先把节流窗口里攒着的批次换上（HIGH-1(a)）：下面按路径读的每一行都
        // 是当前结果里的。这里不消费行下标，换完快照不会让这次点击落到别的行上。
        self.flush_search_sync();
        if !self.docked_has_results() {
            return;
        }
        let text = if self.search_dialog.pinned.is_none() {
            if self.search_records_list() {
                self.collect_records_lines()
            } else {
                self.collect_engine_lines(&self.search_dialog.engine)
            }
        } else {
            match self.search_dialog.places.as_ref() {
                Some(places) => {
                    // 钉住的面板列表不属 HIGH-2 的记录分支（红线 3）：仍走逐处取行的原路径，
                    // 导出文本与改动前逐字节相同。
                    self.collect_place_lines(None, &places.items)
                }
                None => String::new(),
            }
        };
        self.copy_search_text(text);
    }

    /// 将辅助栏结果列表整理后打开到新的可编辑未命名标签页，便于复制、筛选或保存。
    pub(in crate::app) fn open_docked_results_in_editor(&mut self) {
        // 同 `copy_all_docked_results`：先换上最新快照再导出（HIGH-1(a)）。
        self.flush_search_sync();
        if !self.docked_has_results() {
            return;
        }
        if self.search_dialog.pinned.is_none() {
            let query = self.search_dialog.query.text().to_owned();
            if self.search_records_list() {
                // 记录模式：每条记录一节，按显示顺序（活动在前、冻结在后）拼成一份文档。
                let (text, targets) = self.format_records_results();
                self.open_formatted_search_results(&query, &text, targets);
                return;
            }
            let (text, targets) = self.format_engine_results(&self.search_dialog.engine, &query);
            self.open_formatted_search_results(&query, &text, targets);
            return;
        }
        let Some(places) = self.search_dialog.places.as_ref() else {
            return;
        };
        let title = places.name.clone();
        // 同 `copy_all_docked_results`：钉住的面板列表走逐处取行的原路径（红线 3）。
        let (text, targets) = self.format_docked_places_results(None, &places.name, &places.items);
        self.open_formatted_search_results(&title, &text, targets);
    }

    /// 执行辅助栏结果列表的右键菜单命令。
    pub(in crate::app) fn run_docked_search_command(
        &mut self,
        command: crate::app::input::context_menu::MenuCommand,
        index: usize,
    ) {
        use crate::app::input::context_menu::MenuCommand;
        let path = self.dock_place_at(index).map(|place| place.path.clone());
        // 记录三项只在记录列表显示中才可执行（对话框开着时停靠的是平铺列表，右键菜单里也不列出
        // 它们，见 `docked_search_menu`）。
        let records = self.search_records_list();
        if records {
            self.set_dock_cursor(index);
        } else {
            self.search_dialog_select(index);
        }
        match command {
            MenuCommand::OpenFiles => {
                if records {
                    self.accept_dock_row();
                } else {
                    self.search_dialog_accept();
                }
            }
            MenuCommand::Copy => self.copy_docked_search_line(),
            MenuCommand::CopyAllSearchResults => self.copy_all_docked_results(),
            MenuCommand::CopyPath | MenuCommand::CopyRelativePath => {
                if let Some(path) = path.filter(|p| !p.as_os_str().is_empty()) {
                    self.copy_path(&path, command == MenuCommand::CopyRelativePath);
                }
            }
            MenuCommand::CopyFileName => {
                if let Some(path) = path.filter(|p| !p.as_os_str().is_empty()) {
                    self.copy_file_names(&[path]);
                }
            }
            MenuCommand::RevealInTree => {
                if let Some(path) = path.filter(|p| !p.as_os_str().is_empty()) {
                    self.show_files();
                    self.reveal_path(&path);
                }
            }
            MenuCommand::OpenSearchInEditor => self.open_docked_results_in_editor(),
            // 记录模式专属：嵌套的「在这些结果中查找」、全部折叠/展开，以及只清冻结记录的
            // 「清除全部记录」（活动结果不动）。
            MenuCommand::FoldSearchRecords(fold) if records => self.fold_all_records(fold),
            MenuCommand::ClearSearchRecords if records => self.clear_search_records(),
            MenuCommand::FindInSearchResults if records => self.find_in_search_results(),
            _ => {}
        }
    }

    fn place_line_text(&self, place: &Place) -> Option<String> {
        if place.path.as_os_str().is_empty() {
            let id = self.search_dialog.pinned_bookmarks.and_then(|p| p.first)?;
            let doc = self.editor.document(id)?;
            let rope = doc.text().rope()?;
            return (place.line < rope.len_lines())
                .then(|| winc_core::text::line_slice(rope, place.line).to_string());
        }
        self.line_text(&place.path, place.line)
    }

    /// 记录模式下全部记录的匹配行（同一行多处匹配在每条记录内仅输出一次）：活动记录在前（当前
    /// 这一次搜索列出的 `places`，删除一处后导出跟着减），冻结记录按显示顺序跟在后面，记录之间
    /// 不合并——它们本就是不同的查询。
    ///
    /// 活动记录走与平铺「复制全部匹配行」同一条 engine 预算路径（每文件一次读、8MB/32MB 预算、
    /// 远端回退预览）；冻结记录按路径缓存，同一次操作里每个文件最多读一次盘（HIGH-2）。
    fn collect_records_lines(&self) -> String {
        let d = &self.search_dialog;
        let mut out = self.collect_engine_lines(&d.engine);
        let mut lines = ExportLines::default();
        for record in &d.frozen {
            let part = self.collect_place_lines(Some(&mut lines), record.places());
            if part.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&part);
        }
        out
    }

    /// 记录模式下把列表里的全部记录（活动记录在前，冻结记录按显示顺序在后）按文件与行号整理成
    /// 一份文档，每条记录一节，标题是它的查询；返回文本与每行对应的位置。
    ///
    /// 各节共用一份按路径的行缓存（HIGH-2）：同一次导出里每个文件最多读一次盘，读之前过
    /// 8MB/32MB 预算，远端与超预算的回退到 `place.preview`。
    fn format_records_results(
        &self,
    ) -> (
        String,
        Vec<Option<crate::app::workspace::global::SearchEditorTarget>>,
    ) {
        let d = &self.search_dialog;
        let active = (d.places.as_ref()).map_or(&[][..], |places| places.items.as_slice());
        let sections = std::iter::once((d.query.text(), active))
            .chain((d.frozen.iter()).map(|record| (record.query.as_str(), record.places())));
        let mut lines = ExportLines::default();
        let mut out = String::new();
        let mut targets: Vec<Option<crate::app::workspace::global::SearchEditorTarget>> =
            Vec::new();
        for (name, items) in sections {
            if items.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push('\n');
                targets.push(None);
            }
            let (text, part) = self.format_docked_places_results(Some(&mut lines), name, items);
            out.push_str(&text);
            targets.extend(part);
        }
        (out, targets)
    }

    /// 收集 `places` 中全部匹配行的原文（同一行多处匹配仅输出一次），按换行拼接。
    ///
    /// `lines` 是这次操作的按路径行缓存（见 [`ExportLines`]）：记录分支传它，同一次复制/导出里
    /// 每个文件最多读一次盘、过预算与远端保护（HIGH-2）；钉住的面板列表不属记录分支（红线 3），
    /// 传 `None` 走 [`Self::place_line_text`] 的原路径，导出文本与改造前逐字节相同。
    fn collect_place_lines(&self, mut lines: Option<&mut ExportLines>, places: &[Place]) -> String {
        let mut out = String::new();
        let mut last: Option<(&std::path::Path, usize)> = None;
        for place in places {
            if last == Some((place.path.as_path(), place.line)) {
                continue;
            }
            last = Some((place.path.as_path(), place.line));
            let full = match lines.as_mut() {
                Some(lines) => self.cached_place_line(lines, place),
                None => self.place_line_text(place),
            };
            let text = full.unwrap_or_else(|| place.preview.clone());
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&text);
        }
        out
    }

    /// 取 `place` 那一行的原文：与 [`Self::place_line_text`] 同样的取行规则（打开着的文档优先、
    /// 否则读盘），但同一次复制/导出里按路径缓存，且过预算、远端回退预览（HIGH-2）。
    fn cached_place_line(&self, lines: &mut ExportLines, place: &Place) -> Option<String> {
        if place.path.as_os_str().is_empty() {
            return self.place_line_text(place);
        }
        self.cached_line_text(lines, &place.path, place.line)
    }

    fn format_docked_places_results(
        &self,
        mut lines: Option<&mut ExportLines>,
        name: &str,
        items: &[Place],
    ) -> (
        String,
        Vec<Option<crate::app::workspace::global::SearchEditorTarget>>,
    ) {
        use crate::app::workspace::global::SearchEditorTarget;
        use std::fmt::Write;
        let mut out = String::new();
        let mut targets = Vec::new();
        let _ = writeln!(out, "# {} ({})", name, items.len());
        targets.push(None);
        let mut last_path: Option<&std::path::Path> = None;
        let mut last_line: Option<(&std::path::Path, usize)> = None;
        let untitled = self
            .search_dialog
            .pinned_bookmarks
            .and_then(|p| p.first)
            .map(winc_editor::untitled_key);
        for place in items {
            if last_line == Some((place.path.as_path(), place.line)) {
                continue;
            }
            last_line = Some((place.path.as_path(), place.line));
            let target_path = if place.path.as_os_str().is_empty() {
                untitled.clone()
            } else {
                Some(place.path.clone())
            };
            if last_path != Some(place.path.as_path()) {
                let label = if place.relative.is_empty() {
                    place.path.to_string_lossy()
                } else {
                    std::borrow::Cow::Borrowed(place.relative.as_str())
                };
                out.push('\n');
                targets.push(None);
                let _ = writeln!(out, "{label}:");
                targets.push(target_path.as_ref().map(|path| SearchEditorTarget {
                    path: path.clone(),
                    line: None,
                    text_col: None,
                }));
                last_path = Some(place.path.as_path());
            }
            let full = match lines.as_mut() {
                Some(lines) => self.cached_place_line(lines, place),
                None => self.place_line_text(place),
            };
            let text = full.as_deref().unwrap_or(&place.preview);
            let prefix = format!("  {:>4}: ", place.line + 1);
            let _ = writeln!(out, "{prefix}{text}");
            targets.push(target_path.map(|path| SearchEditorTarget {
                path,
                line: Some(place.line),
                text_col: full.is_some().then_some(prefix.len()),
            }));
        }
        (out, targets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 记录分支导出的回退（HIGH-2）：超过单文件上限的文件一个字节都不读，导出里落回
    /// `place.preview`；正常文件仍取整行原文。钉住的面板列表走 `None` 的原路径，读不出来的文件
    /// 同样回退预览（红线 3：它的取行规则与改造前逐字节相同）。
    #[test]
    fn collect_place_lines_falls_back_to_preview_when_a_file_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let normal = dir.path().join("normal.log");
        std::fs::write(&normal, "full line here\n").unwrap();
        // 稀疏文件撑到 8MB+1：超单文件上限，读之前就被预算挡下（不落盘也不读盘）。
        let big = dir.path().join("big.log");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(8 * 1024 * 1024 + 1).unwrap();

        let place = |path: PathBuf, preview: &str| Place {
            path,
            relative: String::new(),
            line: 0,
            col: Some(0),
            protocol_range: None,
            preview: preview.to_owned(),
            marks: Vec::new(),
        };
        let app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );

        // 记录分支（带缓存与预算）：超上限的回退预览，正常的取原文。
        let mut lines = ExportLines::default();
        let places = vec![
            place(big.clone(), "truncated preview"),
            place(normal.clone(), "stale preview"),
        ];
        assert_eq!(
            app.collect_place_lines(Some(&mut lines), &places),
            "truncated preview\nfull line here"
        );

        // 钉住分支（原路径）：读不出来的文件同样回退预览。
        let gone = place(dir.path().join("missing.log"), "gone preview");
        assert_eq!(
            app.collect_place_lines(None, std::slice::from_ref(&gone)),
            "gone preview"
        );
    }
}
