//! 按下鼠标：先按焦点和浮层分，再落到各区域；连击的判断。

use super::super::touch;
use super::*;
use crate::app::git::panel::PanelHit;

impl App {
    /// 处理鼠标按键 `button` 在当前鼠标位置按下。
    pub(in crate::app) fn on_mouse_down(&mut self, button: MouseButton) {
        self.scroll.keyed = false;
        // 选择面板的动画期间高度还在变，而点击按最终的布局：先取消动画，使显示直接到位。
        if self.overlays.picker.fold.take().is_some() {
            self.relayout();
        }
        let (x, y) = self.pointer.mouse;
        // 折叠动画期间绘制的是展开状态，而点击按的是折叠后的布局：先取消动画，使显示直接到位。
        self.motion.fold_motion = None;
        // 跳转过渡期间绘制的是插值位置，而命中测试按滚动位置换算：过渡停在屏幕上显示的位置。
        self.settle_glides();
        self.scroll.fling = None;
        self.dismiss_hint();

        // 窗口内的提示框、菜单打开时，这次按下只交给它们：点在菜单外面即关掉菜单。
        if (button == MouseButton::Left && self.alert_mouse_down())
            || self.overlays.alert.is_some()
            || self.popup_mouse_down(button)
            || self.tab_switch_mouse_down()
        {
            return;
        }

        // 「未提交的更改」中点在某一段的差异上：交给那一段，按差异标签处理。
        if self.combined_takes_pointer(x, y) && self.combined_mouse_down(button) {
            return;
        }
        if button == MouseButton::Left
            && !self.covered_by_overlay(x, y)
            && !self.overlays.picker.open
            && self.preview.markdown.diagram.is_none()
            && self.agent_click(x, y)
        {
            return;
        }

        // 点在前台以外的窗格里：先把它换到前台，这次按下按它的位置处理。
        if let Some(pane) = self.background_pane_at(x, y)
            && self.pane_divider_at(x, y).is_none()
        {
            self.focus_pane(pane);
        }
        // 点在终端不在用的一栏上：先改用那一栏；按在分栏的分隔线上是调整大小，不换。
        self.focus_terminal_group_at(x, y);
        // 点在终端标签里不在前台的终端上：同样先换到前台。按在分隔线上是调整大小，不换。
        if self.terminal_split_at(x, y).is_none() {
            self.focus_terminal_pane_at(x, y);
        }
        let l = self.layout;

        // 鼠标侧面的两个键：后退、前进。
        if matches!(button, MouseButton::Back | MouseButton::Forward) {
            if !self.settings.open && self.overlays.form_dialog.is_none() {
                self.navigate_history(button == MouseButton::Forward);
            }
            return;
        }

        // 点在标签上改名字的输入框以外：名字照输入的算。
        if self.terminal.rename.is_some() && self.field_at(x, y) != Some(Focus::TerminalRename) {
            self.finish_terminal_rename(true);
        }

        // 终端网格上的中键、右键：程序要了鼠标时上报给它（左键在下面按部件分发时处理）。网格被
        // 底部面板的「搜索」标签、在文件中查找的对话框等部件遮挡时不上报。
        if matches!(button, MouseButton::Middle | MouseButton::Right)
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
            && self.terminal_view().contains(x, y)
            && !self
                .terminal_find_bar()
                .is_some_and(|bar| bar.contains(x, y))
            && !self.blocks_context_menu(x, y)
            && self
                .terminal
                .tab()
                .is_some_and(|t| winc_pty::input::wants_mouse(t.modes))
            && !self.pointer.modifiers.shift_key()
        {
            self.terminal_mouse_down(x, y, button);
            return;
        }

        // 中键在编辑区的文字上拖动时进行列选择，效果等同于 `⇧⌥` 拖动。
        if button == MouseButton::Middle
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
            && !self.overlays.picker.open
            && l.text.contains(x, y)
            && self.active_shows_text()
            && self.editor.active().is_some_and(|d| d.diff.is_none())
        {
            self.start_column_drag(x, y);
            return;
        }
        // 差异里可编辑一侧的文字上同样框出一列。
        if button == MouseButton::Middle
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
            && !self.overlays.picker.open
            && self.over_diff_editable(x, y)
        {
            self.start_diff_columns(x, y);
            return;
        }

        // 中键点终端的标签：关闭它，与编辑区的标签相同。
        if button == MouseButton::Middle
            && let Some(&(_, hit)) =
                (self.hits.terminal.iter()).find(|(rect, _)| rect.contains(x, y))
        {
            use crate::app::terminal::HeaderHit;
            match hit {
                HeaderHit::Tab(index) | HeaderHit::Close(index) => {
                    self.close_terminal_tab(index);
                    return;
                }
                // 列表里拆分出的一个终端：只关掉它。
                HeaderHit::Pane(index, at) | HeaderHit::ClosePane(index, at) => {
                    self.close_terminal_pane_at(index, at);
                    return;
                }
                _ => {}
            }
        }

        if button == MouseButton::Middle {
            // 标签栏的位置取自上一帧的绘制：其间可能用快捷键关闭了标签，序号可能已不存在，
            // 因此用 `get` 取文档。
            self.pointer.close_pressed = self
                .tab_at(x, y)
                .and_then(|(index, _)| self.editor.documents.get(index))
                .map(|d| d.id);
            return;
        }

        // 右键菜单。macOS 上 `⌃` 加单击也弹出这个菜单，这是系统约定。
        let control_click = cfg!(target_os = "macos")
            && button == MouseButton::Left
            && self.pointer.modifiers.control_key();
        if button == MouseButton::Right || control_click {
            // 全屏查看的图上不提供右键菜单，被遮住的预览也不响应。
            if self
                .preview
                .markdown
                .diagram
                .as_ref()
                .is_some_and(|v| v.area.contains(x, y))
            {
                return;
            }
            self.context_click(x, y);
            return;
        }

        if button != MouseButton::Left {
            return;
        }

        self.reset_blink();
        self.request_redraw();

        // 改动卡片：点按钮执行；点卡片里的其他位置什么都不做；点卡片外面关掉卡片，
        // 该事件仍然向下传递。
        if let Some(card) = self.hits.changes_card {
            if let Some(target) = hit(&self.hits.changes, x, y) {
                self.press_change(target);
                return;
            }
            if card.contains(x, y) {
                return;
            }
            self.git.changes.popup = None;
        }

        // 设置浮层位于最上层，打开时所有点击都先交给它。
        if self.settings.open {
            self.click_settings(x, y);
            return;
        }
        if self.overlays.form_dialog.is_some() {
            self.click_form_dialog(x, y);
            return;
        }

        // 全屏查看的图位于编辑区上层，落在其范围内的点击只由查看器处理。
        if self.diagram_view_mouse_down(x, y) {
            return;
        }

        // 点在预览以外：预览的选区和焦点不要了（`click_markdown` 再拿回来）。拖预览的滚动条不算。
        let target = match self.target_at(x, y) {
            // 无文档时仅将编辑区的空白点击交给编辑区，以便移回键盘焦点。
            Target::None if self.editor.active.is_none() && l.editor.contains(x, y) => {
                Target::Editor
            }
            target => target,
        };
        let keeps_preview = matches!(
            target,
            Target::MarkdownText(_)
                | Target::MarkdownHandle(_)
                | Target::Scrollbar(Scrollbar::Markdown | Scrollbar::MarkdownTable, _)
        );
        if !keeps_preview && self.preview.markdown.focused {
            self.preview.markdown.focused = false;
            self.preview.markdown.selection = None;
        }
        // 分栏的表格同理：点在表格（含其滚动条）以外时键盘焦点回到源代码。
        let keeps_table = matches!(
            target,
            Target::Table | Target::Scrollbar(Scrollbar::Table | Scrollbar::TableHorizontal, _)
        );
        if !keeps_table {
            self.preview.table_layout.focused = false;
        }

        // 点击的目标由 `target_at` 决定（与悬停同一个顺序）；只有点击才有的规则写成前面的
        // 分支：快速打开面板开着时点其他位置关掉快速打开面板，正在输入名字时点其他位置
        // 先提交名字。
        match target {
            Target::Blocked | Target::None => {}
            Target::NoticeButton => self.run_notice_action(),
            Target::Change(target) => self.press_change(target),
            Target::Merge(target) => self.press_merge(target),
            Target::Conflict(action) => self.resolve_conflict(action),
            Target::Picker => {
                self.click_picker(x, y);
            }
            Target::SearchDialog(part) => self.press_search_dialog(part, x, y),
            Target::SearchDock(part) => self.press_docked_search(part, x, y),
            _ if self.overlays.picker.open => self.close_picker(),
            Target::Scrollbar(
                bar @ (Scrollbar::Panel
                | Scrollbar::Commit
                | Scrollbar::Outline
                | Scrollbar::CommitHistory
                | Scrollbar::GitPanel
                | Scrollbar::LogBranches),
                grab,
            ) => {
                self.grab_scrollbar(bar, grab);
            }
            Target::Panel(_) => {
                self.click_panel(x, y);
            }
            Target::Prompt => {
                self.focus = Focus::Prompt;
                self.click_field(x, y);
            }
            _ if self.panels.name_input.is_some() => self.submit_name_input(),
            Target::Search => self.click_search(x, y),
            // 双击分隔条恢复默认宽度。
            Target::Splitter if self.click_count(x, y) == 2 => {
                self.panels.sidebar.width = DEFAULT_PANEL_WIDTH;
                self.remember_panel_width();
                self.relayout();
                self.request_redraw();
            }
            // 从看到的宽度开始拖：记下的宽度可能比这个窗口放得下的大，否则开头一段拖了没有反应。
            Target::Splitter => {
                let most = (self.layout.window.w - 320.0).max(crate::theme::MIN_PANEL_WIDTH);
                self.pointer.drag = Drag::Splitter {
                    start_x: x,
                    start_width: self.panels.sidebar.width.min(most),
                };
            }
            Target::TreeTool(tool) => self.run_tree_tool(tool),
            Target::TreeMore => self.open_tree_tools_menu(),
            Target::ProjectName => self.open_project_menu(),
            Target::SidebarButton => self.toggle_sidebar(),
            Target::NewTab => self.press_new_tab(),
            Target::TabList => self.open_tab_list_menu(),
            Target::Preview(mode) => self.choose_preview_mode(mode),
            Target::Browser => self.open_in_browser(),
            Target::MarkdownLink(link) => self.open_markdown_link(link),
            Target::MarkdownToc(target) => self.press_toc(target),
            Target::MarkdownText(_) => self.click_markdown(x, y),
            Target::MarkdownHandle(element) => self.start_markdown_drag(element, y),
            Target::ImageHandle => {
                if let Some(image) = self.image_handle_at(x, y) {
                    self.start_image_resize(image, x);
                }
            }
            Target::PdfThumb(to) => self.scroll_pdf_to(to),
            Target::PdfTool(tool) => self.press_pdf_tool(tool),
            Target::LatexStatus => self.open_latex_problems(),
            Target::LatexProblem(line) => self.go_to_latex_problem_line(line),
            Target::LatexSource => {
                self.latex_source_at(x, y);
            }
            Target::Tab(index, true) => {
                self.pointer.close_pressed = self.editor.documents.get(index).map(|d| d.id);
            }
            Target::Tab(index, false) => {
                // 双击预览标签使其成为普通标签。
                let double = self.click_count(x, y) == 2;
                self.press_tab(index, (x, y));
                if double {
                    self.keep_tab(index);
                }
            }
            Target::RulerChange(hunk) => self.go_to_change(hunk),
            Target::Scrollbar(bar, grab) => self.grab_scrollbar(bar, grab),
            Target::Minimap => self.press_minimap(y),
            Target::Crumb(index) => self.open_crumb_menu(index),
            Target::Status(item) => self.open_status_menu(item),
            Target::TitleBar => self.click_title_bar(x, y),
            Target::WindowControl(control) => self.pointer.control_pressed = Some(control),
            Target::ResizeEdge(direction) => self.start_resize(direction),
            Target::Tree(_) => self.click_tree(x, y),
            Target::Placeholder(action) => self.run_placeholder_action(action),
            Target::Suggest(row) => self.accept_suggest(row),
            Target::SelectionTool(tool) => self.run_selection_tool(tool),
            // 文件栏的右边缘：双击恢复默认宽度，否则开始拖动。
            Target::Diff(crate::app::DiffTarget::FilesEdge) => {
                if self.click_count(x, y) == 2 {
                    self.reset_log_files_width();
                } else {
                    self.pointer.drag = Drag::DiffFiles {
                        start_x: x,
                        start_width: self.log_files_width(),
                    };
                }
            }
            Target::Diff(target) => self.press_diff(target),
            Target::Combined(target) => self.press_combined(target),
            Target::CombinedBody => {}
            Target::Log(crate::app::git::log::LogTarget::AuthorEdge) => {
                let double = self.click_count(x, y) == 2;
                self.press_log_author_edge(x, double);
            }
            Target::Log(crate::app::git::log::LogTarget::Divider) => {
                // 双击回到默认宽度。
                if self.click_count(x, y) == 2 {
                    self.git.log.details_w = None;
                    self.request_redraw();
                } else {
                    self.pointer.drag = Drag::LogDivider {
                        start_x: x,
                        start_width: self.log_parts().details.w,
                    };
                }
            }
            Target::Log(crate::app::git::log::LogTarget::BranchesEdge) => {
                // 双击回到默认宽度。
                if self.click_count(x, y) == 2 {
                    self.git.log.branches_w = None;
                    self.request_redraw();
                } else {
                    self.pointer.drag = Drag::LogBranches {
                        start_x: x,
                        start_width: self.log_parts().branches_w,
                    };
                }
            }
            // 分支面板里的分支：单击筛选，双击签出（第一次点击已经按它筛选了），
            // 再连续点击不做别的。
            Target::Log(target @ crate::app::git::log::LogTarget::BranchRow(i)) => {
                match self.click_count(x, y) {
                    1 => self.press_log(target),
                    2 => self.checkout_log_branch_row(i),
                    _ => {}
                }
            }
            Target::Log(target) => {
                let count = self.click_count(x, y);
                self.press_log(target);
                // 双击一个提交时打开其改动的第一个文件，效果等同于按回车。
                if let (
                    2,
                    crate::app::git::log::LogTarget::Row(row)
                    | crate::app::git::log::LogTarget::Avatar(row),
                ) = (count, target)
                {
                    self.open_log_row_first_file(row);
                }
            }
            // 按住 `⌥` 点击最近的目录时在新窗口中打开，与项目菜单中 `⌥` 的含义保持统一。
            Target::Start(crate::app::StartAction::Recent(i))
                if self.pointer.modifiers.alt_key() =>
            {
                self.open_recent_in_new_window(i);
            }
            Target::Start(action) => self.run_start_action(action),
            Target::Sticky(row) => self.click_sticky(row, x),
            Target::Folded(line) => self.click_folded(line),
            Target::HttpRun(line) => {
                self.send_http_request(Some(line));
            }
            Target::LongLine(line) => {
                self.focus = Focus::Editor;
                self.show_whole_line(line);
            }
            Target::Blame(line) => self.click_blame(line),
            Target::ChangeMark(_) => {
                self.click_change_mark(x, y);
            }
            // 行号栏：点折叠箭头折叠或展开，点行号选中整行（由编辑区处理）。
            Target::Gutter => match self.fold_at(x, y) {
                Some(line) => self.click_fold(line),
                None => self.click_editor(x, y),
            },
            Target::LogText => {
                // 详情里没按在可点击的条目上：选字（双击选一整行），按在空白处清掉选中。
                let count = self.click_count(x, y);
                if self.press_log_text(x, y, count) {
                    self.pointer.drag = Drag::LogText;
                }
            }
            Target::Editor => self.click_editor(x, y),
            Target::Picture => self.click_picture(x, y),
            Target::Table => {
                self.focus = Focus::Editor;
                self.preview.table_layout.focused = true;
                self.click_table(x, y);
            }
            Target::Terminal => {
                if self.terminal_view().contains(x, y) {
                    self.terminal_mouse_down(x, y, MouseButton::Left);
                } else {
                    self.focus = Focus::Terminal;
                    self.reset_blink();
                    self.request_redraw();
                }
            }
            Target::TerminalBlock(_) => self.terminal_mouse_down(x, y, MouseButton::Left),
            Target::TerminalHeader(_) if self.field_at(x, y) == Some(Focus::TerminalRename) => {
                self.focus = Focus::TerminalRename;
                self.click_field(x, y);
                self.request_redraw();
            }
            Target::TerminalHeader(_) if self.field_at(x, y) == Some(Focus::TerminalFind) => {
                self.focus = Focus::TerminalFind;
                self.click_field(x, y);
                self.request_redraw();
            }
            Target::TerminalHeader(crate::app::terminal::HeaderHit::Find(part)) => {
                self.press_terminal_find(part);
            }
            // 运行配置的按钮不移动焦点，不打断正在进行的编辑。
            Target::TerminalHeader(crate::app::terminal::HeaderHit::Run(button)) => {
                self.press_run_button(button);
            }
            Target::TerminalHeader(hit) => {
                use crate::app::terminal::HeaderHit;
                if matches!(hit, HeaderHit::Tab(_) | HeaderHit::New) {
                    self.search_dialog.in_panel = false;
                }
                self.focus = Focus::Terminal;
                match hit {
                    HeaderHit::SearchTab => self.show_docked_search(),
                    HeaderHit::SearchClose => self.close_docked_search(),
                    HeaderHit::SearchDialog => self.open_search_dialog_with(None),
                    // 双击标签重命名。
                    HeaderHit::Tab(i) if self.click_count(x, y) == 2 => {
                        self.activate_terminal_tab(i);
                        self.open_terminal_rename(i);
                    }
                    HeaderHit::Tab(i) => {
                        let at = self.terminal.strip.along((x, y));
                        self.press_terminal_tab(i, at);
                    }
                    HeaderHit::Close(i) => self.close_terminal_tab(i),
                    // 双击列表里拆分出的终端：换到前台并重命名它。
                    HeaderHit::Pane(i, at) if self.click_count(x, y) == 2 => {
                        self.select_terminal_pane(i, at);
                        self.open_terminal_rename(i);
                    }
                    HeaderHit::Pane(i, at) => self.select_terminal_pane(i, at),
                    HeaderHit::ClosePane(i, at) => self.close_terminal_pane_at(i, at),
                    HeaderHit::New => self.new_terminal_tab(),
                    HeaderHit::ShellMenu => self.open_terminal_shell_menu(),
                    HeaderHit::Restart => self.request_terminal_restart(),
                    HeaderHit::Position => self.toggle_terminal_position(),
                    HeaderHit::Maximize => self.toggle_terminal_maximized(),
                    HeaderHit::Split => self.split_terminal(),
                    HeaderHit::Hide => self.click_terminal_button(),
                    HeaderHit::Editor => self.move_terminal_to_editor(),
                    HeaderHit::Panel => self.move_terminal_to_panel(),
                    HeaderHit::Run(_) | HeaderHit::Find(_) => {}
                }
            }
            Target::TerminalGroupSplit(index) if self.click_count(x, y) >= 2 => {
                self.reset_terminal_group_split(index);
            }
            Target::TerminalGroupSplit(index) => {
                self.pointer.drag = Drag::TerminalGroupSplit { index };
            }
            Target::TerminalSplit(index) if self.click_count(x, y) >= 2 => {
                self.reset_terminal_split(index);
            }
            Target::TerminalSplit(index) => {
                self.pointer.drag = Drag::TerminalSplit { index };
            }
            Target::PaneDivider(index) if self.click_count(x, y) >= 2 => {
                self.reset_pane_divider(index);
            }
            Target::PaneDivider(index) => {
                self.pointer.drag = Drag::PaneDivider { index };
            }
            // 双击分隔线恢复为左右各占一半，单击按住开始拖动。
            Target::SplitDivider if self.click_count(x, y) >= 2 => {
                self.preview.split_share = None;
                self.relayout();
                self.request_redraw();
            }
            Target::SplitDivider => {
                self.pointer.drag = Drag::SplitDivider {
                    start_x: x,
                    start_left: if self.layout.split.x < self.layout.editor.x {
                        self.layout.split.w
                    } else {
                        self.layout.editor.w
                    },
                };
            }
            Target::OutlineDivider => {
                let size = self.outline_list().h;
                self.pointer.drag = Drag::OutlineDivider { start: y, size };
            }
            Target::GitPanel(PanelHit::Divider) if self.click_count(x, y) == 2 => {
                self.reset_git_panel_height();
            }
            Target::GitPanel(PanelHit::Divider) => {
                let size = self.layout.git_panel.h;
                self.pointer.drag = Drag::GitPanelDivider { start: y, size };
            }
            Target::GitPanel(hit) => self.press_git_panel(hit),
            Target::TerminalDivider => {
                // 最大化、还原途中按下时停在终点，从当前大小开始拖。
                self.terminal.grow = None;
                let l = self.layout.terminal;
                let (start, size) = if self.terminal_right() {
                    (x, l.w)
                } else {
                    (y, l.h)
                };
                self.pointer.drag = Drag::TerminalDivider { start, size };
                self.terminal_dragging(true);
            }
        }
    }

    /// 按下滚动条 `bar`，抓住滑块 `grab` 处开始拖；点在轨道上时滑块立即跳到鼠标处，
    /// 无需等待鼠标移动。
    pub(super) fn grab_scrollbar(&mut self, bar: Scrollbar, grab: f32) {
        self.settle_glides();
        self.pointer.drag = Drag::Scrollbar { bar, grab };
        let (x, y) = self.pointer.mouse;
        self.on_mouse_move(x, y);
    }

    /// 点在查找条上：点按钮时焦点留在原来的输入框里；点在第二行时编辑替换文字。
    fn click_search(&mut self, x: f32, y: f32) {
        let search = self.layout.search;
        match SearchParts::new(search).button_at(x, y) {
            Some(button) => {
                if !matches!(self.focus, Focus::Search | Focus::Replace) {
                    self.focus = Focus::Search;
                }
                self.press_search_button(button);
            }
            None => {
                self.focus = if y >= search.y + BAR_HEIGHT {
                    Focus::Replace
                } else {
                    Focus::Search
                };
                self.click_field(x, y);
            }
        }
    }

    /// 处理顶栏空白处的点击：拖动窗口；双击时按系统设置缩放或最小化窗口。全屏时都不做。
    fn click_title_bar(&mut self, x: f32, y: f32) {
        if self.window.fullscreen {
            return;
        }
        if self.title_bar_pressed(x, y) && self.title_bar_zooms_at(x) {
            self.title_bar_double_click();
        } else if let Some(window) = &self.window.handle {
            let _ = window.drag_window();
        }
    }

    /// 返回连击判断允许的位置偏差（逻辑像素）。
    ///
    /// 当前点击由触摸点按产生时取 [`touch::TAP_SLOP`]，容纳两次落指之间的位置偏差；
    /// 鼠标点击取 4 逻辑像素，容纳按下与松开之间指针的轻微移动。
    pub(super) fn repeat_slop(&self) -> f32 {
        if self.touch.tapping {
            touch::TAP_SLOP
        } else {
            4.0
        }
    }

    /// 是否在双击顶栏空白处横坐标 `x`（逻辑像素）的位置时执行标题栏的双击动作。
    ///
    /// macOS 上该动作由系统偏好决定，任何位置都执行；其他系统上见
    /// [`Self::title_bar_double_click_zooms`]。
    pub(in crate::app) fn title_bar_zooms_at(&self, x: f32) -> bool {
        cfg!(target_os = "macos") || self.title_bar_double_click_zooms(x)
    }

    /// 记录顶栏空白处按下的位置和时刻，返回本次按下是否构成双击。
    ///
    /// 构成双击时清除记录，下一次按下重新计数。鼠标点击与触摸点按共用该判断。
    pub(in crate::app) fn title_bar_pressed(&mut self, x: f32, y: f32) -> bool {
        let slop = self.repeat_slop();
        let double = self.pointer.title_click.take().is_some_and(|c| {
            c.at.elapsed() < DOUBLE_CLICK && (c.x - x).abs() < slop && (c.y - y).abs() < slop
        });

        if double {
            return true;
        }

        self.pointer.title_click = Some(Click {
            at: Instant::now(),
            x,
            y,
            count: 1,
        });

        false
    }

    /// 记录这次点击并返回连击次数：1 为单击，2 为双击，3 为三击，再点击则重新从 1 开始。
    ///
    /// 相邻两次点击的间隔小于 `DOUBLE_CLICK`，且横纵坐标之差均小于 [`App::repeat_slop`]
    /// 返回的容差时，计为连击。
    pub(in crate::app) fn click_count(&mut self, x: f32, y: f32) -> u8 {
        let slop = self.repeat_slop();
        let count = match self.pointer.last_click {
            Some(c)
                if c.at.elapsed() < DOUBLE_CLICK
                    && (c.x - x).abs() < slop
                    && (c.y - y).abs() < slop =>
            {
                c.count % 3 + 1
            }
            _ => 1,
        };
        self.pointer.last_click = Some(Click {
            at: Instant::now(),
            x,
            y,
            count,
        });
        count
    }
}
