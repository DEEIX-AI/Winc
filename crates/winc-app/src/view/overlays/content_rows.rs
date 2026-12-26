//! 快速打开面板中 `%文字` 列出的各处匹配。

use winc_editor::ProjectSearch;

use super::*;

/// 返回输入框右端的文字：结果统计，没有结果时为搜索范围。最多占输入框一行 `bar` 的 40%，放不下时
/// 先截去末尾的「正在搜索…」，总数保持完整。
pub(super) fn content_hint(
    app: &App,
    frame: &mut Frame<'_>,
    (engine, pending): (&ProjectSearch, bool),
    bar: Rect,
) -> String {
    let text = if engine.total() > 0 {
        workspace::search_dialog::search_summary(engine, pending || engine.is_running())
    } else if app.editor.root().is_none() {
        t!("workspace-search-scope-open").to_owned()
    } else {
        t!("workspace-search-scope-project").to_owned()
    };
    truncate_end(frame, &text, app.fonts.ui_small, bar.w * 0.4).into_owned()
}

/// 一处匹配占一行，右侧的路径和行号最多占半行，左侧留给匹配及其上下文。`pending` 为真时列出的
/// 还是改词之前的结果，淡色显示。
pub(super) fn draw_content_rows(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &PickerParts,
    (engine, pending): (&ProjectSearch, bool),
) {
    let picker = &app.overlays.picker;
    let p = &*app.palette;
    let list = parts.list;
    if picker.hits.is_empty() {
        let message = if pending || engine.is_running() {
            t!("workspace-search-searching")
        } else if let Some(error) = engine.error() {
            error
        } else if engine.query().is_none() {
            t!("workspace-search-empty")
        } else if engine.remote_failed() {
            t!("workspace-search-remote-failed")
        } else {
            t!("workspace-search-no-results")
        };
        let row = parts.row(0, 0.0);
        ui_text(
            frame,
            app,
            row.x + PICKER_TEXT_X,
            row,
            message,
            p.text_dim,
            list,
        );
        return;
    }

    let scroll = drawn_scroll(picker.scroll);
    let fade = if pending { STALE_ALPHA } else { 1.0 };
    frame.with_opacity(fade, |frame| {
        for i in parts.visible(scroll, picker.hits.len()) {
            let Some((file, found)) = picker.content_row(i) else {
                continue;
            };
            let row = parts.row(i, scroll);
            let clip = row.intersect(list);
            draw_pick_row(app, frame, row, i, clip);
            let cy = icon_center_y(app, row, app.fonts.ui);
            let name = file.relative.rsplit('/').next().unwrap_or_default();
            draw_file_icon(frame, app, (row.x + PICKER_ICON_X, cy), name, clip);

            let size = app.fonts.ui_small;
            let location = format!("{}:{}", file.relative, found.line + 1);
            let location = shorten_path(frame, &location, size, row.w * 0.5);
            let right = row.right() - 14.0 - frame.measure(Font::ui(size), &location);
            ui_text_small(frame, app, right, row, &location, p.text_dim, clip);

            let span = row.x + PICKER_TEXT_X..right - 16.0;
            workspace::panel::draw_match_preview(app, frame, row, clip, span, found, None);
        }
    });
}
