//! Agent permission, workspace, and worktree overlays.

use super::*;

pub(super) fn draw_permissions(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    body: Rect,
    button: Rect,
) {
    const MENU_PADDING: f32 = 4.0;
    const OPTION_GAP: f32 = 3.0;
    const OPTION_VERTICAL_PADDING: f32 = 4.0;
    const OPTION_MAX_HEIGHT: f32 = 46.0;

    let p = app.palette;
    let items: Vec<(String, String, bool, bool, Hit)> = if panel.backend == Backend::Codex {
        [
            (PermissionMode::Ask, t!("agent-permission-ask-detail")),
            (
                PermissionMode::AutoReview,
                t!("agent-permission-auto-detail"),
            ),
            (
                PermissionMode::FullAccess,
                t!("agent-permission-full-detail"),
            ),
        ]
        .into_iter()
        .map(|(mode, description)| {
            (
                permission_label(mode).to_owned(),
                description.to_owned(),
                mode == panel.permissions,
                mode == PermissionMode::FullAccess,
                Hit::SetPermissions(mode),
            )
        })
        .collect()
    } else {
        let current = panel.current_mode().map(|mode| mode.id.as_str());
        panel
            .modes()
            .iter()
            .map(|mode| {
                (
                    mode.name.clone(),
                    mode.description.clone(),
                    current == Some(mode.id.as_str()),
                    false,
                    Hit::SetMode(mode.id.clone()),
                )
            })
            .collect()
    };
    if items.is_empty() {
        return;
    }
    let count = items.len() as f32;
    let width = body.w.min(420.0);
    let bottom = button.y - BUTTON_GAP;
    let gaps = (count - 1.0) * OPTION_GAP;
    let row_h =
        ((bottom - body.y - 2.0 * MENU_PADDING - gaps) / count).clamp(0.0, OPTION_MAX_HEIGHT);
    let menu_h = count * row_h + gaps + 2.0 * MENU_PADDING;
    let menu = Rect::new(body.x, bottom - menu_h, width, menu_h);
    surface(frame, menu, p.popup_bg, p.border, RADIUS_ROW + 4.0, body);
    let (x, y) = app.mouse();
    for (index, (name, description, selected, warning, hit)) in items.into_iter().enumerate() {
        let row = Rect::new(
            menu.x + MENU_PADDING,
            menu.y + MENU_PADDING + index as f32 * (row_h + OPTION_GAP),
            (menu.w - 2.0 * MENU_PADDING).max(0.0),
            row_h,
        );
        draw_button(frame, p, row, menu, row.contains(x, y), selected);
        let text = row.inset(SIDEBAR_GAP, OPTION_VERTICAL_PADDING);
        let has_detail = row_h >= 36.0 && !description.is_empty();
        let title = Rect::new(
            text.x,
            text.y,
            text.w,
            if has_detail { 21.0 } else { row_h },
        );
        let label = if selected {
            format!("✓  {name}")
        } else {
            name
        };
        let label = ellipsize(frame, &label, app.fonts.ui, title.w);
        let color = if warning { p.warning } else { p.text };
        ui_text(frame, app, title.x, title, &label, color, row);
        if has_detail {
            let detail = Rect::new(
                text.x,
                title.bottom(),
                text.w,
                row.bottom() - title.bottom(),
            );
            let description = ellipsize(frame, &description, app.fonts.ui_small, detail.w);
            ui_text_small(
                frame,
                app,
                detail.x,
                detail,
                &description,
                p.text_muted,
                row,
            );
        }
        panel.hits.push((row, hit));
    }
}

pub(super) fn draw_workspace_prompt(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    body: Rect,
) {
    const MAX_ROWS: usize = 6;
    let p = app.palette;
    let width = (body.w - 2.0 * SIDEBAR_GAP).min(420.0);
    if width < 180.0 || body.h < 170.0 {
        return;
    }
    let entries = panel.worktree_entries();
    let can_create = panel.has_git_worktree_control();
    let detail = t!("agent-worktree-prompt-detail");
    let detail_w = (width - 4.0 * SIDEBAR_GAP).max(1.0);
    let detail_lines = wrap_text(detail, detail_w, |text| {
        frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, text)
    });
    let title_h = 22.0;
    let detail_h = detail_lines.len() as f32 * 15.0;
    let header_h = 2.0 * SIDEBAR_GAP + title_h + 4.0 + detail_h;
    let row_h = 34.0;
    let button_h = 30.0;
    let footer_h = button_h + 2.0 * SIDEBAR_GAP;
    let available_rows = ((body.h - header_h - footer_h) / row_h).floor().max(1.0) as usize;
    let total_rows = entries.len() + usize::from(can_create);
    let visible_rows = total_rows.min(available_rows).min(MAX_ROWS);
    let scroll = panel
        .workspace_prompt_scroll()
        .min(total_rows.saturating_sub(visible_rows));
    let height = (header_h + visible_rows as f32 * row_h + footer_h).min(body.h);
    frame.rect(body, p.editor_bg.alpha(0.88));
    let modal = Rect::new(
        body.x + ((body.w - width) * 0.5).max(0.0),
        body.y + ((body.h - height) * 0.5).max(0.0),
        width,
        height,
    );
    surface(frame, modal, p.popup_bg, p.border, RADIUS_ROW + 4.0, body);
    let inner = Rect::new(
        modal.x + 2.0 * SIDEBAR_GAP,
        modal.y + SIDEBAR_GAP,
        (modal.w - 4.0 * SIDEBAR_GAP).max(1.0),
        (modal.h - 2.0 * SIDEBAR_GAP).max(1.0),
    );
    let title = Rect::new(inner.x, inner.y, inner.w, title_h);
    let title_text = t!("agent-worktree-prompt-title");
    ui_text(frame, app, title.x, title, title_text, p.text, title);
    let mut y = title.bottom() + 4.0;
    for line in detail_lines {
        let line_rect = Rect::new(inner.x, y, inner.w, 15.0);
        let line_text = ellipsize(frame, line, app.fonts.ui_small, line_rect.w);
        ui_text_small(
            frame,
            app,
            line_rect.x,
            line_rect,
            &line_text,
            p.text_muted,
            line_rect,
        );
        y += 15.0;
    }
    y = modal.y + header_h;
    let (mx, my) = app.mouse();
    let busy = can_create && panel.worktree_creating;
    for index in scroll..(scroll + visible_rows).min(total_rows) {
        let row = Rect::new(inner.x, y, inner.w, row_h);
        let (name, description, selected, hit) = if index < entries.len() {
            let (name, description, selected, target) = &entries[index];
            (
                name.clone(),
                description.clone(),
                *selected,
                Some(Hit::SelectWorktree(target.clone())),
            )
        } else if can_create {
            let name = if busy {
                t!("agent-worktree-creating").to_owned()
            } else {
                format!("+  {}", t!("agent-worktree-new"))
            };
            (
                name,
                t!("agent-worktree-new-detail").to_owned(),
                false,
                Some(Hit::CreateWorktree),
            )
        } else {
            break;
        };
        let enabled = !busy;
        draw_button(
            frame,
            p,
            row,
            modal,
            enabled && app.cursor_inside() && row.contains(mx, my),
            selected,
        );
        let text = row.inset(SIDEBAR_GAP, 0.0);
        let title_rect = Rect::new(text.x, text.y, text.w, 19.0);
        let label = ellipsize(frame, &name, app.fonts.ui, title_rect.w);
        ui_text(
            frame,
            app,
            title_rect.x,
            title_rect,
            &label,
            if enabled { p.text } else { p.text_dim },
            row,
        );
        let detail_rect = Rect::new(text.x, title_rect.bottom(), text.w, 13.0);
        let detail = ellipsize(frame, &description, app.fonts.ui_small, detail_rect.w);
        ui_text_small(
            frame,
            app,
            detail_rect.x,
            detail_rect,
            &detail,
            p.text_muted,
            row,
        );
        if enabled && let Some(hit) = hit {
            panel.hits.push((row, hit));
        }
        y += row_h;
    }
    let footer_y = modal.bottom() - SIDEBAR_GAP - button_h;
    let cancel_label = t!("common-cancel");
    let confirm_label = t!("agent-worktree-prompt-confirm");
    let cancel_w = button_width(app, frame, cancel_label).max(68.0);
    let confirm_w = button_width(app, frame, confirm_label).max(76.0);
    let gap = SIDEBAR_GAP;
    let confirm = Rect::new(
        modal.right() - 2.0 * SIDEBAR_GAP - confirm_w,
        footer_y,
        confirm_w,
        button_h,
    );
    let cancel = Rect::new(confirm.x - gap - cancel_w, footer_y, cancel_w, button_h);
    let hovered = app.cursor_inside();
    draw_button(
        frame,
        p,
        cancel,
        modal,
        hovered && cancel.contains(mx, my),
        false,
    );
    let cancel_text = ellipsize(frame, cancel_label, app.fonts.ui_small, cancel.w - 18.0);
    ui_text_small(
        frame,
        app,
        cancel.x + 9.0,
        cancel,
        &cancel_text,
        p.text,
        cancel,
    );
    panel.hits.push((cancel, Hit::WorkspacePromptCancel));

    let can_confirm = panel.workspace_prompt_can_confirm() && !busy;
    draw_button(
        frame,
        p,
        confirm,
        modal,
        can_confirm && hovered && confirm.contains(mx, my),
        false,
    );
    let confirm_text = ellipsize(frame, confirm_label, app.fonts.ui_small, confirm.w - 18.0);
    ui_text_small(
        frame,
        app,
        confirm.x + 9.0,
        confirm,
        &confirm_text,
        if can_confirm { p.accent } else { p.text_dim },
        confirm,
    );
    if can_confirm {
        panel.hits.push((confirm, Hit::WorkspacePromptConfirm));
    }
}

pub(super) fn draw_worktrees(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    body: Rect,
    button: Rect,
) {
    let p = app.palette;
    let entries = panel.worktree_entries();
    let create_label = if panel.worktree_creating {
        t!("agent-worktree-creating").to_owned()
    } else {
        format!("+  {}", t!("agent-worktree-new"))
    };
    let create_detail = t!("agent-worktree-new-detail").to_owned();
    let busy = panel.any_active() || panel.worktree_creating;
    let count = (entries.len() + 1) as f32;
    let separator_h = 9.0;
    let width = body.w.min(300.0);
    let bottom = button.y - BUTTON_GAP;
    let row_h = ((bottom - body.y - 2.0 * BUTTON_GAP - separator_h) / count).clamp(0.0, 43.0);
    if row_h < 16.0 {
        return;
    }
    let menu_h = count * row_h + separator_h + 2.0 * BUTTON_GAP;
    let x = (button.right() - width).clamp(body.x, (body.right() - width).max(body.x));
    let menu = Rect::new(x, bottom - menu_h, width, menu_h);
    surface(frame, menu, p.popup_bg, p.border, RADIUS_ROW + 4.0, body);
    let (mx, my) = app.mouse();
    let mut y = menu.y + BUTTON_GAP;
    for (name, detail, selected, target) in entries {
        let row = Rect::new(
            menu.x + BUTTON_GAP,
            y,
            (menu.w - 2.0 * BUTTON_GAP).max(0.0),
            row_h,
        );
        let enabled = !busy || selected;
        draw_button(
            frame,
            p,
            row,
            menu,
            enabled && app.cursor_inside() && row.contains(mx, my),
            selected,
        );
        let text = row.inset(SIDEBAR_GAP, 0.0);
        let has_detail = row_h >= 36.0 && !detail.is_empty();
        let title = Rect::new(
            text.x,
            text.y,
            text.w,
            if has_detail { 21.0 } else { row_h },
        );
        let label = if selected {
            format!("✓  {name}")
        } else {
            name
        };
        let label = ellipsize(frame, &label, app.fonts.ui, title.w);
        let color = if enabled { p.text } else { p.text_dim };
        ui_text(frame, app, title.x, title, &label, color, row);
        if has_detail {
            let sub = Rect::new(
                text.x,
                title.bottom(),
                text.w,
                row.bottom() - title.bottom(),
            );
            let detail = ellipsize(frame, &detail, app.fonts.ui_small, sub.w);
            ui_text_small(frame, app, sub.x, sub, &detail, p.text_muted, row);
        }
        if !busy {
            panel.hits.push((row, Hit::SelectWorktree(target)));
        }
        y += row_h;
    }
    frame.rect_clipped_compat(
        Rect::new(
            menu.x + SIDEBAR_GAP,
            y + (separator_h - 1.0) * 0.5,
            (menu.w - 2.0 * SIDEBAR_GAP).max(0.0),
            1.0,
        ),
        p.border.alpha(0.6),
        0.0,
        menu,
    );
    y += separator_h;
    let row = Rect::new(
        menu.x + BUTTON_GAP,
        y,
        (menu.w - 2.0 * BUTTON_GAP).max(0.0),
        row_h,
    );
    let can_create = !busy;
    draw_button(
        frame,
        p,
        row,
        menu,
        can_create && app.cursor_inside() && row.contains(mx, my),
        false,
    );
    let text = row.inset(SIDEBAR_GAP, 0.0);
    let has_detail = row_h >= 36.0 && !create_detail.is_empty();
    let title = Rect::new(
        text.x,
        text.y,
        text.w,
        if has_detail { 21.0 } else { row_h },
    );
    let label = ellipsize(frame, &create_label, app.fonts.ui, title.w);
    ui_text(
        frame,
        app,
        title.x,
        title,
        &label,
        if can_create { p.accent } else { p.text_dim },
        row,
    );
    if has_detail {
        let sub = Rect::new(
            text.x,
            title.bottom(),
            text.w,
            row.bottom() - title.bottom(),
        );
        let detail = ellipsize(frame, &create_detail, app.fonts.ui_small, sub.w);
        ui_text_small(frame, app, sub.x, sub, &detail, p.text_muted, row);
    }
    if can_create {
        panel.hits.push((row, Hit::CreateWorktree));
    }
}
