//! 绘制在文件中查找的对话框（标题行、查询、各处匹配和选中处的上下文）和底部面板的「搜索」标签。

use std::f32::consts::FRAC_PI_2;

use winc_i18n::t;
use winc_syntax::Token;

use super::*;
use crate::app::editor::definition::{Place, Places};
use crate::app::hits::SearchPreview;
use crate::app::workspace::search_dialog::{
    CLOSE_MARK, DialogPart, DialogParts, DockParts, DockRow, PREVIEW_PAD, SIDE, SearchScope,
};
use crate::app::{Focus, Hover, PICKER_ICON_X, PICKER_TEXT_X};
use crate::view::editor::places::{
    PlacesView, draw_code_from, draw_rows, draw_title, places_count,
};
use winc_layout::PickerParts;

/// 绘制对话框，与其他对话框一样淡入；关闭后淡出期间绘制最后一帧。
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    app.track_card(Card::Search, app.search_dialog.open);
    if !app.search_dialog.open {
        draw_card_ghost(app, frame, Card::Search);
        return;
    }
    // 对话框这一帧要显示了：把流式期间因「没人看见」跳过的同步补上（HIGH-1(b)）。
    app.catch_up_search_results();
    let card = app.search_dialog_rect();
    draw_moving_card(app, frame, Card::Search, card, draw_dialog);
}

/// 绘制打开中的对话框。
///
/// 样式与其他对话框相同：标题行右端是范围、「在底部显示」和关闭按钮，输入框、分段控件和按钮
/// 沿用侧栏搜索、设置和表单对话框的样式，结果列表与跳转到定义的列表相同。
fn draw_dialog(app: &mut App, frame: &mut Frame<'_>) {
    let context = app.search_dialog_context();
    let parts = app.search_dialog_parts();
    let p = &*app.palette;
    let card = parts.card;
    draw_card(frame, p, card, RADIUS_CARD, p.editor_bg);
    let hovered = |app: &App, part| app.pointer.hover == Hover::SearchDialog(part);
    let line = |y: f32| Rect::new(card.x + 1.0, y, card.w - 2.0, 1.0);

    // 标题行：标题、结果统计，右端是范围、「在底部显示」和关闭按钮；标题与输入框的边框左对齐。
    let header = parts.bar;
    let x = card.x + SIDE;
    let end = ui_text(frame, app, x, header, t!("cmd-find-in-files"), p.text, card);
    let (count, count_color) = summary(app);
    // 记录开关打开时统计文字排在「停止」按钮之前，关着时一直排到范围控件（红线：关开关时与改动
    // 前逐字节相同，见 `DialogParts::stop`）。
    let stop_x = if app.search_records_on() {
        parts.stop.x
    } else {
        parts.track.x
    };
    let room = (stop_x - 12.0 - end - 10.0).max(0.0);
    let count = ellipsize(frame, &count, app.fonts.ui_small, room);
    ui_text_small(frame, app, end + 10.0, header, &count, count_color, card);
    draw_scopes(app, frame, &parts);
    draw_export_buttons(
        app,
        frame,
        (parts.copy_all, parts.open_in_editor),
        Hover::SearchDialog,
        card,
    );
    let dock = parts.dock;
    draw_button(frame, p, dock, card, hovered(app, DialogPart::Dock), false);
    icons::panel(
        frame,
        center(dock),
        app.result_tab_right(None),
        p.text_muted,
        dock,
    );
    let close = parts.close;
    draw_button(
        frame,
        p,
        close,
        card,
        hovered(app, DialogPart::Close),
        false,
    );
    icons::close(frame, center(close), CLOSE_MARK, p.text_muted, close);

    // 搜索进行中：范围左边的「停止」按钮（记录开关打开时才画，红线：关开关时路径零改动）。
    // 位置占位一直留着，平时不画（见 `DialogParts::stop`）。
    if app.search_records_on() && app.search_dialog.searching() {
        let stop = parts.stop;
        draw_button(
            frame,
            p,
            stop,
            card,
            hovered(app, DialogPart::StopSearch),
            false,
        );
        draw_stop_mark(frame, center(stop), p.text_muted, card);
    }

    // 查询框：右端是三个开关和「过滤」；过滤打开时下面是文件掩码。
    // Vim 的普通模式中按键作用于结果列表：输入框显示为未聚焦。
    let typing = !app.search_dialog_normal();
    let focused = app.focus == Focus::SearchDialog && typing;
    let mask_focused = app.focus == Focus::SearchMask && typing;
    let d = &app.search_dialog;
    let settled = d.due.is_none();
    let error = d.engine.error().is_some() && settled;
    let mask_error = error && d.engine.is_filter_error();
    field_box(
        app,
        frame,
        parts.query_row,
        p.editor_bg,
        focused,
        error && !mask_error,
    );
    if parts.mask.h > 0.0 {
        field_box(
            app,
            frame,
            parts.mask,
            p.editor_bg,
            mask_focused,
            mask_error,
        );
    }
    let caret = {
        let mut query = std::mem::take(&mut app.search_dialog.query);
        let mut mask = std::mem::take(&mut app.search_dialog.mask);
        let placeholder = t!("workspace-search-placeholder");
        let a = draw_bar_field(app, frame, parts.query, &mut query, placeholder, focused);
        let b = (parts.mask.h > 0.0).then(|| {
            let row = parts.mask;
            let title = t!("workspace-search-include");
            let end = ui_text_small(frame, app, row.x + 10.0, row, title, p.text_muted, row);
            let area = Rect::new(
                end + 8.0,
                row.y,
                (row.right() - 10.0 - end - 8.0).max(0.0),
                row.h,
            );
            let example = t!("workspace-search-include-example");
            draw_bar_field(app, frame, area, &mut mask, example, mask_focused)
        });
        app.search_dialog.query = query;
        app.search_dialog.mask = mask;
        a.or(b.flatten())
    };
    if caret.is_some() {
        app.ime.cursor = caret;
    }
    let preview = {
        let app = &*app;
        let d = &app.search_dialog;
        let on = [d.case_sensitive, d.whole_word, d.regex];
        let toggles =
            [0, 1, 2].map(|i| (parts.options[i], on[i], hovered(app, DialogPart::Option(i))));
        draw_search_options(app, frame, toggles, card);
        let filter = parts.mask_toggle;
        draw_button(
            frame,
            p,
            filter,
            card,
            hovered(app, DialogPart::MaskToggle),
            d.mask_on,
        );
        let active = d.mask_on && !d.mask.text().is_empty();
        let color = if active { p.accent } else { p.text_muted };
        icons::filter(frame, center(filter), color, card);

        // 各处匹配：与跳转到定义的列表相同；没有结果时在列表和预览的位置居中显示提示。
        let top = parts.list.bar.y;
        frame.rect_clipped(line(top), 0.0, p.separator, card);
        let Some(places) = d.places.as_ref().filter(|_| !d.hits.is_empty()) else {
            let body = Rect::new(card.x, top, card.w, parts.preview.bottom() - top);
            return draw_empty(app, frame, body, true);
        };
        let fade = if d.stale { STALE_ALPHA } else { 1.0 };
        frame.with_opacity(fade, |frame| {
            let hover = match app.pointer.hover {
                Hover::SearchDialog(DialogPart::Row(i)) => Some(i),
                _ => None,
            };
            let view = PlacesView::of(places, &d.hits, d.selected, hover, d.scroll);
            let list = parts.list.list;
            frame.within(list, |frame| draw_rows(app, frame, &parts.list, &view));

            // 预览：标题行与列表的行对齐，是文件图标、文件名和所在目录；下面是选中处周围的代码。
            let head = parts.preview_head;
            frame.rect_clipped(line(head.y), 0.0, p.separator, card);
            let place = places.items.get(d.selected)?;
            let (dir, name) = match place.relative.rsplit_once('/') {
                Some((dir, name)) => (dir, name),
                None => ("", place.relative.as_str()),
            };
            let icon = (
                head.x + PICKER_ICON_X,
                icon_center_y(app, head, app.fonts.ui),
            );
            draw_file_icon(frame, p, icon, name, card);
            let x = head.x + PICKER_TEXT_X;
            let name_room = (head.right() - PICKER_ICON_X - x).max(0.0);
            let name = truncate_end(frame, name, app.fonts.ui, name_room);
            let end = ui_text(frame, app, x, head, &name, p.text, card);
            let room = (head.right() - PICKER_ICON_X - end - 8.0).max(0.0);
            let dir = ellipsize(frame, dir, app.fonts.ui_small, room);
            ui_text_small(frame, app, end + 8.0, head, &dir, p.text_dim, card);
            let (at, first, lines, tokens) = context.as_ref()?;
            frame.within(parts.preview, |frame| {
                let len = d.lens.get(d.selected).copied();
                let lines = (lines.as_slice(), tokens.as_slice());
                Some(draw_context(
                    app,
                    frame,
                    parts.preview,
                    (*at, *first),
                    lines,
                    (place, len),
                ))
            })
        })
    };
    if let Some((list, scroll, content)) = app.search_results_extent() {
        let area = ScrollArea::SearchResults;
        draw_scrollbar(app, frame, area, 0, list, scroll, content);
    }
    if let Some(preview) = preview {
        frame.within(parts.preview, |frame| draw_preview_bar(app, frame, preview));
    }
}

/// 「停止」按钮里的方块（媒体停止的记号），与关闭按钮里的叉同样大小的一块实心。
fn draw_stop_mark(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let half = 4.0;
    frame.rect_clipped(
        Rect::new(cx - half, cy - half, half * 2.0, half * 2.0),
        1.5,
        color,
        clip,
    );
}

/// 在标题行绘制范围的分段控件，样式与设置中的分段控件相同。
///
/// 记录开关打开时是四段（多了「所有打开的文档」），关着时只有前三段（见
/// [`SearchScope::segments`]）。
fn draw_scopes(app: &App, frame: &mut Frame<'_>, parts: &DialogParts) {
    let p = &*app.palette;
    let (card, d) = (parts.card, &app.search_dialog);
    let segments = SearchScope::segments(app.search_records_on());
    let selected = d.scope.index().min(segments - 1);
    let slot = Some(parts.scopes[selected]);
    controls::segment_track(frame, p, parts.track, p.editor_bg, slot, card);
    let labels = [
        t!("workspace-search-scope-project"),
        t!("workspace-search-scope-directory"),
        t!("workspace-search-scope-file"),
        t!("workspace-search-scope-opened"),
    ];
    for (i, (rect, label)) in (parts.scopes.iter().zip(labels)).take(segments).enumerate() {
        let enabled = match i {
            0 => app.editor.workspace.is_some(),
            1 => d.dir.is_some(),
            2 => d.file_doc.is_some(),
            // 所有打开的文档：没有目录也能搜（见 `ProjectSearch::start_in_open`）。
            _ => true,
        };
        let hover = enabled && app.pointer.hover == Hover::SearchDialog(DialogPart::Scope(i));
        if hover && i != selected {
            frame.rect_clipped(*rect, RADIUS_ROW, p.hover, card);
        }
        let color = match (enabled, i == selected || hover) {
            (false, _) => p.text_dim,
            (true, true) => p.text,
            (true, false) => p.text_muted,
        };
        let w = frame.measure(Font::ui(app.fonts.ui_small), label);
        let at = (rect.x + (rect.w - w) / 2.0).round();
        ui_text_small(frame, app, at, *rect, label, color, card);
    }
}

/// 「在辅助栏中显示」按钮的名称：结果标签放进下方还是右侧的辅助栏。
pub(in crate::view) fn dock_name(app: &App) -> &'static str {
    if app.result_tab_right(None) {
        t!("workspace-search-dock-right")
    } else {
        t!("workspace-search-dock-bottom")
    }
}

/// 「在辅助栏中显示」按钮的提示：名称和快捷键 `⌘↩`（Windows、Linux 上为 `Ctrl+↩`）。
fn dock_tip(app: &App) -> String {
    use winc_keymap::{KeyCode, Mods, Os, Stroke};
    let mods = if cfg!(target_os = "macos") {
        Mods::META
    } else {
        Mods::CTRL
    };
    let key = Stroke {
        key: KeyCode::Enter,
        mods,
    }
    .label(Os::CURRENT);
    let name = dock_name(app);
    format!("{name}{}{key}", winc_layout::TIP_KEY)
}

/// 返回对话框、底部面板「搜索」标签和位置浮窗中悬停处的提示：按钮的名称和快捷键，「目录」是
/// 目录的相对路径。
pub(in crate::view) fn tooltip(app: &App) -> Option<(Rect, String)> {
    use winc_keymap::{KeyCode, Mods, Os, Stroke};
    use winc_layout::{SearchButton, TIP_KEY};
    let part = match app.pointer.hover {
        Hover::PickerPart(crate::app::PickerPart::DockPlaces) => {
            let rect = (app.hits.picker_parts.iter())
                .find(|(_, part)| *part == crate::app::PickerPart::DockPlaces)?;
            return Some((rect.0, dock_tip(app)));
        }
        Hover::SearchDock(DialogPart::Option(i)) => {
            let button = [SearchButton::Case, SearchButton::Word, SearchButton::Regex][i];
            return Some((app.docked_parts()?.options[i], button.label()));
        }
        Hover::SearchDock(DialogPart::CopyAll) => {
            return Some((
                app.docked_parts()?.copy_all,
                t!("workspace-search-tool-copy-all").to_owned(),
            ));
        }
        Hover::SearchDock(DialogPart::OpenInEditor) => {
            return Some((
                app.docked_parts()?.open_in_editor,
                t!("workspace-search-tool-open-in-editor").to_owned(),
            ));
        }
        Hover::SearchDock(DialogPart::StopSearch) => {
            return Some((
                app.docked_parts()?.stop,
                t!("workspace-search-searching-stop").to_owned(),
            ));
        }
        Hover::SearchDialog(part) => part,
        _ => return None,
    };
    let parts = app.search_dialog_parts();
    let d = &app.search_dialog;
    let stroke = |key, mods| Stroke { key, mods }.label(Os::CURRENT);
    match part {
        DialogPart::Option(i) => {
            let button = [SearchButton::Case, SearchButton::Word, SearchButton::Regex][i];
            Some((parts.options[i], button.label()))
        }
        DialogPart::MaskToggle => {
            let label = if d.mask_on {
                t!("workspace-search-hide-filters")
            } else {
                t!("workspace-search-filter-files")
            };
            Some((parts.mask_toggle, label.to_owned()))
        }
        DialogPart::Dock => Some((parts.dock, dock_tip(app))),
        DialogPart::StopSearch => {
            Some((parts.stop, t!("workspace-search-searching-stop").to_owned()))
        }
        DialogPart::CopyAll => Some((
            parts.copy_all,
            t!("workspace-search-tool-copy-all").to_owned(),
        )),
        DialogPart::OpenInEditor => Some((
            parts.open_in_editor,
            t!("workspace-search-tool-open-in-editor").to_owned(),
        )),
        DialogPart::Close => {
            let key = stroke(KeyCode::Escape, Mods::NONE);
            Some((parts.close, format!("{}{TIP_KEY}{key}", t!("common-close"))))
        }
        DialogPart::Scope(1) => {
            let dir = d.dir.as_ref()?;
            let root = app.editor.root();
            let relative = root.and_then(|root| dir.strip_prefix(root).ok());
            let shown = relative
                .filter(|r| !r.as_os_str().is_empty())
                .unwrap_or(dir);
            Some((parts.scopes[1], shown.display().to_string()))
        }
        DialogPart::Scope(2) => {
            let id = d.file_doc?;
            let doc = app.editor.document(id)?;
            Some((parts.scopes[2], doc.name().into_owned()))
        }
        _ => None,
    }
}

/// 绘制底部面板的「搜索」标签：顶部一行是查询和结果统计，左边是各处匹配，右边是选中处的上下文。
pub(in crate::view) fn draw_dock(app: &mut App, frame: &mut Frame<'_>) {
    let Some(dock) = app.docked_parts() else {
        return;
    };
    // 标签刚变可见的第一帧：把流式期间因「没人看见」跳过的同步补上（HIGH-1(b)）。
    app.catch_up_search_results();
    // 记录模式的开关或列出的条目变了时重建可见行。
    app.refresh_dock_rows();
    let context = app.search_dialog_context();
    let card = app.results_card();
    let row = dock.summary;
    match app.search_dialog.places.as_ref() {
        Some(places) if app.search_dialog.pinned.is_some() => {
            draw_pinned_title(app, frame, &dock, places);
        }
        _ => draw_dock_query(app, frame, &dock),
    }
    let records = app.search_records_list();
    let line = Rect::new(card.x, row.bottom(), card.w, 1.0);
    frame.rect_clipped(line, 0.0, app.palette.separator, card);
    let top = dock.summary.bottom();

    // 记录模式：三层记录列表（记录 → 文件 → 匹配），预览的 Place 可能来自冻结的记录。
    if records {
        if app.search_dialog.dock_rows.is_empty() {
            let body = Rect::new(card.x, top, card.w, card.bottom() - top);
            return draw_empty(app, frame, body, false);
        }
        let preview = draw_record_list(app, frame, &dock, card, context.as_ref());
        return draw_dock_tail(app, frame, &dock, preview);
    }

    let preview = {
        let app = &*app;
        let p = &*app.palette;
        let d = &app.search_dialog;

        // 没有结果时在列表和预览的位置居中显示提示。
        let Some(places) = d.places.as_ref().filter(|_| !d.hits.is_empty()) else {
            let body = Rect::new(card.x, top, card.w, card.bottom() - top);
            return draw_empty(app, frame, body, false);
        };
        let fade = if d.stale { STALE_ALPHA } else { 1.0 };
        frame.with_opacity(fade, |frame| {
            let hover = match app.pointer.hover {
                Hover::SearchDock(DialogPart::Row(i)) => Some(i),
                _ => None,
            };
            let view = PlacesView::of(places, &d.hits, d.selected, hover, d.scroll);
            let list = dock.list.list;
            frame.within(list, |frame| draw_rows(app, frame, &dock.list, &view));
            let divider = Rect::new(dock.preview.x, dock.preview.y, 1.0, dock.preview.h);
            frame.rect_clipped(divider, 0.0, p.separator, card);
            let place = places.items.get(d.selected)?;
            let (at, first, lines, tokens) = context.as_ref()?;
            // 第一行与列表的第一行在同一高度上居中。
            let lead =
                crate::app::PICKER_PAD + (crate::app::PICKER_ROW - app.fonts.line_height) / 2.0;
            let area = Rect::new(
                dock.preview.x + 1.0,
                dock.preview.y + lead - PREVIEW_PAD,
                dock.preview.w - 1.0,
                (dock.preview.h - lead).max(0.0),
            );
            frame.within(dock.preview, |frame| {
                let len = d.lens.get(d.selected).copied();
                let lines = (lines.as_slice(), tokens.as_slice());
                Some(draw_context(
                    app,
                    frame,
                    area,
                    (*at, *first),
                    lines,
                    (place, len),
                ))
            })
        })
    };
    draw_dock_tail(app, frame, &dock, preview);
}

/// 「搜索」标签的收尾：对话框打开时结果列在对话框中，滚动条也画在那里；然后是预览的横向滑块。
fn draw_dock_tail(
    app: &mut App,
    frame: &mut Frame<'_>,
    dock: &DockParts,
    preview: Option<SearchPreview>,
) {
    if !app.search_dialog.open
        && let Some((list, scroll, content)) = app.search_results_extent()
    {
        let area = ScrollArea::SearchResults;
        draw_scrollbar(app, frame, area, 0, list, scroll, content);
    }
    if let Some(preview) = preview {
        frame.within(dock.preview, |frame| draw_preview_bar(app, frame, preview));
    }
}

/// 预览要的（选中行号，首行行号，原文，着色范围），见 `App::search_dialog_context`。
type PreviewContext = (usize, usize, Vec<String>, Vec<Vec<Token>>);

/// 绘制记录模式的三层列表和右侧的预览，返回预览的横向滚动几何（滑块与横向滚动用）。
fn draw_record_list(
    app: &App,
    frame: &mut Frame<'_>,
    dock: &DockParts,
    card: Rect,
    context: Option<&PreviewContext>,
) -> Option<SearchPreview> {
    let p = &*app.palette;
    frame.within(dock.list.list, |frame| {
        draw_record_rows(app, frame, &dock.list)
    });
    // 分隔线与预览：选中的是活动记录时随列表一起淡显（stale 窗口里列的还是上一次的结果），
    // 来自冻结记录时不淡——冻结的记录不参与淡显。
    let fade = if app.search_dialog.stale && app.search_dialog.frozen_preview.is_none() {
        STALE_ALPHA
    } else {
        1.0
    };
    frame.with_opacity(fade, |frame| {
        let divider = Rect::new(dock.preview.x, dock.preview.y, 1.0, dock.preview.h);
        frame.rect_clipped(divider, 0.0, p.separator, card);

        // 预览：冻结记录的 Place 以 clone 传入（见 `frozen_preview`），活动记录走原来的平铺索引。
        let d = &app.search_dialog;
        let (place, len) = match &d.frozen_preview {
            Some((place, len)) => (place, Some(*len)),
            None => {
                let place = d.places.as_ref()?.items.get(d.selected)?;
                (place, d.lens.get(d.selected).copied())
            }
        };
        let (at, first, lines, tokens) = context?;
        // 第一行与列表的第一行在同一高度上居中。
        let lead = crate::app::PICKER_PAD + (crate::app::PICKER_ROW - app.fonts.line_height) / 2.0;
        let area = Rect::new(
            dock.preview.x + 1.0,
            dock.preview.y + lead - PREVIEW_PAD,
            dock.preview.w - 1.0,
            (dock.preview.h - lead).max(0.0),
        );
        Some(frame.within(dock.preview, |frame| {
            let lines = (lines.as_slice(), tokens.as_slice());
            draw_context(app, frame, area, (*at, *first), lines, (place, len))
        }))
    })
}

/// 绘制记录模式列表中可见的几行：记录行铺绿底，文件行缩进一层，匹配行缩进两层；行高、悬停与
/// 选中的底色都与平铺列表相同。
fn draw_record_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let list = parts.list;
    let d = &app.search_dialog;
    let scroll = drawn_scroll(d.scroll);
    let fade = if d.stale { STALE_ALPHA } else { 1.0 };
    let focused = app.focus == Focus::SearchDock;
    for index in parts.visible(scroll, d.dock_rows.len()) {
        let row = parts.row(index, scroll);
        let clip = row.intersect(list);
        if clip.h <= 0.0 {
            continue;
        }
        let hovered = matches!(
            app.pointer.hover,
            Hover::SearchDock(DialogPart::Row(i)) if i == index
        );
        let selected = index == d.dock_cursor;
        let dock_row = d.dock_rows[index];
        // 冻结的记录不参与淡显：只有还没换上新结果的活动记录淡着。
        let paint = |frame: &mut Frame<'_>| match dock_row {
            DockRow::Record(rec) => {
                draw_record_row(app, frame, row, clip, rec, (selected, hovered, focused))
            }
            DockRow::File(..) => draw_record_file_row(
                app,
                frame,
                row,
                clip,
                dock_row,
                (selected, hovered, focused),
            ),
            DockRow::Match(..) => draw_record_match_row(
                app,
                frame,
                row,
                clip,
                index,
                dock_row,
                (selected, hovered, focused),
            ),
        };
        if dock_row.record() == 0 && fade < 1.0 {
            frame.with_opacity(fade, paint);
        } else {
            paint(frame);
        }
    }
}

/// 绘制记录标题行：整行铺主题绿，左端是折叠箭头，后面是查询、匹配统计、扫描文件数，以及按
/// `[模式: 选项]` 拼出的模式标记（正则/普通 + 区分大小写/全字匹配）和嵌套记录的
/// 「[仅限已找到的行]」。
#[allow(clippy::too_many_arguments)]
fn draw_record_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    rec: usize,
    (selected, hovered, focused): (bool, bool, bool),
) {
    let p = &*app.palette;
    let Some(head) = app.search_dialog.record_head(rec) else {
        return;
    };
    let pill = row.inset(6.0, 1.0);
    // 选中、悬停的底色先画，半透明的绿盖在上面，两者都看得见。
    if let Some(color) = row_color(p, selected, focused, hovered) {
        frame.rect_clipped(pill, RADIUS_ROW, color, clip);
    }
    frame.rect_clipped(pill, RADIUS_ROW, p.search_match, clip);

    let collapsed = app.search_dialog.record_collapsed(rec);
    let cy = icon_center_y(app, row, app.fonts.ui);
    let angle = if collapsed { 0.0 } else { FRAC_PI_2 };
    icons::chevron_turned(
        frame,
        (row.x + PICKER_ICON_X, cy),
        6.0,
        angle,
        p.text_dim,
        clip,
    );

    let mut text = t!(
        "workspace-search-record-title",
        query = head.query,
        files = head.files,
        total = head.matches,
        more = if head.truncated { "+" } else { "" },
        // 「总计查找 K 个文件」并进标题的括号里（见词条 `workspace-search-record-scanned`）。
        scanned = head
            .scanned
            .map(|scanned| t!("workspace-search-record-scanned", scanned = scanned))
            .unwrap_or_default()
    );
    // 模式标记对齐 N++ 的 `[模式: 选项]` 结构：正则 → [正则表达式]、普通 → [普通]；勾了
    // 「区分大小写」「全字匹配」时在冒号后用「/」并列，都没勾只有模式（见词条
    // `workspace-search-record-*`）。嵌套记录再跟一个「[仅限已找到的行]」。
    let mode = if head.regex {
        t!("workspace-search-record-regex")
    } else {
        t!("workspace-search-record-normal")
    };
    let options = [
        (head.case_sensitive, t!("workspace-search-record-case")),
        (head.whole_word, t!("workspace-search-record-word")),
    ];
    let mut marker = String::from(mode);
    let listed: Vec<&str> = (options.iter())
        .filter(|(on, _)| *on)
        .map(|(_, label)| *label)
        .collect();
    if !listed.is_empty() {
        marker.push_str(": ");
        marker.push_str(&listed.join("/"));
    }
    text.push('[');
    text.push_str(&marker);
    text.push(']');
    if head.line_filter {
        text.push(' ');
        text.push_str(t!("workspace-search-record-line-filter"));
    }
    let x = row.x + PICKER_TEXT_X;
    let room = (row.right() - 12.0 - x).max(0.0);
    let text = ellipsize(frame, &text, app.fonts.ui, room);
    ui_text_bold(frame, app, x, row, &text, p.text, clip);
}

/// 绘制文件行：缩进一层，左端是折叠箭头，后面是完整路径和斜体的匹配次数。
#[allow(clippy::too_many_arguments)]
fn draw_record_file_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    dock_row: DockRow,
    (selected, hovered, focused): (bool, bool, bool),
) {
    let p = &*app.palette;
    let DockRow::File(rec, index) = dock_row else {
        return;
    };
    let Some(file) = app.search_dialog.dock_file(rec, index) else {
        return;
    };
    if let Some(color) = row_color(p, selected, focused, hovered) {
        frame.rect_clipped(row.inset(6.0, 1.0), RADIUS_ROW, color, clip);
    }
    let collapsed = app.search_dialog.file_collapsed(dock_row);
    let cy = icon_center_y(app, row, app.fonts.ui);
    let angle = if collapsed { 0.0 } else { FRAC_PI_2 };
    icons::chevron_turned(
        frame,
        (row.x + PICKER_ICON_X + TREE_INDENT, cy),
        6.0,
        angle,
        p.text_dim,
        clip,
    );

    let count = t!("workspace-search-file-matches", count = file.matches);
    let count_w = frame.measure(Font::ui(app.fonts.ui).italic(), &count);
    let x = row.x + PICKER_TEXT_X + TREE_INDENT;
    let room = (row.right() - 12.0 - x - count_w - 8.0).max(0.0);
    // 显示完整路径：不同目录下的同名文件才分得开，与搜索结果窗口的观感一致；路径为空时才退回
    // 列表里记的相对路径。
    let full = if file.path.as_os_str().is_empty() {
        file.relative.clone()
    } else {
        file.path.to_string_lossy().into_owned()
    };
    let shown = ellipsize(frame, &full, app.fonts.ui, room);
    let end = ui_text(frame, app, x, row, &shown, p.text, clip);
    ui_text_italic(frame, app, end + 8.0, row, &count, p.text_muted, clip);
}

/// 绘制匹配行：缩进两层，「行 N:」加一行原文，匹配的文本加粗并铺主题绿底；「同一行只显示一条」
/// 开着时同行其余命中的高亮一并画出（见 [`SearchDialog::dock_row_marks`]）。一行放不下时行首的
/// 普通文本从左边截掉并换成「…」，让匹配完整露出。
#[allow(clippy::too_many_arguments)]
fn draw_record_match_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    index: usize,
    dock_row: DockRow,
    (selected, hovered, focused): (bool, bool, bool),
) {
    let p = &*app.palette;
    // 行号、原文与高亮按行现取（冻结记录走快照的单处转换，见 `row_draw`）。
    let Some((line, preview, marks)) = app.search_dialog.row_draw(dock_row) else {
        return;
    };
    if let Some(color) = row_color(p, selected, focused, hovered) {
        frame.rect_clipped(row.inset(6.0, 1.0), RADIUS_ROW, color, clip);
    }
    let prefix = t!("workspace-search-line-prefix", line = line + 1);
    let x0 = row.x + PICKER_TEXT_X + 2.0 * TREE_INDENT;
    let end = ui_text(frame, app, x0, row, &prefix, p.text_muted, clip);
    let text_x = end + 8.0;

    // 匹配在 `preview` 中是字符偏移；「同一行只显示一条」时同行其余命中的高亮并进了保留的这处
    // （见 `dock_row_marks`），没有时就是这处自己的 marks。先把区间并成互不重叠的一串。
    let chars: Vec<char> = preview.chars().collect();
    let marks = (app.search_dialog.dock_row_marks.get(index))
        .filter(|marks| !marks.is_empty())
        .unwrap_or(&marks);
    let mut ranges: Vec<(usize, usize)> = (marks.iter())
        .map(|mark| {
            let start = mark.start.min(chars.len());
            (start, mark.end.min(chars.len()).max(start))
        })
        .filter(|(start, end)| start < end)
        .collect();
    ranges.sort();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in ranges {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }

    // 分段：匹配与它之间的普通文本交替；没有匹配时整行是一段普通文本。
    let mut segments: Vec<((usize, usize), bool)> = Vec::new();
    let mut at = 0;
    for (start, end) in merged {
        if start > at {
            segments.push(((at, start), false));
        }
        segments.push(((start, end), true));
        at = end;
    }
    if at < chars.len() {
        segments.push(((at, chars.len()), false));
    }

    let right = row.right() - 12.0;
    let size = app.fonts.code;
    let (font, bold) = (Font::mono(size), Font::mono(size).bold());
    let mut pieces: Vec<String> = (segments.iter())
        .map(|((from, to), _)| chars[*from..*to].iter().collect())
        .collect();
    let mut widths: Vec<f32> = (segments.iter().zip(&pieces))
        .map(|((_, highlight), text)| frame.measure(if *highlight { bold } else { font }, text))
        .collect();
    let room = (right - text_x).max(0.0);
    let mut x = text_x;
    let clip = Rect::new(clip.x, clip.y, (right - clip.x).max(0.0), clip.h).intersect(clip);
    // 行首的普通文本放不下时从左边逐字符截掉换成「…」（以匹配开头时不去，让匹配完整露出）；截完
    // 第一段还放不下就交给右边缘裁掉。
    let overflow = widths.iter().sum::<f32>() + 2.0 - room;
    let first_plain = (segments.first())
        .filter(|(_, highlight)| !highlight)
        .map(|((_, to), _)| *to);
    if overflow > 0.0
        && let Some(limit) = first_plain
        && !pieces[0].is_empty()
    {
        x = ui_text(frame, app, x, row, "…", p.text_dim, clip) + 1.0;
        let need = overflow + (x - text_x);
        let mut dropped = 0.0;
        let mut skip = 0;
        for c in &chars[..limit] {
            if dropped >= need {
                break;
            }
            dropped += frame.measure(font, c.encode_utf8(&mut [0; 4]));
            skip += 1;
        }
        segments[0].0 = (skip, limit);
        pieces[0] = chars[skip..limit].iter().collect();
        widths[0] = frame.measure(if segments[0].1 { bold } else { font }, &pieces[0]);
    }

    // 分段画：普通文本用小号灰字，匹配加粗并铺与查找结果相同的主题绿底。
    for (i, segment) in segments.iter().enumerate() {
        let text = &pieces[i];
        if text.is_empty() {
            continue;
        }
        if segment.1 {
            let mark = Rect::new(x - 1.0, row.y + 5.0, widths[i] + 2.0, row.h - 10.0);
            frame.rect_clipped(mark, 3.0, p.search_match, clip);
            x = mono_bold(frame, app, x, row, text, p.text, clip);
        } else {
            x = mono_label(frame, app, size, (x, row), text, p.text_muted, clip);
        }
    }
}

/// 在 `row` 内按等宽字号、加粗绘制一段代码，返回文本末尾的 x 坐标。
fn mono_bold(
    frame: &mut Frame<'_>,
    app: &App,
    x: f32,
    row: Rect,
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    let size = app.fonts.code;
    let (ascent, descent) = (app.metrics.mono.ascent, app.metrics.mono.descent);
    let baseline = baseline_in(row, ascent, descent);
    frame.text(Font::mono(size).bold(), (x, baseline), text, color, clip)
}

/// 记录模式下顶部右侧的统计文字：「搜索结果 - (匹配 X 次)」，X 是活动记录的匹配数；没有记录、
/// 查询为空、搜索出错，或结果还没换上（stale、一次都没收到）时返回 `None`，沿用原来的统计与
/// 错误提示（后者在搜索途中显示「正在搜索…」，不会按引擎现值报「匹配 0 次」）。
fn records_summary(app: &App) -> Option<String> {
    if !app.search_records_list() {
        return None;
    }
    let d = &app.search_dialog;
    if d.engine.error().is_some() || (d.frozen.is_empty() && d.hits.is_empty()) {
        return None;
    }
    let searching = d.engine.is_running() || d.due.is_some();
    if d.stale || (searching && d.engine.total() == 0) {
        return None;
    }
    let more = if d.engine.is_truncated() || d.engine.gave_up() || d.engine.remote_failed() {
        "+"
    } else {
        ""
    };
    // 计数按列出的行算，与记录标题同源（见 `record_head`）：对活动记录做 Delete 分层删除后两处
    // 一起减，同一屏不会出现两套数字。
    Some(t!(
        "workspace-search-results-title",
        count = d.hits.len(),
        more = more
    ))
}

/// 绘制底部面板「搜索」标签的顶部一行，与快速打开的输入行相同：放大镜、查询，右端是结果统计和
/// 搜索选项。
fn draw_dock_query(app: &mut App, frame: &mut Frame<'_>, dock: &DockParts) {
    let card = app.results_card();
    let row = dock.summary;
    let glass = (
        row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0,
        row.y + row.h / 2.0,
    );
    icons::magnifier(frame, glass, app.palette.text_dim, card);
    // 记录模式下右侧的统计换成「搜索结果 - (匹配 X 次)」，X 是活动记录的匹配数。
    let (text, color) = match records_summary(app) {
        Some(found) => (found, app.palette.text_muted),
        None => summary(app),
    };
    let summary_room = (dock.query.w - 48.0).max(0.0);
    let summary = ellipsize(frame, &text, app.fonts.ui_small, summary_room);
    let summary_w = frame.measure(Font::ui(app.fonts.ui_small), &summary);
    let room = (dock.query.w - summary_w - 16.0).max(0.0);
    let area = Rect::new(dock.query.x, row.y, room, row.h);
    let focused = app.docked_query_focused();
    let mut query = std::mem::take(&mut app.search_dialog.query);
    let placeholder = t!("workspace-search-placeholder");
    let caret = draw_bar_field(app, frame, area, &mut query, placeholder, focused);
    app.search_dialog.query = query;
    if focused && caret.is_some() {
        app.ime.cursor = caret;
    }
    let d = &app.search_dialog;
    if summary_room > 0.0 && !summary.is_empty() {
        let x = (dock.query.right() - summary_w).max(dock.query.x);
        ui_text_small(frame, app, x, row, &summary, color, card);
    }
    let on = [d.case_sensitive, d.whole_word, d.regex];
    let hovered = |i| app.pointer.hover == Hover::SearchDock(DialogPart::Option(i));
    let toggles = [0, 1, 2].map(|i| (dock.options[i], on[i], hovered(i)));
    draw_search_options(app, frame, toggles, card);
    frame.rect_clipped(dock.actions_divider, 0.0, app.palette.separator, card);
    draw_dock_actions(app, frame, dock, card);
    // 搜索进行中：查询右边的「停止」按钮（记录开关打开时才画，红线：关开关时路径零改动）。
    // 位置占位一直留着，平时不画（见 `DockParts::stop`）。
    if app.search_records_on() && app.search_dialog.searching() {
        let hovered = app.pointer.hover == Hover::SearchDock(DialogPart::StopSearch);
        let p = &*app.palette;
        draw_button(frame, p, dock.stop, card, hovered, false);
        draw_stop_mark(frame, center(dock.stop), p.text_muted, card);
    }
}

/// 绘制底部面板结果标签右端的「复制全部匹配行」和「在编辑器中打开结果」按钮。
fn draw_dock_actions(app: &App, frame: &mut Frame<'_>, dock: &DockParts, clip: Rect) {
    draw_export_buttons(
        app,
        frame,
        (dock.copy_all, dock.open_in_editor),
        Hover::SearchDock,
        clip,
    );
}

/// 绘制「复制全部匹配行」和「在编辑器中打开结果」两个按钮，供浮动对话框与底部结果标签共用。
fn draw_export_buttons(
    app: &App,
    frame: &mut Frame<'_>,
    (copy_all, open_in_editor): (Rect, Rect),
    hover_for: fn(DialogPart) -> Hover,
    clip: Rect,
) {
    let p = &*app.palette;
    let enabled = app.docked_has_results();
    let hovered = |part| enabled && app.pointer.hover == hover_for(part);
    let color = if enabled { p.text_muted } else { p.text_dim };
    draw_button(
        frame,
        p,
        copy_all,
        clip,
        hovered(DialogPart::CopyAll),
        false,
    );
    icons::copy(frame, center(copy_all), color, clip);
    draw_button(
        frame,
        p,
        open_in_editor,
        clip,
        hovered(DialogPart::OpenInEditor),
        false,
    );
    icons::open_file(frame, center(open_in_editor), color, clip);
}

/// 绘制从位置浮窗放进底部面板的条目的顶部一行：标题与位置浮窗的标题行相同，右端是数量与导出按钮。
fn draw_pinned_title(app: &App, frame: &mut Frame<'_>, dock: &DockParts, places: &Places) {
    let row = dock.summary;
    let card = app.results_card();
    draw_dock_actions(app, frame, dock, card);
    let count = places_count(places);
    let count_w = frame.measure(Font::ui(app.fonts.ui_small), &count);
    let count_x = dock.copy_all.x - 10.0 - count_w;
    ui_text_small(frame, app, count_x, row, &count, app.palette.text_dim, row);
    let clip = Rect::new(row.x, row.y, (count_x - 16.0 - row.x).max(0.0), row.h);
    draw_title(app, frame, row, places, clip);
}

/// 在 `area` 中居中绘制没有结果时的提示：没有查询时是一句说明和几个按键，查过没有匹配时是
/// 「没有匹配」，搜索途中和查询有误时不绘制。列出的书签都已移除时是「此工作区中暂无书签」。
/// `dialog` 为真时按键中有「在底部显示」。
fn draw_empty(app: &App, frame: &mut Frame<'_>, area: Rect, dialog: bool) {
    use winc_keymap::{KeyCode, Mods, Os, Stroke};
    let p = &*app.palette;
    let d = &app.search_dialog;
    let searching = d.engine.is_running() || d.due.is_some();
    // 查询有误时标题行已经显示错误，这里不再说「没有匹配」。
    let failed = d.engine.error().is_some();
    let message = if d.pinned.is_some() {
        t!("editor-bookmark-none-workspace")
    } else if d.query.text().is_empty() {
        t!("workspace-search-empty")
    } else if !searching && !failed && d.engine.remote_failed() {
        t!("workspace-search-remote-failed")
    } else if !searching && !failed {
        t!("editor-places-no-match")
    } else {
        return;
    };
    let hints = d.pinned.is_none() && d.query.text().is_empty();
    let line_h = 24.0;
    let block_h = if hints { line_h * 2.0 + 8.0 } else { line_h };
    let top = (area.y + (area.h - block_h) / 2.0).round();
    let row = Rect::new(area.x, top, area.w, line_h);
    let w = frame.measure(Font::ui(app.fonts.ui), message);
    ui_text(
        frame,
        app,
        (area.x + (area.w - w) / 2.0).round(),
        row,
        message,
        p.text_dim,
        area,
    );
    if !hints {
        return;
    }

    // 第二行：按键和它的作用，键帽与开始页上的相同。
    let primary = if cfg!(target_os = "macos") {
        Mods::META
    } else {
        Mods::CTRL
    };
    let key = |key, mods| Stroke { key, mods }.label(Os::CURRENT);
    let up_down = format!(
        "{}{}",
        key(KeyCode::Up, Mods::NONE),
        key(KeyCode::Down, Mods::NONE)
    );
    let mut items = vec![
        (up_down, t!("workspace-search-hint-select")),
        (
            key(KeyCode::Enter, Mods::NONE),
            t!("workspace-search-hint-open"),
        ),
    ];
    if dialog {
        items.push((key(KeyCode::Enter, primary), dock_name(app)));
    }
    let size = app.fonts.ui_small;
    let widths: Vec<(f32, f32)> = (items.iter())
        .map(|(k, label)| {
            (
                frame.measure(Font::ui(size), k) + 12.0,
                frame.measure(Font::ui(size), label),
            )
        })
        .collect();
    let total =
        widths.iter().map(|(k, l)| k + 6.0 + l).sum::<f32>() + 20.0 * (items.len() - 1) as f32;
    let row = Rect::new(area.x, row.bottom() + 8.0, area.w, line_h);
    let mut x = (area.x + (area.w - total) / 2.0).round();
    for ((k, label), (key_w, label_w)) in items.iter().zip(widths) {
        let chip = Rect::new(x, (row.y + (row.h - 20.0) / 2.0).round(), key_w, 20.0);
        frame.rect_clipped(chip, RADIUS_ROW, p.selected_inactive, area);
        ui_text_small(frame, app, chip.x + 6.0, chip, k, p.text_muted, area);
        x = chip.right() + 6.0;
        ui_text_small(frame, app, x, row, label, p.text_dim, area);
        x += label_w + 20.0;
    }
}

/// 返回底栏的结果统计和颜色：「3 个文件中有 12 个结果」，或搜索中、出错的状态。
fn summary(app: &App) -> (String, Color) {
    let p = &*app.palette;
    let d = &app.search_dialog;
    let engine = &d.engine;
    let pending = d.due.is_some();
    if let Some(error) = engine.error().filter(|_| !pending) {
        return (error.to_owned(), p.error);
    }
    if d.query.text().is_empty() {
        return (String::new(), p.text_dim);
    }
    let searching = engine.is_running() || pending;
    if searching && engine.total() == 0 {
        // 总文件数估算不出来，给不了百分比和当前文件名；记录开关打开时报已经扫过的文件数（见
        // `ProjectSearch::scanned`），关着时与改动前一样只说「正在搜索…」（红线：关开关时路径
        // 零改动）。
        if app.search_records_on()
            && let Some(scanned) = engine.scanned()
        {
            return (
                t!("workspace-search-searching-scanned", scanned = scanned),
                p.text_dim,
            );
        }
        return (t!("workspace-search-searching").to_owned(), p.text_dim);
    }
    let more = if engine.is_truncated() || engine.gave_up() || engine.remote_failed() {
        "+"
    } else {
        ""
    };
    let (files, total) = (engine.results.len(), engine.total());
    let text = if searching {
        t!(
            "workspace-search-summary-searching",
            files = files,
            total = total,
            more = more
        )
    } else {
        t!(
            "workspace-search-summary",
            files = files,
            total = total,
            more = more
        )
    };
    (text, p.text_muted)
}

/// 在预览区 `area` 中绘制选中处周围的几行：左侧是行号，选中的一行铺底色、匹配铺琥珀色底；
/// 返回代码区域的几何，横向滚动和滑块用（见 [`SearchPreview`]）。
///
/// `at` 是选中行与首行的行号，均从 0 起。`len` 是匹配的字符数。
/// 各行共用横向滚动位置，首次绘制时使选中行的匹配可见。
fn draw_context(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    (at, first): (usize, usize),
    (lines, tokens): (&[String], &[Vec<Token>]),
    (place, len): (&Place, Option<usize>),
) -> SearchPreview {
    let p = &*app.palette;
    let line_h = app.fonts.line_height;
    let top = area.y + PREVIEW_PAD;
    // 取来的行可能多于这里放得下的行数：从中取一段，让选中的一行在完整露出的几行里居中；同
    // 编辑区一样，最后一行放不下时露出一部分（由调用方裁掉），底下不留成段的空白。
    let room = (area.h - 2.0 * PREVIEW_PAD) / line_h;
    let (whole, fit) = (
        room.floor().max(1.0) as usize,
        room.ceil().max(1.0) as usize,
    );
    let skip = (at.saturating_sub(first))
        .saturating_sub(whole / 2)
        .min(lines.len().saturating_sub(whole));
    let lines = &lines[..lines.len().min(skip + fit)];
    let (first, lines) = (first + skip, &lines[skip..]);
    let (size, cell) = (app.fonts.code, app.metrics.cell);
    let digits = (first + lines.len()).max(1).to_string().len();
    // 行号等宽、靠右；代码与列表中的文件名对齐，行号太宽时右移。
    let code_x = (area.x + PICKER_TEXT_X).max(area.x + 24.0 + digits as f32 * cell);
    let gutter = code_x - 12.0;
    let code = Rect::new(
        code_x,
        area.y,
        (area.right() - 12.0 - code_x).max(0.0),
        area.h,
    );
    // 最长的一行刚好露出时的滚动量；行尾多留一格。各行的 Tab 按 4 格计，同绘制。
    let cells = |text: &str| {
        app.metrics.text_x(0.0).x(winc_core::text::text_units(
            text.replace('\t', "    ").chars(),
            0,
            winc_core::text::CellRule::plain(4).with_advance(app.metrics.advance),
        ))
    };
    let widest = lines.iter().map(|text| cells(text)).fold(0.0, f32::max);
    let max = (widest + cell - code.w).max(0.0);
    // 没有滚过时露出选中行的匹配：匹配的末尾超出时，让它停在右边缘之内四格处。
    let shown = (at.checked_sub(first)).and_then(|k| lines.get(k));
    let mark = shown.and_then(|text| line_marks(text, place, len).into_iter().next());
    let auto = match (shown, mark) {
        (Some(text), Some(mark)) => {
            let end: String = text.replace('\t', "    ").chars().take(mark.end).collect();
            (cells(&end) + 4.0 * cell - code.w).max(0.0)
        }
        _ => 0.0,
    };
    let scroll = app.search_dialog.preview_x.unwrap_or(auto).clamp(0.0, max);
    let (ascent, descent) = (app.metrics.mono.ascent, app.metrics.mono.descent);
    for (k, text) in lines.iter().enumerate() {
        let n = first + k;
        let row = Rect::new(area.x, top + k as f32 * line_h, area.w, line_h);
        let current = n == at;
        if current {
            frame.rect_clipped(row.inset(6.0, 0.0), RADIUS_ROW, p.selected_inactive, area);
        }
        let number = (n + 1).to_string();
        let x = gutter - number.len() as f32 * cell;
        let baseline = (row.y + (row.h - (ascent + descent)) / 2.0 + ascent).round();
        let color = if current { p.text_muted } else { p.text_dim };
        frame.text(Font::mono(size), (x, baseline), &number, color, area);
        let marks = if current {
            line_marks(text, place, len)
        } else {
            Vec::new()
        };
        let line = Place {
            path: place.path.clone(),
            relative: place.relative.clone(),
            line: n,
            col: None,
            protocol_range: None,
            preview: text.replace('\t', "    "),
            marks,
        };
        let row_code = Rect::new(code.x, row.y, code.w, row.h);
        let mut tabs = text
            .chars()
            .enumerate()
            .filter_map(|(col, ch)| (ch == '\t').then_some(col))
            .peekable();
        let mut extra = 0;
        let mut shown = |col| {
            while tabs.next_if(|&tab| tab < col).is_some() {
                extra += 3;
            }
            col + extra
        };
        let spans: Vec<_> = tokens[skip + k]
            .iter()
            .map(|token| Token {
                start: shown(token.start),
                end: shown(token.end),
                kind: token.kind,
            })
            .collect();
        frame.within(area, |frame| {
            draw_code_from(app, frame, &line, (row_code, Some(scroll)), 1.0, &spans)
        });
    }
    SearchPreview {
        area: code,
        scroll,
        max,
    }
}

/// 在预览区的底边绘制代码的横向滑块：样式与其他滚动条相同，平时隐藏，滚动时显示。
fn draw_preview_bar(app: &mut App, frame: &mut Frame<'_>, preview: SearchPreview) {
    let track = preview.area;
    let thumb = winc_layout::hscrollbar_thumb(track, preview.scroll, track.w + preview.max);
    let owner = app.search_dialog.selected as u64;
    let look = app.scrollbar_look(
        ScrollArea::SearchPreview,
        owner,
        preview.scroll,
        thumb.map(|_| track),
    );
    if let Some(thumb) = thumb {
        crate::view::draw_thumb(frame, &app.palette, thumb, look);
    }
    app.hits.search_preview = Some(preview);
}

/// 选中处的匹配在预览的一行 `text`（整行原文）里的范围（字符偏移，制表符按换成的四个空格算）。
///
/// 知道匹配在整行里的列（`place.col`）和长度时按它算：列表里的文字去掉了行首空白、过长时截去
/// 了两端，其中的范围不能直接用。不知道时按列表里的范围加上缩进。
fn line_marks(text: &str, place: &Place, len: Option<usize>) -> Vec<std::ops::Range<usize>> {
    // 第 `col` 个字符之前的制表符各多占三格。
    let shown = |col: usize| col + 3 * text.chars().take(col).filter(|&c| c == '\t').count();
    if let (Some(col), Some(len)) = (place.col, len) {
        return std::iter::once(shown(col)..shown(col + len)).collect();
    }
    let indent = text.chars().take_while(|c| c.is_whitespace()).count();
    let shift = |r: &std::ops::Range<usize>| r.start + indent..r.end + indent;
    place.marks.iter().map(shift).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 回归：长行在列表里截去了开头（「…」之后才是匹配），预览按整行里的列标出匹配，不按列表
    /// 里截过的位置；匹配之前的制表符各多占三格。
    #[test]
    fn the_preview_marks_the_match_in_the_whole_line() {
        let text = "\t<!-- What does this change, and why? Link the issue, for example \"Fixes #123\". -->";
        let col = text.find("123").unwrap();
        let place = Place {
            path: "a.md".into(),
            relative: "a.md".into(),
            line: 5,
            col: Some(col),
            protocol_range: None,
            preview: "…ue, for example \"Fixes #123\". -->".into(),
            marks: std::iter::once(25..28).collect(),
        };
        let marks = line_marks(text, &place, Some(3));
        let shown = text.replace('\t', "    ");
        let found: String = shown.chars().skip(marks[0].start).take(3).collect();
        assert_eq!(found, "123");
    }
}
