//! Agent session usage, runtime status, and worktree controls.

use super::*;

pub(super) fn draw_session_usage(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    body: Rect,
    top: f32,
) -> f32 {
    let summary = panel.token_summary();
    let tier = panel.account_tier.as_deref();
    if summary.is_none() && tier.is_none() {
        return top + SIDEBAR_GAP;
    }
    let p = app.palette;
    let detail_line_height = (app.fonts.ui_small * 1.6).ceil().max(24.0);
    let detail_top = if let Some((_, fraction)) = &summary {
        let track = Rect::new(body.x, top + 4.0, body.w, 2.0);
        frame.rect_clipped_compat(track, p.switch_off, 1.0, track);
        if let Some(fraction) = fraction {
            let color = if *fraction >= 0.90 {
                p.error
            } else if *fraction >= 0.75 {
                p.warning
            } else {
                p.accent
            };
            frame.rect_clipped_compat(
                Rect::new(track.x, track.y, track.w * fraction, track.h),
                color,
                1.0,
                track,
            );
        }
        track.bottom() + SIDEBAR_LIST_GAP
    } else {
        top
    };
    let can_compact = panel.can_compact();
    let compacting = panel.compacting();
    let show_compact = summary.is_some() && (can_compact || compacting);
    let compact_label = if compacting {
        t!("agent-compacting")
    } else {
        t!("agent-compact")
    };
    let compact_w = if show_compact {
        button_width(app, frame, compact_label).min(body.w * 0.4)
    } else {
        0.0
    };
    let detail_w = if compact_w > 0.0 {
        (body.w - compact_w - BUTTON_GAP).max(0.0)
    } else {
        body.w
    };
    let detail = Rect::new(body.x, detail_top, detail_w, detail_line_height);
    if compact_w > 0.0 {
        let btn_h = detail_line_height.min(BUTTON_SMALL);
        let btn_y = detail_top + (detail_line_height - btn_h) * 0.5;
        let compact_rect = Rect::new(body.right() - compact_w, btn_y, compact_w, btn_h);
        Actions {
            app,
            frame,
            hits: &mut panel.hits,
        }
        .button(
            compact_rect,
            compact_label,
            Hit::Compact,
            false,
            can_compact,
        );
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let mut quotas = Vec::new();
    for (minutes, period) in [
        (300, t!("agent-quota-five")),
        (10080, t!("agent-quota-week")),
    ] {
        let Some(limit) = panel
            .rate_limits
            .iter()
            .find(|limit| limit.minutes == minutes)
        else {
            continue;
        };
        let remaining = format!("{:.0}%", limit.remaining);
        let mut text = t!(
            "agent-quota-remaining",
            period = period,
            remaining = remaining.as_str()
        );
        if let Some(reset) = limit.resets_at
            && let Some((weekday, hour, minute)) = crate::system::local_reset_time(reset)
        {
            let reset_label = if minutes == 300 {
                format!("{hour:02}:{minute:02}")
            } else {
                let weekdays = [
                    t!("agent-mon"),
                    t!("agent-tue"),
                    t!("agent-wed"),
                    t!("agent-thu"),
                    t!("agent-fri"),
                    t!("agent-sat"),
                    t!("agent-sun"),
                ];
                let (today, now_hour, now_minute) =
                    crate::system::local_reset_time(now).unwrap_or((0, 0, 0));
                let week_end = u64::from(7 - today) * 86400
                    - u64::from(now_hour) * 3600
                    - u64::from(now_minute) * 60;
                let day = weekdays[weekday as usize];
                if reset.saturating_sub(now) >= week_end {
                    t!("agent-next-weekday", day = day)
                } else {
                    day.to_owned()
                }
            };
            text.push_str(&t!("agent-quota-reset", reset = reset_label.as_str()));
        }
        let color = if minutes == 300 && limit.remaining < 20.0 {
            p.error
        } else if minutes == 300 && limit.remaining < 50.0 {
            p.warning
        } else {
            p.text_muted
        };
        quotas.push((text, color));
    }
    if let Some(cost) = panel.cost_summary() {
        quotas.push((cost, p.text_muted));
    }
    if let Some(tier) = tier {
        quotas.push((tier.to_owned(), p.text_muted));
    }
    let label = summary.as_ref().map_or("", |(label, _)| label.as_str());
    let token_w = if label.is_empty() {
        0.0
    } else {
        frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, label)
    };
    let quota_w: f32 = quotas
        .iter()
        .map(|(text, _)| {
            frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, text) + SIDEBAR_GAP
        })
        .sum();
    let inline = label.is_empty() || token_w + quota_w + SIDEBAR_GAP <= detail.w;
    if !label.is_empty() {
        let token = ellipsize(frame, label, app.fonts.ui_small, detail.w);
        ui_text_small(frame, app, detail.x, detail, &token, p.text_muted, detail);
    }
    let mut bottom = detail.bottom();
    let mut x = if label.is_empty() {
        detail.x
    } else {
        detail.right() - quota_w + SIDEBAR_GAP
    };
    for (text, color) in quotas {
        if inline {
            let width = frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, &text);
            let bounds = Rect::new(
                x,
                detail.y,
                width.min(detail.right() - x).max(0.0),
                detail_line_height,
            );
            ui_text_small(frame, app, x, bounds, &text, color, bounds);
            x += width + SIDEBAR_GAP;
        } else {
            for line in wrap_text(&text, detail.w.max(1.0), |text| {
                frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, text)
            }) {
                let bounds = Rect::new(detail.x, bottom, detail.w, detail_line_height);
                ui_text_small(frame, app, bounds.x, bounds, line, color, bounds);
                bottom += detail_line_height;
            }
        }
    }
    bottom + SIDEBAR_GAP
}

pub(super) fn draw_status(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut Panel,
    area: Rect,
    project_matches: bool,
) -> (f32, Option<Rect>) {
    let max_rows = ((area.h / BUTTON_SMALL) as usize).min(3);
    if max_rows == 0 {
        return (area.bottom(), None);
    }
    let p = app.palette;
    let warning = panel.error.is_some()
        || panel.connection != Connection::Ready
        || !project_matches
        || panel.approval().is_some()
        || panel.elicitation().is_some();
    let status_color = if warning { p.warning } else { p.text_muted };
    let status = if !project_matches && panel.root.is_some() {
        t!("agent-project-changed")
    } else {
        panel.status()
    };
    let elapsed = panel.turn_elapsed().map(|elapsed| {
        let seconds = elapsed.as_secs();
        let duration = format!("{}:{:02}", seconds / 60, seconds % 60);
        let label = t!("agent-elapsed", duration = duration.as_str());
        (duration, label)
    });
    let stop_label = t!("agent-stop");
    let stop_w = if panel.can_stop() {
        button_width(app, frame, stop_label).min(area.w)
    } else {
        0.0
    };
    let elapsed_w = elapsed.as_ref().map_or(0.0, |(_, label)| {
        (frame
            .measure_compat(AgentFont::Ui, app.fonts.ui_small, label)
            .ceil()
            + 17.0)
            .min((area.w - stop_w - 2.0 * SIDEBAR_GAP).max(0.0) * 0.6)
    });
    let elapsed_end = area.right()
        - if stop_w > 0.0 {
            stop_w + SIDEBAR_GAP
        } else {
            0.0
        };
    let status_x = area.x + BUTTON_SMALL - BUTTON_GAP;
    let worktree_end = elapsed_end
        - if elapsed_w > 0.0 {
            elapsed_w + SIDEBAR_GAP
        } else {
            0.0
        };
    let worktree_label = panel
        .has_git_worktree_control()
        .then(|| panel.worktree_label());
    let worktree_chrome = 34.0;
    let worktree_w = worktree_label.as_deref().map_or(0.0, |label| {
        let desired = frame
            .measure_compat(AgentFont::Ui, app.fonts.ui_small, label)
            .ceil()
            + worktree_chrome;
        let budget = (worktree_end - status_x - SIDEBAR_GAP - 40.0).clamp(0.0, 160.0);
        if budget >= 38.0 {
            desired.min(budget)
        } else {
            0.0
        }
    });
    let status_end = worktree_end
        - if worktree_w > 0.0 {
            worktree_w + SIDEBAR_GAP
        } else {
            0.0
        };
    let status_w = (status_end - SIDEBAR_GAP - status_x).max(0.0);
    let rows = wrap_text(status, status_w.max(4.0), |text| {
        frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, text)
    });
    let top = area.bottom() - BUTTON_SMALL * rows.len().clamp(1, max_rows) as f32;
    let glyph = (area.x + 8.0, top + BUTTON_SMALL / 2.0);
    if warning {
        icons::warning(frame, glyph, p.warning, area);
    } else if panel.busy() {
        icons::spinner(
            frame,
            glyph,
            5.0,
            icons::spin_turn() * RUNNING_SPIN_SCALE,
            p.accent,
            area,
        );
    } else {
        frame.rect_clipped_compat(
            Rect::new(glyph.0 - 2.5, glyph.1 - 2.5, 5.0, 5.0),
            p.text_dim,
            2.5,
            area,
        );
    }
    for (index, text) in rows.iter().take(max_rows).enumerate() {
        let line = Rect::new(
            status_x,
            top + BUTTON_SMALL * index as f32,
            status_w,
            BUTTON_SMALL,
        );
        let text = if index + 1 == max_rows && rows.len() > max_rows {
            truncate_end(frame, &format!("{text}…"), app.fonts.ui_small, line.w)
                .into_owned()
                .into()
        } else {
            truncate_end(frame, text, app.fonts.ui_small, line.w)
        };
        ui_text_small(
            frame,
            app,
            line.x,
            line,
            &text,
            status_color,
            line.intersect(area),
        );
    }
    let worktree_button = if let Some(label) = worktree_label
        && worktree_w > 0.0
    {
        let rect = Rect::new(worktree_end - worktree_w, top, worktree_w, BUTTON_SMALL);
        let (mx, my) = app.mouse();
        let hovered = project_matches && app.cursor_inside() && rect.contains(mx, my);
        let active = panel.selected_worktree.is_some();
        draw_button(frame, p, rect, area, hovered, panel.worktree_open);
        let cy = center(rect).1;
        let icon_pos = (rect.x + 10.0, cy);
        if panel.worktree_creating {
            icons::spinner(
                frame,
                icon_pos,
                4.5,
                icons::spin_turn() * RUNNING_SPIN_SCALE,
                p.accent,
                rect,
            );
        } else if active {
            icons::branch_small(frame, icon_pos, p.accent, rect);
        } else {
            let color = if hovered || panel.worktree_open {
                p.text
            } else {
                p.text_muted
            };
            icons::folder_small(frame, icon_pos, color, rect);
        }
        let text_area = Rect::new(
            rect.x + 19.0,
            rect.y,
            (rect.w - worktree_chrome).max(0.0),
            rect.h,
        );
        let text = ellipsize(frame, &label, app.fonts.ui_small, text_area.w);
        let text_color = if active || hovered || panel.worktree_open {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(
            frame,
            app,
            text_area.x,
            text_area,
            &text,
            text_color,
            text_area,
        );
        icons::chevron(
            frame,
            (rect.right() - 8.0, cy),
            5.5,
            icons::Direction::Down,
            p.text_dim,
            rect,
        );
        if project_matches {
            panel.hits.push((rect, Hit::ToggleWorktrees));
        }
        Some(rect)
    } else {
        None
    };
    if let Some((duration, label)) = elapsed {
        let line = Rect::new(elapsed_end - elapsed_w, top, elapsed_w, BUTTON_SMALL);
        let label_w = frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, &label);
        let (label, width) = if label_w + 17.0 <= line.w {
            (label, label_w)
        } else {
            let width = frame.measure_compat(AgentFont::Ui, app.fonts.ui_small, &duration);
            (duration, width)
        };
        let text_x = line.right() - width;
        if text_x - line.x >= 17.0 {
            icons::clock(frame, (text_x - 10.0, center(line).1), p.text_muted, line);
        }
        ui_text_small(
            frame,
            app,
            text_x.max(line.x),
            line,
            &label,
            p.text_muted,
            line,
        );
    }
    if stop_w > 0.0 {
        let stop = Rect::new(area.right() - stop_w, top + 2.0, stop_w, BUTTON_SMALL - 4.0);
        surface(frame, stop, p.group_bg, p.border, RADIUS_ROW, area);
        Actions {
            app,
            frame,
            hits: &mut panel.hits,
        }
        .button(stop, stop_label, Hit::Stop, false, true);
    }
    (top, worktree_button)
}
