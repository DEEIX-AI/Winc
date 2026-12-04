//! 绘制底部面板的「书签」标签：标题行（「书签」、文件与数量），下面是左边的书签列表和右边
//! 选中书签周围的几行代码。
//!
//! 列表沿用位置浮窗的行绘制（行号 + 那一行的代码、选中底色、悬停底色），见
//! [`crate::view::editor::places`]；右边的预览与「搜索」标签共用 [`places_draw_context`]，只是
//! 书签没有要高亮的匹配。

use winc_i18n::t;

use super::*;
use crate::app::workspace::bookmark_dock::BookmarkDockPart;
use crate::app::workspace::search_dialog::PREVIEW_PAD;
use crate::app::{Hover, PICKER_ICON_X, PICKER_PAD, PICKER_ROW, PICKER_TEXT_X};
use crate::view::editor::places::{PlacesView, draw_rows};
use crate::view::workspace::search_dialog::draw_context as places_draw_context;

/// 绘制底部面板的「书签」标签。
pub(in crate::view) fn draw_dock(app: &mut App, frame: &mut Frame<'_>) {
    let Some(parts) = app.bookmark_dock_parts() else {
        return;
    };
    // 预览要读文件（要 `&mut`），先取出来再借其余的状态。
    let context = app.bookmark_dock_context();
    let p = &*app.palette;
    let card = app.layout.terminal;
    let bar = parts.header;

    // 标题行：「书签」、当前文件的相对路径，右端是数量（与位置浮窗的标题行同一套排法）。
    let places = app.bookmark_dock.places.as_ref();
    let count = places.map_or(0, |places| places.items.len());
    let count = t!("editor-places-bookmarks-count", count = count);
    let count_w = frame.measure(Font::ui(app.fonts.ui_small), &count);
    let count_x = bar.right() - PICKER_ICON_X - count_w;
    ui_text_small(frame, app, count_x, bar, &count, p.text_dim, bar);

    let clip = Rect::new(bar.x, bar.y, (count_x - 16.0 - bar.x).max(0.0), bar.h);
    let mut x = bar.x + PICKER_TEXT_X;
    let title = t!("editor-places-bookmarks");
    x = ui_text(frame, app, x, bar, title, p.text, clip);
    if let Some(origin) = places.map(|places| places.origin.as_str()) {
        let room = (clip.right() - x - 10.0).max(0.0);
        if room > 24.0 {
            let origin = ellipsize(frame, origin, app.fonts.ui_small, room);
            ui_text_small(frame, app, x + 10.0, bar, &origin, p.text_dim, clip);
        }
    }
    let line = Rect::new(card.x, bar.bottom(), card.w, 1.0);
    frame.rect_clipped(line, 0.0, p.separator, card);

    let list = parts.list.list;
    let Some(places) = places.filter(|_| !app.bookmark_dock.hits.is_empty()) else {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let x = list.x + PICKER_TEXT_X;
        let message = t!("editor-bookmark-none");
        ui_text(frame, app, x, row, message, p.text_dim, list);
        return;
    };
    let hovered = match app.pointer.hover {
        Hover::BookmarkDock(BookmarkDockPart::Row(i)) => Some(i),
        _ => None,
    };
    let view = PlacesView::of(
        places,
        &app.bookmark_dock.hits,
        app.bookmark_dock.selected,
        hovered,
        app.bookmark_dock.scroll,
    );
    frame.within(list, |frame| draw_rows(app, frame, &parts.list, &view));

    // 右边：选中书签周围的几行，第一行与列表的第一行齐平。
    let divider = Rect::new(parts.preview.x, parts.preview.y, 1.0, parts.preview.h);
    frame.rect_clipped(divider, 0.0, p.separator, card);
    let (Some(place), Some((at, first, lines, state))) =
        (places.items.get(app.bookmark_dock.selected), context)
    else {
        return;
    };
    let lead = PICKER_PAD + (PICKER_ROW - app.fonts.line_height) / 2.0;
    let area = Rect::new(
        parts.preview.x + 1.0,
        parts.preview.y + lead - PREVIEW_PAD,
        (parts.preview.w - 1.0).max(0.0),
        (parts.preview.h - lead).max(0.0),
    );
    frame.within(parts.preview, |frame| {
        // 书签没有要高亮的匹配：`len` 给 `None`，按整行的底色标出选中的一行。
        let _ = places_draw_context(
            app,
            frame,
            area,
            (at, first),
            (lines.as_slice(), state),
            (place, None),
            None,
        );
    });
}
