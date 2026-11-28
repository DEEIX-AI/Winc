//! Agent composer controls, queue, status, and body layout.

use super::*;

pub(super) fn draw_session_controls(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    rect: Rect,
    label: &str,
) {
    let p = app.palette;
    let enabled = !panel.models().is_empty();
    let (x, y) = app.mouse();
    let space = frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, " ");
    let text = Rect::new(
        rect.x + 4.0,
        rect.y,
        (rect.w - 18.0 - space).max(0.0),
        rect.h,
    );
    let label = ellipsize(frame, label, app.fonts.ui_small, text.w);
    let arrow_x =
        text.x + frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, &label) + space + 6.0;
    let rect = Rect::new(rect.x, rect.y, (arrow_x + 8.0 - rect.x).min(rect.w), rect.h);
    draw_button(frame, p, rect, rect, enabled && rect.contains(x, y), false);
    ui_text_small(
        frame,
        app,
        text.x,
        text,
        &label,
        if enabled { p.text } else { p.text_dim },
        text,
    );
    icons::chevron(
        frame,
        (arrow_x, center(rect).1),
        6.0,
        icons::Direction::Down,
        p.text_muted,
        rect,
    );
    if enabled && rect.w > 0.0 {
        panel.hits.push((rect, Hit::Show(Tab::Models)));
    }
}

pub(super) struct ComposerLayout {
    pub(super) area: Rect,
    pub(super) permission: Rect,
    pub(super) focused: bool,
    pub(super) worktree_button: Option<Rect>,
}

pub(super) fn draw_composer(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    body: Rect,
    top: f32,
    project_matches: bool,
) -> ComposerLayout {
    let p = app.palette;
    let native_controls = panel.backend == Backend::Codex;
    let (x, y) = app.mouse();
    let focused = app.focus == Focus::Agent
        && !panel.elicitation_field_focused()
        && !panel.history_field_focused();
    let has_permissions = panel.has_permission_control();
    let has_models = panel.has_model_control();
    let composer_pad = 10.0;
    let composer_pad_y = 8.0;
    let images_h = if panel.images.is_empty() {
        0.0
    } else {
        p0::IMAGE_THUMB + SIDEBAR_LIST_GAP
    };
    let input_width = (body.w - 2.0 * composer_pad).max(0.0);
    let wrap = wrap_area_field(app, frame, input_width, &mut panel.field, focused);
    let input_h = wrap.lines().clamp(2, 3) as f32 * fields::AREA_LINE;
    let has_attachment = !panel.attachments.is_empty();
    let has_context = has_attachment || panel.standalone;
    let context_h = if has_context {
        BUTTON_SMALL + SIDEBAR_LIST_GAP
    } else {
        0.0
    };
    let composer_h =
        input_h + BUTTON_SMALL + 2.0 * composer_pad_y + SIDEBAR_LIST_GAP + context_h + images_h;
    let composer = Rect::new(body.x, body.bottom() - composer_h, body.w, composer_h);
    let footer = Rect::new(
        composer.x + composer_pad,
        composer.bottom() - BUTTON_SMALL - composer_pad_y,
        (composer.w - 2.0 * composer_pad).max(0.0),
        BUTTON_SMALL,
    );
    let can_send = project_matches && panel.can_send();
    let can_stop = panel.can_stop();
    let send_label = if panel.editing_queue() {
        t!("agent-queue-save")
    } else if can_stop {
        t!("agent-queue-add")
    } else {
        t!("agent-send")
    };
    let send_w = button_width(app, frame, send_label).min(footer.w);
    let send = Rect::new(footer.right() - send_w, footer.y, send_w, footer.h);
    let can_review =
        !panel.standalone || panel.changes().is_some_and(|changes| !changes.is_empty());
    let change_label = if panel.tab == Tab::Changes {
        t!("agent-chat")
    } else {
        t!("agent-changes")
    };
    let change_w =
        button_width(app, frame, change_label).min((send.x - footer.x - BUTTON_GAP).max(0.0));
    let changes = Rect::new(send.x - BUTTON_GAP - change_w, footer.y, change_w, footer.h);
    let permission_label: std::borrow::Cow<'static, str> = if native_controls {
        std::borrow::Cow::Borrowed(permission_label(panel.permissions))
    } else {
        std::borrow::Cow::Owned(
            panel
                .current_mode()
                .map_or_else(String::new, |mode| mode.name.clone()),
        )
    };
    let permission_end = if can_review { changes.x } else { send.x };
    let full_access = native_controls && panel.permissions == PermissionMode::FullAccess;
    let shield_gutter = 15.0;
    let permission_width = if has_permissions {
        button_width(app, frame, &permission_label) + if full_access { shield_gutter } else { 0.0 }
    } else {
        0.0
    };
    let model = panel
        .model()
        .map_or(t!("agent-model"), |model| model.name.as_str());
    let model_text = if native_controls {
        let effort = panel.effort().unwrap_or(t!("agent-effort"));
        format!("{model} {effort}")
    } else if let Some(effort) = panel.effort() {
        format!("{model} {effort}")
    } else {
        model.to_owned()
    };
    let model_w = if has_models {
        (frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, &model_text)
            + frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, " ")
            + 18.0)
            .min((permission_end - footer.x).max(0.0) * 0.55)
    } else {
        0.0
    };
    let model_gap = if has_permissions && has_models {
        BUTTON_GAP
    } else {
        0.0
    };
    let permission_space = (permission_end - footer.x - BUTTON_GAP - model_w - model_gap).max(0.0);
    let permission_w = permission_width.min(permission_space);
    let permission = Rect::new(footer.x, footer.y, permission_w, footer.h);
    let model_x = if permission.w > 0.0 {
        permission.right() + BUTTON_GAP
    } else {
        footer.x
    };
    let model_control = Rect::new(model_x, footer.y, model_w, footer.h);

    let context = Rect::new(footer.x, footer.y - context_h, footer.w, footer.h);
    let context_end = context.right();
    let queue_count = panel.queued().count();
    let queue_content_h = queue_count as f32 * BUTTON;
    let queue_h = (queue_content_h + SIDEBAR_GAP).min((composer.y - top).max(0.0) * 0.35);
    let queue_h = if queue_count > 0 { queue_h } else { 0.0 };
    panel.queue_scroll = panel
        .queue_scroll
        .min((queue_content_h + SIDEBAR_GAP - queue_h).max(0.0));
    let status_bottom = composer.y - STATUS_PAD_Y;
    let (status_top, worktree_button) = draw_status(
        app,
        frame,
        panel,
        Rect::new(
            body.x,
            top + queue_h + STATUS_PAD_Y,
            body.w,
            (status_bottom - top - queue_h - STATUS_PAD_Y).max(0.0),
        ),
        project_matches,
    );
    let queue = Rect::new(body.x, status_top - STATUS_PAD_Y - queue_h, body.w, queue_h);
    panel.queue_viewport = queue;

    let field = Rect::new(
        composer.x + composer_pad,
        composer.y + composer_pad_y + images_h,
        (composer.w - 2.0 * composer_pad).max(0.0),
        input_h,
    );
    let images_area = Rect::new(
        composer.x + composer_pad,
        composer.y + composer_pad_y,
        (composer.w - 2.0 * composer_pad).max(0.0),
        p0::IMAGE_THUMB,
    );
    surface(
        frame,
        composer,
        p.group_bg,
        if focused {
            p.accent.alpha(0.5)
        } else {
            p.border
        },
        RADIUS_ROW + 3.0,
        body,
    );
    if has_models {
        draw_session_controls(app, frame, panel, model_control, &model_text);
    }
    p0::draw_images_strip(app, frame, panel, images_area, composer);
    if queue_count > 0 {
        frame.rect_clipped_compat(queue, p.group_bg, RADIUS_TAB, body);
        let bottom = Rect::new(queue.x, queue.bottom() - RADIUS_TAB, queue.w, RADIUS_TAB);
        frame.rect_clipped_compat(bottom, p.group_bg, 0.0, body);
        let entries: Vec<_> = panel.queued().map(|entry| entry.text.clone()).collect();
        let queue_enabled = !panel.editing_queue();
        let queue_send = queue_enabled && (!panel.busy() || panel.supports_steer());
        let mut actions = Actions {
            app,
            frame,
            hits: &mut panel.hits,
        };
        for (index, text) in entries.iter().enumerate() {
            let row = Rect::new(
                queue.x + composer_pad,
                queue.y + SIDEBAR_LIST_GAP + index as f32 * BUTTON - panel.queue_scroll,
                (queue.w - 2.0 * composer_pad).max(0.0),
                BUTTON,
            );
            if index > 0 {
                let mut dash_x = row.x;
                while dash_x < row.right() {
                    actions.frame.rect_clipped_compat(
                        Rect::new(dash_x, row.y, (row.right() - dash_x).min(3.0), 1.0),
                        p.border.alpha(0.25),
                        0.0,
                        queue,
                    );
                    dash_x += 6.0;
                }
            }
            if row.y < queue.y || row.bottom() > queue.bottom() {
                continue;
            }
            let mut end = row.right();
            for (label, hit, enabled) in [
                (t!("agent-queue-now"), Hit::QueueSend(index), queue_send),
                (
                    t!("agent-queue-delete"),
                    Hit::QueueDelete(index),
                    queue_enabled,
                ),
                (t!("agent-queue-edit"), Hit::QueueEdit(index), queue_enabled),
            ] {
                if !app.cursor_inside() || !row.contains(x, y) {
                    continue;
                }
                let width = button_width(app, actions.frame, label).min((end - row.x).max(0.0));
                let button = Rect::new(end - width, row.y, width, row.h);
                actions.button(button, label, hit, false, enabled);
                end = button.x - BUTTON_GAP;
            }
            let bounds = Rect::new(row.x, row.y, (end - row.x).max(0.0), row.h);
            let summary = text
                .lines()
                .next()
                .filter(|line| !line.is_empty())
                .unwrap_or(t!("agent-queue-attachment"));
            let label = ellipsize(actions.frame, summary, app.fonts.ui_small, bounds.w);
            ui_text_small(
                actions.frame,
                app,
                bounds.x,
                bounds,
                &label,
                p.text_muted,
                bounds,
            );
        }
    }
    {
        let mut actions = Actions {
            app,
            frame,
            hits: &mut panel.hits,
        };
        actions.button(send, send_label, Hit::Send, true, can_send);
        if can_review {
            actions.button(
                changes,
                change_label,
                Hit::Show(Tab::Changes),
                panel.tab == Tab::Changes,
                project_matches,
            );
        }
        if full_access {
            let (x, y) = app.mouse();
            draw_button(
                actions.frame,
                p,
                permission,
                permission,
                project_matches && permission.contains(x, y),
                panel.permissions_open,
            );
            let content = permission.inset(SIDEBAR_LIST_GAP, 0.0);
            let label = ellipsize(
                actions.frame,
                &permission_label,
                app.fonts.ui_small,
                (content.w - shield_gutter).max(0.0),
            );
            let label_width =
                actions
                    .frame
                    .measure_compat(AgentFont::Ui, app.fonts.ui_small, &label);
            let (cx, cy) = center(permission);
            let left = (cx - (shield_gutter + label_width) / 2.0).max(content.x);
            icons::shield_plus(actions.frame, (left + 5.0, cy), p.warning, permission);
            ui_text_small(
                actions.frame,
                app,
                left + shield_gutter,
                permission,
                &label,
                p.warning,
                content,
            );
            if project_matches && permission.w > 0.0 {
                actions.hits.push((permission, Hit::TogglePermissions));
            }
        } else if has_permissions {
            actions.button(
                permission,
                &permission_label,
                Hit::TogglePermissions,
                panel.permissions_open,
                project_matches,
            );
        }
        if !has_attachment && panel.standalone && context.w >= 205.0 {
            let end = context_end;
            let hint = Rect::new(
                context.x + 3.0,
                context.y,
                (end - context.x - 9.0).max(0.0),
                context.h,
            );
            ui_text_small(
                actions.frame,
                app,
                hint.x,
                hint,
                t!("agent-standalone"),
                p.text_dim,
                hint,
            );
        }
    }
    if has_attachment {
        let strip = Rect::new(
            context.x,
            context.y,
            (context_end - context.x).max(0.0),
            context.h,
        );
        p0::draw_attachments_strip(app, frame, panel, strip);
    }
    let cursor = draw_area_field(
        app,
        frame,
        field,
        &mut panel.field,
        wrap,
        if native_controls {
            t!("agent-placeholder")
        } else {
            t!("agent-backend-placeholder")
        },
        focused,
    );
    if focused {
        app.ime.cursor = cursor;
    }
    frame.rect_clipped_compat(
        Rect::new(body.x, status_top - STATUS_PAD_Y - 1.0, body.w, 1.0),
        p.border.alpha(0.55),
        0.0,
        body,
    );
    let chat_end = queue.y - STATUS_TOP_GAP;
    let area = Rect::new(body.x, top, body.w, (chat_end - top).max(0.0));
    if panel.token_summary().is_some() || panel.account_tier.is_some() {
        frame.rect_clipped_compat(
            Rect::new(body.x, top - SIDEBAR_LIST_GAP, body.w, 1.0),
            p.border.alpha(0.55),
            0.0,
            body,
        );
    }

    ComposerLayout {
        area,
        permission,
        focused,
        worktree_button,
    }
}
