//! Incremental UI rendering for P0 Agent features:
//! - P0-1: Revert / Revert All buttons in the Changes tab
//! - P0-2: Plan mode toggle & Review target menu
//! - P0-4: History search filter (with clear button), inline session rename, and Fork/Rename/Archive actions
//! - P0-5: Multi-file attachment chips (with Auto-context pill and overflow badge) & multi-image strip

use winc_agent::ReviewTarget;

use super::*;

pub(super) const IMAGE_THUMB: f32 = 44.0;

/// Draws the horizontal thumbnail strip for all attached composer images.
pub(super) fn draw_images_strip(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    area: Rect,
    clip: Rect,
) {
    if panel.images.is_empty() || area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let p = app.palette;
    let (mx, my) = app.mouse();
    let size = area.h.min(IMAGE_THUMB);
    let mut x = area.x;
    for (index, image) in panel.images.iter().enumerate() {
        if x + size > area.right() + 1.0 {
            break;
        }
        let preview = Rect::new(x, area.y, size, size);
        let pixels = &image.preview;
        let scale = size / pixels.width.max(pixels.height).max(1) as f32;
        let width = pixels.width as f32 * scale;
        let height = pixels.height as f32 * scale;
        let fit = Rect::new(
            preview.x + (preview.w - width) / 2.0,
            preview.y + (preview.h - height) / 2.0,
            width,
            height,
        );
        surface(frame, preview, p.editor_bg, p.border, RADIUS_ROW, clip);
        frame.pixels_scaled(fit, pixels.width, pixels.height, &pixels.rgba, preview);
        let close_size = size.min(18.0);
        let remove = Rect::new(preview.right() - close_size, preview.y, close_size, close_size);
        surface(frame, remove, p.group_bg, p.border, RADIUS_ROW, clip);
        draw_button(
            frame,
            p,
            remove,
            clip,
            app.cursor_inside() && remove.contains(mx, my),
            false,
        );
        icons::close(frame, center(remove), 8.0, p.text, remove);
        panel.hits.push((remove, Hit::RemoveImage(index)));
        x += size + BUTTON_GAP;
    }
}

/// Draws the Auto-context toggle pill and removable attachment chips for attached files/selections.
pub(super) fn draw_attachments_strip(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    area: Rect,
    auto_chip: Option<(&str, bool)>,
) {
    if (panel.attachments.is_empty() && auto_chip.is_none()) || area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let p = app.palette;
    let (mx, my) = app.mouse();
    let mut x = area.x;

    if let Some((auto_label, auto_on)) = auto_chip {
        let remaining = (area.right() - x).max(0.0);
        let text_w = frame
            .measure(FontKind::Ui, app.fonts.ui_small, auto_label)
            .ceil();
        let max_auto = if panel.attachments.is_empty() {
            remaining
        } else {
            remaining.min((area.w * 0.45).max(58.0))
        };
        let pill_w = (text_w + 14.0).min(max_auto);
        if pill_w >= 28.0 {
            let pill = Rect::new(x, area.y, pill_w, area.h);
            draw_button(
                frame,
                p,
                pill,
                area,
                app.cursor_inside() && pill.contains(mx, my),
                auto_on,
            );
            let inner = pill.inset(7.0, 0.0);
            let shown = ellipsize(frame, auto_label, app.fonts.ui_small, inner.w);
            ui_text_small(
                frame,
                app,
                inner.x,
                inner,
                &shown,
                if auto_on { p.text } else { p.text_muted },
                inner,
            );
            panel.hits.push((pill, Hit::ToggleAutoContext));
            x = pill.right() + BUTTON_GAP;
        }
    }

    let count = panel.attachments.len();
    for (index, attached) in panel.attachments.iter().enumerate() {
        let remaining = (area.right() - x).max(0.0);
        if remaining < 24.0 {
            break;
        }
        let more_count = count - index;
        let reserve = if index + 1 < count { 34.0 } else { 0.0 };
        let cap = (remaining - reserve).max(0.0);
        if cap < 42.0 {
            let badge_text = format!("+{more_count}");
            let badge_w = (frame
                .measure(FontKind::Ui, app.fonts.ui_small, &badge_text)
                .ceil()
                + 12.0)
                .min(remaining);
            if badge_w >= 24.0 {
                let badge = Rect::new(x, area.y, badge_w, area.h);
                surface(frame, badge, p.editor_bg, p.border, RADIUS_ROW, area);
                ui_text_small(
                    frame,
                    app,
                    badge.x + 6.0,
                    badge,
                    &badge_text,
                    p.text_muted,
                    badge,
                );
            }
            break;
        }

        let label = attached.label_with_disambiguation(&panel.attachments);
        let text_w = frame
            .measure(FontKind::Ui, app.fonts.ui_small, &label)
            .ceil();
        let max_chip = if count == 1 && auto_chip.is_none() {
            cap
        } else {
            cap.min((area.w * 0.55).max(88.0))
        };
        let close_w = 18.0;
        let chip_w = (text_w + close_w + 14.0).min(max_chip);
        let chip = Rect::new(x, area.y, chip_w, area.h);
        surface(frame, chip, p.editor_bg, p.border, RADIUS_ROW, area);
        let close = Rect::new(chip.right() - close_w, chip.y, close_w, chip.h);
        draw_button(
            frame,
            p,
            close,
            chip,
            app.cursor_inside() && close.contains(mx, my),
            false,
        );
        icons::close(frame, center(close), 7.5, p.text_muted, close);
        panel.hits.push((close, Hit::Detach(index)));

        let text_rect = Rect::new(
            chip.x + 6.0,
            chip.y,
            (close.x - chip.x - 8.0).max(0.0),
            chip.h,
        );
        let shown = ellipsize(frame, &label, app.fonts.ui_small, text_rect.w);
        ui_text_small(
            frame,
            app,
            text_rect.x,
            text_rect,
            &shown,
            p.text_muted,
            text_rect,
        );
        x = chip.right() + BUTTON_GAP;
    }
}

/// Draws the code review target popup anchored above the Review button.
pub(super) fn draw_review_menu(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    body: Rect,
    button: Rect,
) {
    let p = app.palette;
    let mut items: Vec<(String, String, ReviewTarget)> = vec![(
        t!("agent-review-uncommitted").to_owned(),
        t!("agent-review-uncommitted-detail").to_owned(),
        ReviewTarget::UncommittedChanges,
    )];
    for branch in app.agent_review_branches(panel) {
        let title = t!("agent-review-branch", branch = branch.as_str());
        let detail = t!("agent-review-branch-detail", branch = branch.as_str());
        items.push((title, detail, ReviewTarget::BaseBranch(branch)));
    }
    let count = items.len() as f32;
    let width = body.w.min(340.0);
    let bottom = button.y - BUTTON_GAP;
    let row_h = ((bottom - body.y - 2.0 * BUTTON_GAP) / count).clamp(0.0, 43.0);
    if row_h < 16.0 {
        return;
    }
    let menu_h = count * row_h + 2.0 * BUTTON_GAP;
    let x = (button.right() - width).clamp(body.x, (body.right() - width).max(body.x));
    let menu = Rect::new(x, bottom - menu_h, width, menu_h);
    surface(frame, menu, p.popup_bg, p.border, RADIUS_ROW + 4.0, body);
    let (mx, my) = app.mouse();
    for (index, (title, detail, target)) in items.into_iter().enumerate() {
        let row = Rect::new(
            menu.x + BUTTON_GAP,
            menu.y + BUTTON_GAP + index as f32 * row_h,
            (menu.w - 2.0 * BUTTON_GAP).max(0.0),
            row_h,
        );
        draw_button(
            frame,
            p,
            row,
            menu,
            app.cursor_inside() && row.contains(mx, my),
            false,
        );
        let text = row.inset(SIDEBAR_GAP, 0.0);
        let has_detail = row_h >= 36.0 && !detail.is_empty();
        let title_rect = Rect::new(text.x, text.y, text.w, if has_detail { 21.0 } else { row_h });
        let shown = ellipsize(frame, &title, app.fonts.ui, title_rect.w);
        ui_text(frame, app, title_rect.x, title_rect, &shown, p.text, row);
        if has_detail {
            let sub = Rect::new(
                text.x,
                title_rect.bottom(),
                text.w,
                row.bottom() - title_rect.bottom(),
            );
            let shown_detail = ellipsize(frame, &detail, app.fonts.ui_small, sub.w);
            ui_text_small(frame, app, sub.x, sub, &shown_detail, p.text_muted, row);
        }
        panel.hits.push((row, Hit::StartReview(target)));
    }
}

/// Draws the Changes tab with per-file Diff + Revert buttons and a top Review / Revert All bar.
pub(super) fn draw_changes_tab(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    area: Rect,
) {
    let Some(changes) = panel.changes().filter(|changes| !changes.is_empty()) else {
        let row = Rect::new(area.x, area.y, area.w, ROW);
        ui_text(
            frame,
            app,
            row.x,
            row,
            t!("agent-change-empty"),
            app.palette.text_muted,
            area,
        );
        panel.viewport = area;
        panel.max_scroll = 0.0;
        return;
    };

    let busy = panel.busy();
    let has_review = panel.has_review_control();
    let can_review = panel.can_review();
    let mut hits = Vec::new();
    let header_h = BUTTON_SMALL + SIDEBAR_LIST_GAP;
    let header = Rect::new(area.x, area.y, area.w, BUTTON_SMALL);
    let list_area = Rect::new(
        area.x,
        area.y + header_h,
        area.w,
        (area.h - header_h).max(0.0),
    );

    let revert_all_label = t!("agent-revert-all");
    let revert_all_w = button_width(app, frame, revert_all_label).min(header.w);
    let revert_all_rect = Rect::new(
        header.right() - revert_all_w,
        header.y,
        revert_all_w,
        header.h,
    );
    let review_label = t!("agent-review");
    let review_w = if has_review {
        button_width(app, frame, review_label)
            .min((revert_all_rect.x - header.x - BUTTON_GAP).max(0.0))
    } else {
        0.0
    };
    let review_rect = Rect::new(
        revert_all_rect.x - BUTTON_GAP - review_w,
        header.y,
        review_w,
        header.h,
    );
    let left_end = if has_review && review_w > 0.0 {
        review_rect.x
    } else {
        revert_all_rect.x
    };
    let count_text = t!("agent-changes-count", count = changes.len());
    let count_rect = Rect::new(
        header.x + 4.0,
        header.y,
        (left_end - header.x - SIDEBAR_GAP).max(0.0),
        header.h,
    );
    ui_text_small(
        frame,
        app,
        count_rect.x,
        count_rect,
        &count_text,
        app.palette.text_muted,
        count_rect,
    );

    {
        let mut actions = Actions {
            app,
            frame,
            hits: &mut hits,
        };
        if has_review && review_w > 0.0 {
            actions.button(
                review_rect,
                review_label,
                Hit::StartReview(ReviewTarget::UncommittedChanges),
                false,
                can_review,
            );
        }
        actions.button(
            revert_all_rect,
            revert_all_label,
            Hit::RevertAll,
            false,
            !busy,
        );
    }

    let stride = ROW * 2.0 + 5.0;
    let max = (changes.len() as f32 * stride - list_area.h).max(0.0);
    let scroll = panel.scroll.min(max);
    let start = (scroll / stride) as usize;
    let diff_label = t!("agent-diff");
    let revert_label = t!("agent-revert");
    let diff_w = button_width(app, frame, diff_label).clamp(48.0, 68.0);
    let revert_w = button_width(app, frame, revert_label).clamp(52.0, 74.0);
    let mut actions = Actions {
        app,
        frame,
        hits: &mut hits,
    };
    for (index, (path, change)) in changes.iter().enumerate().skip(start) {
        let y = list_area.y + index as f32 * stride - scroll;
        if y >= list_area.bottom() {
            break;
        }
        let link = Link::from_path(path.clone());
        let label = panel
            .root
            .as_deref()
            .and_then(|root| path.strip_prefix(root).ok())
            .unwrap_or(path)
            .display()
            .to_string();
        let revert_rect =
            Rect::new(list_area.right() - revert_w, y, revert_w, ROW).intersect(list_area);
        let diff_rect = Rect::new(
            list_area.right() - revert_w - BUTTON_GAP - diff_w,
            y,
            diff_w,
            ROW,
        )
        .intersect(list_area);
        let open_w = (list_area.w - revert_w - diff_w - 2.0 * BUTTON_GAP - 4.0).max(0.0);
        let open = Rect::new(list_area.x, y, open_w, ROW).intersect(list_area);

        actions.button(open, &label, Hit::Open(link.clone(), false), false, true);
        actions.button(diff_rect, diff_label, Hit::Open(link, true), false, true);
        actions.button(
            revert_rect,
            revert_label,
            Hit::RevertFile(path.clone()),
            false,
            !busy,
        );

        let row = Rect::new(list_area.x + 5.0, y + ROW, list_area.w - 5.0, ROW);
        let tag = if change.reported {
            t!("agent-change-reported")
        } else {
            t!("agent-change-observed")
        };
        let tag = change.stat.map_or_else(
            || tag.to_owned(),
            |stat| format!("{tag}   +{} −{}", stat.added, stat.removed),
        );
        ui_text(
            actions.frame,
            app,
            row.x,
            row,
            &tag,
            app.palette.text_muted,
            list_area,
        );
    }
    panel.hits.extend(hits);
    panel.viewport = list_area;
    panel.max_scroll = max;
    panel.scroll = scroll;
}

/// Draws the History tab with search filtering, inline session rename, and Fork/Rename/Archive actions.
pub(super) fn draw_history_tab(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    area: Rect,
) {
    let p = app.palette;
    let search_h = TREE_ROW + 4.0;
    let search_box = Rect::new(area.x, area.y, area.w, search_h);
    let search_focused = app.focus == Focus::Agent
        && panel.history_ui.filter_focused
        && panel.history_ui.renaming.is_none();
    surface(
        frame,
        search_box,
        p.group_bg,
        if search_focused {
            p.accent.alpha(0.75)
        } else {
            p.border
        },
        RADIUS_ROW + 2.0,
        area,
    );
    let has_filter_text = !panel.history_ui.filter.text().is_empty();
    let clear_w = if has_filter_text { 20.0 } else { 0.0 };
    let search_inner = Rect::new(
        search_box.x + 8.0,
        search_box.y + 2.0,
        (search_box.w - 16.0 - clear_w).max(0.0),
        (search_box.h - 4.0).max(0.0),
    )
    .intersect(area);
    let search_cursor = draw_bar_field(
        app,
        frame,
        search_inner,
        &mut panel.history_ui.filter,
        t!("agent-history-search"),
        search_focused,
    );
    if search_focused {
        app.ime.cursor = search_cursor;
    }
    if has_filter_text {
        let (mx, my) = app.mouse();
        let clear = Rect::new(
            search_box.right() - clear_w - 4.0,
            search_box.y + 2.0,
            clear_w,
            (search_box.h - 4.0).max(0.0),
        )
        .intersect(area);
        if clear.w > 0.0 && clear.h > 0.0 {
            draw_button(
                frame,
                p,
                clear,
                area,
                app.cursor_inside() && clear.contains(mx, my),
                false,
            );
            icons::close(frame, center(clear), 8.0, p.text_muted, clear);
            panel.hits.push((clear, Hit::HistorySearchClear));
        }
    }
    panel.hits.push((search_box, Hit::HistorySearchFocus));

    let list_top = search_box.bottom() + SIDEBAR_LIST_GAP;
    let list_area = Rect::new(area.x, list_top, area.w, (area.bottom() - list_top).max(0.0));
    panel.viewport = list_area;

    let selected_id = panel.selected_id().map(str::to_owned);
    let capabilities = panel.capabilities;
    let can_fork = panel.can_fork();
    let sessions: Vec<(String, String, bool, bool)> = panel
        .filtered_history()
        .into_iter()
        .map(|session| {
            let title = if session.title.is_empty() {
                t!("agent-untitled").to_owned()
            } else {
                session.title.replace(['\n', '\r'], " ")
            };
            let is_pending = panel.pending(&session.id);
            let title = if is_pending {
                t!("agent-session-active", name = title.as_str())
            } else {
                title
            };
            let selected = selected_id.as_deref() == Some(session.id.as_str());
            (session.id.clone(), title, selected, is_pending)
        })
        .collect();
    let has_more = panel.more();

    if sessions.is_empty() && !has_more {
        let label: std::borrow::Cow<'static, str> = if has_filter_text {
            std::borrow::Cow::Borrowed(t!("agent-history-no-match"))
        } else if panel.backend != Backend::Codex {
            std::borrow::Cow::Owned(t!(
                "agent-backend-history-empty",
                name = panel.backend.name()
            ))
        } else {
            std::borrow::Cow::Borrowed(t!("agent-history-empty"))
        };
        let row = Rect::new(list_area.x, list_area.y, list_area.w, ROW);
        ui_text(frame, app, row.x, row, &label, p.text_muted, list_area);
        panel.max_scroll = 0.0;
        return;
    }

    let total_rows = sessions.len() + usize::from(has_more);
    let stride = TREE_ROW + BUTTON_GAP;
    panel.max_scroll = (total_rows as f32 * stride - list_area.h).max(0.0);
    panel.scroll = panel.scroll.min(panel.max_scroll);
    let first = (panel.scroll / stride) as usize;
    let (mx, my) = app.mouse();
    let mut hits = Vec::new();
    let mut rename_cursor = None;

    for (index, (id, title, selected, is_pending)) in sessions.into_iter().enumerate().skip(first) {
        let y = list_area.y + index as f32 * stride - panel.scroll;
        if y >= list_area.bottom() {
            break;
        }
        let row = Rect::new(list_area.x, y, list_area.w, TREE_ROW).intersect(list_area);
        if row.h <= 0.0 {
            continue;
        }
        let is_renaming = panel
            .history_ui
            .renaming
            .as_ref()
            .is_some_and(|(renaming_id, _)| renaming_id == &id);
        if is_renaming {
            let focused = app.focus == Focus::Agent;
            surface(
                frame,
                row,
                p.group_bg,
                if focused { p.accent } else { p.border },
                RADIUS_ROW,
                list_area,
            );
            let inner = row.inset(6.0, 1.0).intersect(list_area);
            if let Some((_, ref mut field)) = panel.history_ui.renaming
                && let Some(cursor) =
                    draw_bar_field(app, frame, inner, field, t!("agent-rename-placeholder"), focused)
            {
                rename_cursor = Some(cursor);
            }
            hits.push((row, Hit::HistoryRenameFocus));
            continue;
        }

        let hovered = app.cursor_inside() && row.contains(mx, my);
        let mut right = row.right();
        if hovered {
            let mut row_actions = Actions {
                app,
                frame,
                hits: &mut hits,
            };
            for (shown, enabled, label, hit) in [
                (
                    capabilities.archive,
                    !is_pending,
                    t!("agent-archive"),
                    Hit::ArchiveSession(id.clone()),
                ),
                (
                    capabilities.rename,
                    true,
                    t!("agent-rename"),
                    Hit::StartRenameSession(id.clone()),
                ),
                (
                    can_fork,
                    true,
                    t!("agent-fork"),
                    Hit::ForkSession(id.clone()),
                ),
            ] {
                if !shown {
                    continue;
                }
                let w = button_width(app, row_actions.frame, label)
                    .min((right - row.x - 48.0).max(0.0));
                if w < 24.0 {
                    continue;
                }
                let btn = Rect::new(right - w, row.y, w, row.h);
                row_actions.button(btn, label, hit, false, enabled);
                right = btn.x - BUTTON_GAP;
            }
        }
        let main_rect = Rect::new(row.x, row.y, (right - row.x).max(0.0), row.h);
        let mut actions = Actions {
            app,
            frame,
            hits: &mut hits,
        };
        actions.button(main_rect, &title, Hit::ChooseSession(id), selected, true);
    }

    if has_more {
        let index = total_rows - 1;
        if index >= first {
            let y = list_area.y + index as f32 * stride - panel.scroll;
            if y < list_area.bottom() {
                let row = Rect::new(list_area.x, y, list_area.w, TREE_ROW).intersect(list_area);
                let mut actions = Actions {
                    app,
                    frame,
                    hits: &mut hits,
                };
                actions.button(row, t!("agent-more"), Hit::More, false, true);
            }
        }
    }

    panel.hits.extend(hits);
    if let Some(cursor) = rename_cursor {
        app.ime.cursor = Some(cursor);
    }
}
