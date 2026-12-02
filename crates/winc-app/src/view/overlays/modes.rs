//! 快速打开面板的前缀模式行绘制：纯跳行（`:` / `::`）、工作区符号（`#`）、快速文本搜索（`%`）、
//! 已打开标签（`edt `）与前缀帮助（`?`）。

use super::*;

/// 绘制纯跳行模式（`:` / `::`）的说明行。
pub(super) fn draw_goto_only_row(app: &App, frame: &mut Frame<'_>, list: Rect) {
    use winc_editor::goto::TargetPos;
    let p = &*app.palette;
    let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
    let message = if app.editor.active.is_none() {
        t!("workspace-no-open-file").to_owned()
    } else {
        match app.overlays.picker.goto {
            Some(TargetPos::Offset(offset)) => {
                t!("workspace-picker-goto-offset", offset = offset.to_string())
            }
            Some(TargetPos::LineCol {
                line,
                end_line: Some(end),
                ..
            }) if end as i64 != line => t!(
                "workspace-picker-goto-range",
                start = line.to_string(),
                end = end.to_string()
            ),
            Some(TargetPos::LineCol {
                line,
                col: Some(col),
                ..
            }) => t!(
                "workspace-picker-goto-line-column",
                line = line.to_string(),
                column = col.to_string()
            ),
            Some(TargetPos::LineCol {
                line, col: None, ..
            }) => t!("workspace-picker-goto-line", line = line.to_string()),
            None => t!("workspace-picker-goto-hint").to_owned(),
        }
    };
    ui_text(
        frame,
        app,
        list.x + PICKER_TEXT_X,
        row,
        &message,
        p.text_dim,
        list,
    );
}

/// 绘制 `#` 工作区符号列表。
pub(super) fn draw_workspace_symbol_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &*app.palette;
    let list = parts.list;
    let ws = &app.overlays.picker.workspace_symbols;
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let message = if ws.is_loading() || (!ws.ready && app.editor.root().is_some()) {
            t!("workspace-picker-workspace-symbols-loading")
        } else {
            t!("workspace-picker-no-matching-workspace-symbols")
        };
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            message,
            p.text_dim,
            list,
        );
        return;
    }
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(symbol) = ws.items.get(app.overlays.picker.hits[i]) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let label = symbol.kind.label();
        let right = row.right() - 14.0 - frame.measure(Font::ui(app.fonts.ui_small), label);
        ui_text_small(frame, app, right, row, label, p.text_dim, clip);

        let room = (right - row.x - PICKER_TEXT_X - 16.0).max(0.0);
        let name = ellipsize(frame, &symbol.name, app.fonts.ui, room);
        let marked = if name.len() == symbol.name.len() {
            app.workspace_symbol_matched(&name)
        } else {
            Vec::new()
        };
        let at = (row.x + PICKER_TEXT_X, row);
        let x = marked_label(frame, app, app.fonts.ui, at, &name, &marked, p.text, clip);
        let room = (right - x - 8.0 - 16.0).max(0.0);
        if room > 20.0 {
            let loc = format!("{}:{}", symbol.relative, symbol.line + 1);
            let shown = ellipsize(frame, &loc, app.fonts.ui_small, room);
            ui_text_small(frame, app, x + 8.0, row, &shown, p.text_dim, clip);
        }
    }
}

/// 绘制 `%` 快速文本搜索结果列表。
pub(super) fn draw_text_search_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &*app.palette;
    let list = parts.list;
    let hits = app
        .overlays
        .picker
        .text_search
        .as_ref()
        .map(|s| s.hits.as_slice())
        .unwrap_or(&[]);
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let empty_query = app
            .overlays
            .picker
            .input
            .text()
            .strip_prefix('%')
            .map_or("", |r| r.strip_prefix(' ').unwrap_or(r))
            .is_empty();
        let message = if app.editor.root().is_none() {
            t!("workspace-picker-no-folder")
        } else if empty_query {
            t!("workspace-picker-text-search-hint")
        } else if app
            .overlays
            .picker
            .text_search
            .as_ref()
            .is_some_and(|s| s.engine.is_running())
        {
            t!("workspace-picker-text-search-searching")
        } else {
            t!("workspace-picker-no-matching-text")
        };
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            message,
            p.text_dim,
            list,
        );
        return;
    }
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(hit) = hits.get(app.overlays.picker.hits[i]) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let cy = icon_center_y(app, row, app.fonts.ui);
        draw_file_icon(frame, p, (row.x + PICKER_ICON_X, cy), &hit.relative, clip);

        let loc_full = format!("{}:{}", hit.relative, hit.line + 1);
        let content_w = (row.right() - 14.0 - (row.x + PICKER_TEXT_X)).max(0.0);
        let max_loc_w = (content_w * 0.42).max(0.0);
        let loc = shorten_path(frame, &loc_full, app.fonts.ui_small, max_loc_w);
        let loc_w = frame.measure(Font::ui(app.fonts.ui_small), &loc);
        let right = (row.right() - 14.0 - loc_w).max(row.x + PICKER_TEXT_X);
        if max_loc_w > 20.0 {
            ui_text_small(frame, app, right, row, &loc, p.text_dim, clip);
        }

        let room = (right - row.x - PICKER_TEXT_X - 12.0).max(0.0);
        let shown = truncate_end(frame, &hit.preview, app.fonts.ui, room);
        let marks: Vec<usize> = if hit.highlight.start <= hit.highlight.end
            && hit.highlight.end <= hit.preview.len()
            && hit.preview.is_char_boundary(hit.highlight.start)
            && hit.preview.is_char_boundary(hit.highlight.end)
        {
            let start = hit.preview[..hit.highlight.start].chars().count();
            let end = hit.preview[..hit.highlight.end].chars().count();
            let limit = match &shown {
                std::borrow::Cow::Borrowed(_) => usize::MAX,
                std::borrow::Cow::Owned(s) => s
                    .strip_suffix('…')
                    .map_or_else(|| s.chars().count(), |p| p.chars().count()),
            };
            (start.min(limit)..end.min(limit)).collect()
        } else {
            Vec::new()
        };
        let at = (row.x + PICKER_TEXT_X, row);
        marked_label(frame, app, app.fonts.ui, at, &shown, &marks, p.text, clip);
    }
}

/// 绘制 `edt ` / `edt mru ` 已打开编辑器列表。
pub(super) fn draw_editor_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &*app.palette;
    let list = parts.list;
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let message = if app.editor.documents.is_empty() {
            t!("workspace-picker-no-open-editors")
        } else {
            t!("workspace-picker-no-matching-editors")
        };
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            message,
            p.text_dim,
            list,
        );
        return;
    }
    let active_id = app.editor.active().map(|d| d.id);
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(&doc_id) = app.overlays.picker.editors.get(app.overlays.picker.hits[i]) else {
            continue;
        };
        let Some(doc) = app.editor.document(doc_id) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let name = doc.name();
        let cy = icon_center_y(app, row, app.fonts.ui);
        draw_file_icon(frame, p, (row.x + PICKER_ICON_X, cy), &name, clip);

        let mut right = row.right() - 14.0;
        if active_id == Some(doc_id) {
            let label = t!("workspace-picker-active-editor");
            right -= frame.measure(Font::ui(app.fonts.ui_small), label);
            ui_text_small(frame, app, right, row, label, p.accent, clip);
            right -= 12.0;
        }

        let room = (right - row.x - PICKER_TEXT_X).max(0.0);
        let shown = ellipsize(frame, &name, app.fonts.ui, room);
        let marked = match &shown {
            std::borrow::Cow::Borrowed(_) => app.editor_picker_matched(&name),
            std::borrow::Cow::Owned(_) => Vec::new(),
        };
        let at = (row.x + PICKER_TEXT_X, row);
        let x = marked_label(frame, app, app.fonts.ui, at, &shown, &marked, p.text, clip);
        if let Some(path) = doc.path.as_deref() {
            let rel = match app.editor.workspace.as_ref() {
                Some(ws) => ws.labelled_path(path),
                None => path.display().to_string(),
            };
            if let Some((dir, _)) = rel.rsplit_once(['/', '\\']) {
                let room = (right - x - 8.0).max(0.0);
                if room > 20.0 {
                    let shown = ellipsize(frame, dir, app.fonts.ui_small, room);
                    ui_text_small(frame, app, x + 8.0, row, &shown, p.text_dim, clip);
                }
            }
        }
    }
}

/// 绘制 `?` 前缀帮助列表。
pub(super) fn draw_help_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &*app.palette;
    let list = parts.list;
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            t!("workspace-picker-no-matching-commands"),
            p.text_dim,
            list,
        );
        return;
    }
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(entry) =
            crate::app::workspace::picker::HELP_ENTRIES.get(app.overlays.picker.hits[i])
        else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);
        let prefix_x = row.x + PICKER_TEXT_X;
        ui_text(frame, app, prefix_x, row, entry.display, p.accent, clip);
        let desc_x = prefix_x + 76.0;
        let room = (row.right() - 14.0 - desc_x).max(0.0);
        if room > 20.0 {
            let desc = ellipsize(frame, (entry.desc)(), app.fonts.ui, room);
            ui_text(frame, app, desc_x, row, &desc, p.text, clip);
        }
    }
}
