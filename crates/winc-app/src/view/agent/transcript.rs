//! Agent transcript and process-card rendering.

use super::*;

pub(super) fn draw_chat(app: &App, frame: &mut Frame<'_>, panel: &mut Panel, area: Rect) {
    let width = (area.w - 9.0).max(4.0);
    panel.viewport = area;
    let older = panel.older();
    let backend = panel.backend;
    let mut hits = std::mem::take(&mut panel.hits);
    let mut text = SelectionPaint {
        hits: std::mem::take(&mut panel.text_hits),
        selection: panel.selection,
        card: 0,
        ranges: None,
    };
    let scrollbar_opacity = panel.scrollbar_opacity(app.animations_on());
    let mut hide_scrollbar = false;
    if let Some(chat) = panel.transcript().filter(|chat| !chat.cards.is_empty()) {
        chat.layout_processes(
            app.config.agent_expand_process.unwrap_or(true),
            app.animations_on(),
        );
        let (first, offset) = if let Some((ordinal, offset)) = chat.anchor {
            chat.reset_follow_state();
            chat.follow_layout = Some((width, area.h));
            let mut first = ordinal.saturating_sub(chat.first).min(chat.cards.len() - 1);
            while first > 0 && chat.cards[first].display_height() <= 0.0 {
                first -= 1;
            }
            let card = &mut chat.cards[first];
            if !card.process_hidden {
                layout_card(frame, app, card, width);
            }
            let offset = if ordinal != chat.first + first {
                0.0
            } else {
                offset.min((card.display_height() - 1.0).max(0.0))
            };
            chat.anchor = Some((chat.first + first, offset));
            (first, offset)
        } else {
            let mut remaining = area.h;
            let mut target_first = 0;
            for (index, card) in chat.cards.iter_mut().enumerate().rev() {
                if !card.process_hidden {
                    layout_card(frame, app, card, width);
                }
                remaining -= card.display_height();
                target_first = index;
                if remaining <= 0.0 {
                    break;
                }
            }
            let target_offset = (-remaining).max(0.0);
            let same_layout = chat.follow_layout == Some((width, area.h));
            chat.follow_layout = Some((width, area.h));
            let (first, offset) = if app.animations_on()
                && same_layout
                && (chat.follow_smooth || chat.follow_animating)
                && let Some((prev_ordinal, prev_offset)) = chat.follow_pos
                && prev_ordinal >= chat.first
                && prev_ordinal - chat.first < chat.cards.len()
            {
                let prev_first = prev_ordinal - chat.first;
                if prev_first > target_first || target_first - prev_first > FOLLOW_MAX_CARDS_GAP {
                    chat.follow_animating = false;
                    chat.follow_smooth = false;
                    chat.follow_last_tick = None;
                    (target_first, target_offset)
                } else {
                    for index in prev_first..target_first {
                        let card = &mut chat.cards[index];
                        if !card.process_hidden {
                            layout_card(frame, app, card, width);
                        }
                    }
                    let prev_offset = prev_offset.clamp(
                        0.0,
                        (chat.cards[prev_first].display_height() - 1.0).max(0.0),
                    );
                    let lag = follow_distance(
                        &chat.cards,
                        (prev_first, prev_offset),
                        (target_first, target_offset),
                    );
                    if lag <= 0.5 {
                        chat.follow_animating = false;
                        chat.follow_smooth = false;
                        chat.follow_last_tick = None;
                        (target_first, target_offset)
                    } else {
                        let now = std::time::Instant::now();
                        let dt = chat.follow_last_tick.map_or(1.0 / 60.0, |prev| {
                            now.saturating_duration_since(prev)
                                .as_secs_f32()
                                .clamp(0.0, 0.05)
                        });
                        let speed = (FOLLOW_MIN_SPEED + lag * FOLLOW_CATCHUP_GAIN)
                            .clamp(FOLLOW_MIN_SPEED, FOLLOW_MAX_SPEED);
                        let step = speed * dt;
                        if lag <= step {
                            chat.follow_animating = false;
                            chat.follow_smooth = false;
                            chat.follow_last_tick = None;
                            (target_first, target_offset)
                        } else {
                            let next_pos =
                                follow_advance(&chat.cards, (prev_first, prev_offset), step);
                            chat.follow_animating = true;
                            chat.follow_last_tick = Some(now);
                            next_pos
                        }
                    }
                }
            } else {
                chat.follow_animating = false;
                chat.follow_smooth = false;
                chat.follow_last_tick = None;
                (target_first, target_offset)
            };
            chat.follow_pos = Some((chat.first + first, offset));
            (first, offset)
        };
        let mut y = area.y - offset;
        let mut next = first;
        let mut visible = Vec::new();
        for (index, card) in chat.cards.iter_mut().enumerate().skip(first) {
            if y >= area.bottom() && card.display_height() > 0.0 {
                break;
            }
            next = index + 1;
            let ordinal = chat.first + index;
            if let Some(summary) = card.process_summary {
                let row = Rect::new(area.x, y, width, crate::app::agent::PROCESS_ROW);
                let hit = row.intersect(area);
                if hit.w > 0.0 && hit.h > 0.0 {
                    let p = app.palette;
                    let (x, mouse_y) = app.mouse();
                    draw_button(frame, p, row, area, hit.contains(x, mouse_y), false);
                    icons::chevron_turned(
                        frame,
                        (row.x + 10.0, center(row).1),
                        7.0,
                        card.process_share * std::f32::consts::FRAC_PI_2,
                        p.text_muted,
                        hit,
                    );
                    let mut label = if summary.tools == 0 {
                        t!("agent-process").to_owned()
                    } else {
                        t!("agent-process-tools", count = summary.tools)
                    };
                    if let Some(elapsed) = card.turn_elapsed {
                        let seconds = elapsed.as_secs();
                        let duration = format!("{}:{:02}", seconds / 60, seconds % 60);
                        label = t!(
                            "agent-process-duration",
                            summary = label.as_str(),
                            duration = duration.as_str()
                        );
                    }
                    let label = ellipsize(frame, &label, app.fonts.ui_small, row.w - 30.0);
                    ui_text_small(frame, app, row.x + 22.0, row, &label, p.text_muted, hit);
                    hits.push((hit, Hit::ToggleProcess(ordinal)));
                }
                y += row.h;
            }
            if card.process_hidden {
                card.layout = None;
                continue;
            }
            layout_card(frame, app, card, width);
            let height = card.height * card.process_share;
            let area = if card.process_share < 1.0 {
                area.intersect(Rect::new(area.x, y, width, height))
            } else {
                area
            };
            frame.with_opacity(card.process_share, |frame| {
                let layout = card.layout.as_ref().expect("card laid out");
                text.card = ordinal;
                let compact = compact_tool_card(card);
                let block = Rect::new(
                    area.x + width - layout.width,
                    y,
                    layout.width,
                    card.height - if compact { BUTTON_GAP } else { CARD_GAP },
                );
                let p = app.palette;
                let header_height = card_header_height(card.item.kind);
                match card.item.kind {
                    ItemKind::User => {
                        let footer = if card.message_time.is_some() {
                            MESSAGE_FOOTER + 2.0 * SIDEBAR_LIST_GAP
                        } else {
                            0.0
                        };
                        let bubble = Rect::new(
                            block.x,
                            y + header_height,
                            block.w,
                            (block.h - header_height - footer).max(0.0),
                        );
                        surface(
                            frame,
                            bubble,
                            p.group_bg,
                            p.border.alpha(0.4),
                            RADIUS_TAB,
                            area,
                        );
                    }
                    ItemKind::Message | ItemKind::Commentary => {}
                    _ => surface(frame, block, p.group_bg, p.border, RADIUS_TAB, area),
                }
                let name = match card.item.kind {
                    ItemKind::User => t!("agent-user"),
                    ItemKind::Message | ItemKind::Commentary => backend.name(),
                    ItemKind::Command => t!("agent-command"),
                    ItemKind::Read => t!("agent-read"),
                    ItemKind::Search => t!("agent-search"),
                    ItemKind::Test => t!("agent-test"),
                    ItemKind::Subagent => t!("agent-subagent"),
                    ItemKind::Plan => t!("agent-plan"),
                    ItemKind::Compaction => t!("agent-compacted"),
                    ItemKind::Error => t!("agent-turn-error"),
                    ItemKind::FileChange => t!("agent-files"),
                    ItemKind::Tool => t!("agent-tool"),
                };
                let mut actions = Actions {
                    app,
                    frame,
                    hits: &mut hits,
                };
                if matches!(card.item.kind, ItemKind::Message | ItemKind::User) {
                    if let Some((hour, minute)) = card.message_time {
                        let (x, mouse_y) = app.mouse();
                        let copy_w = 18.0;
                        let copy = Rect::new(
                            block.right() - CARD_PAD - copy_w + 2.0,
                            block.bottom() - MESSAGE_FOOTER - SIDEBAR_LIST_GAP,
                            copy_w,
                            MESSAGE_FOOTER,
                        );
                        let hit = copy.intersect(area);
                        draw_button(
                            actions.frame,
                            p,
                            copy,
                            area,
                            app.cursor_inside() && hit.contains(x, mouse_y),
                            false,
                        );
                        markdown::draw_copy_icon(actions.frame, center(copy), p.text_muted, hit);
                        if hit.w > 0.0 && hit.h > 0.0 {
                            actions.hits.push((hit, Hit::CopyMessage(ordinal)));
                        }
                        let label = format!("{hour:02}:{minute:02}");
                        let width =
                            actions
                                .frame
                                .measure_compat(AgentFont::Ui, app.fonts.ui_small, &label);
                        let time = Rect::new(copy.x - BUTTON_GAP - width, copy.y, width, copy.h);
                        ui_text_small(
                            actions.frame,
                            app,
                            time.x,
                            time,
                            &label,
                            p.text_muted,
                            time.intersect(area),
                        );
                    }
                } else if card.item.kind != ItemKind::Commentary {
                    let label = if card.item.kind == ItemKind::Compaction {
                        if card.done {
                            t!("agent-compacted").to_owned()
                        } else {
                            t!("agent-compacting").to_owned()
                        }
                    } else {
                        let status = if card.item.status.is_empty() {
                            if card.done {
                                t!("agent-done-tool")
                            } else {
                                t!("agent-running-tool")
                            }
                        } else {
                            match card.item.status.as_str() {
                                "inProgress" => t!("agent-running-tool"),
                                "completed" => t!("agent-done-tool"),
                                "failed" => t!("agent-failed"),
                                "declined" => t!("agent-deny"),
                                "interrupted" | "cancelled" => t!("agent-interrupted"),
                                status => status,
                            }
                        };
                        if compact {
                            let preview = winc_agent::prefix(&card.item.text, 180)
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ");
                            format!("{name} · {status}  {preview}")
                        } else {
                            format!("{name} · {status}")
                        }
                    };
                    let header = Rect::new(block.x + 1.0, y, (block.w - 2.0).max(0.0), TREE_ROW);
                    draw_tool_heading(&mut actions, card, ordinal, header, area, &label);
                }
                let row_top = y + header_height + content_top(card.item.kind);
                let clip = Rect::new(
                    block.x,
                    row_top,
                    block.w,
                    (block.bottom() - row_top).max(0.0),
                )
                .intersect(area);
                match &layout.body {
                    Body::Lines(lines) => {
                        let x = block.x + card_pad_x(card.item.kind);
                        let first = ((clip.y - row_top) / ROW).floor().max(0.0) as usize;
                        for (section, line) in lines.iter().enumerate().skip(first) {
                            let y = row_top + section as f32 * ROW;
                            if y >= clip.bottom() {
                                break;
                            }
                            let rect = Rect::new(x, y, (clip.right() - x).max(0.0), ROW);
                            let baseline = ui_baseline(app, rect, app.fonts.ui);
                            text.run(
                                actions.frame,
                                app,
                                section,
                                0,
                                x,
                                rect,
                                clip,
                                line.advances.clone(),
                                &line.text,
                                line.text.trim_end_matches(['\r', '\n']).chars().count(),
                            );
                            actions.frame.text_compat(
                                line.font,
                                app.fonts.ui,
                                x,
                                baseline,
                                &line.text,
                                app.palette.text,
                                clip,
                            );
                        }
                    }
                    Body::Markdown(blocks) => {
                        let left = block.x + CARD_PAD;
                        let mut shown =
                            blocks.partition_point(|block| row_top + block.bottom() < clip.y);
                        while let Some(block) = blocks.get(shown) {
                            let top = row_top + block.top;
                            if top >= clip.bottom() {
                                break;
                            }
                            markdown::draw(
                                &mut actions,
                                block,
                                left,
                                top,
                                clip,
                                &mut visible,
                                &mut text,
                                shown,
                            );
                            shown += 1;
                        }
                    }
                }
            });
            y += height;
        }
        let range = chat.first + first..chat.first + next;
        for ordinal in
            chat.laid.start.max(chat.first)..chat.laid.end.min(chat.first + chat.cards.len())
        {
            if !range.contains(&ordinal) {
                chat.cards[ordinal - chat.first].layout = None;
            }
        }
        chat.laid = range;
        let at_bottom = next == chat.cards.len() && y <= area.bottom() + 1.0;
        if at_bottom && chat.anchor.is_some() {
            chat.follow();
            chat.follow_pos = Some((chat.first + first, offset));
        }
        let before = chat
            .cards
            .iter()
            .take(first)
            .map(Card::display_height)
            .sum::<f32>();
        let position = before + offset;
        let total = position + y - area.y
            + chat
                .cards
                .iter()
                .skip(next)
                .map(Card::display_height)
                .sum::<f32>();
        if total > area.h {
            let opacity = scrollbar_opacity;
            if opacity > 0.005 {
                let thumb = (area.h * area.h / total).max(18.0).min(area.h);
                let fraction = if at_bottom {
                    1.0
                } else {
                    (position / (total - area.h)).clamp(0.0, 1.0)
                };
                let y = area.y + (area.h - thumb) * fraction;
                frame.rect_clipped_compat(
                    Rect::new(area.right() - 4.0, y, 3.0, thumb),
                    app.palette.border.alpha(app.palette.border.a * opacity),
                    2.0,
                    area,
                );
            }
        } else {
            hide_scrollbar = true;
        }
        if let Some(enabled) = older.filter(|_| first == 0 && offset == 0.0) {
            let label = if enabled {
                t!("agent-load-older")
            } else {
                t!("agent-loading-older")
            };
            let button = Rect::new(area.right() - 128.0, area.y + 1.0, 117.0, 24.0);
            let mut overlay = Vec::new();
            Actions {
                app,
                frame,
                hits: &mut overlay,
            }
            .button(button, label, Hit::Older, true, enabled);
            hits.splice(0..0, overlay);
        }
        if !at_bottom && chat.anchor.is_some() {
            let label = if chat.unread {
                t!("agent-unread")
            } else {
                t!("agent-bottom")
            };
            let button = Rect::new(area.right() - 128.0, area.bottom() - 27.0, 117.0, 24.0);
            // The overlay takes precedence over the content underneath it.
            let mut overlay = Vec::new();
            Actions {
                app,
                frame,
                hits: &mut overlay,
            }
            .button(button, label, Hit::Follow, true, true);
            hits.splice(0..0, overlay);
        }
    }
    if hide_scrollbar {
        panel.hide_scrollbar();
    }
    panel.hits = hits;
    panel.text_hits = text.hits;
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tool_heading(
    actions: &mut Actions<'_, '_, '_>,
    card: &Card,
    ordinal: usize,
    row: Rect,
    clip: Rect,
    label: &str,
) {
    let app = actions.app;
    let frame = &mut actions.frame;
    let p = app.palette;
    let hit = row.intersect(clip);
    if hit.w <= 0.0 || hit.h <= 0.0 {
        return;
    }
    let is_compaction = card.item.kind == ItemKind::Compaction;
    let (x, y) = app.mouse();
    if !is_compaction {
        draw_button(frame, p, row, clip, hit.contains(x, y), false);
    }
    let mut end = if is_compaction {
        row.right() - 8.0
    } else {
        let right = row.right() - 10.0;
        icons::chevron(
            frame,
            (right, center(row).1),
            7.0,
            if card.expanded {
                icons::Direction::Down
            } else {
                icons::Direction::Right
            },
            p.text_muted,
            hit,
        );
        right - 10.0
    };
    if card.item.kind == ItemKind::FileChange
        && !card.item.files.is_empty()
        && card.item.files.len() == card.item.file_stats.len()
    {
        let mut stats = card.item.file_stats.iter();
        let totals = stats.try_fold((0usize, 0usize), |(added, removed), stat| {
            let stat = (*stat)?;
            Some((
                added.saturating_add(stat.added),
                removed.saturating_add(stat.removed),
            ))
        });
        if let Some((added, removed)) = totals {
            for (count, sign, color) in [(added, '+', p.git_added), (removed, '−', p.git_deleted)]
            {
                if count == 0 {
                    continue;
                }
                let text = format!("{sign}{count}");
                let w = frame
                    .measure_compat(AgentFont::Ui, app.fonts.ui_small, &text)
                    .ceil()
                    + SIDEBAR_GAP;
                if end - w < row.x + row.w * 0.45 {
                    break;
                }
                let badge = Rect::new(end - w, row.y + 3.0, w, row.h - 6.0);
                frame.rect_clipped_compat(badge, color.alpha(0.13), RADIUS_ROW, hit);
                ui_text_small(frame, app, badge.x + 4.0, badge, &text, color, hit);
                end = badge.x - SIDEBAR_LIST_GAP;
            }
        }
    }
    let frame = &mut actions.frame;
    let glyph = (row.x + 11.0, center(row).1);
    match card.item.status.as_str() {
        "completed" => icons::done(frame, glyph, p.text_muted, hit),
        "failed" => icons::error(frame, glyph, p.error, hit),
        _ if !card.done => {
            let seconds = icons::spin_turn() / crate::theme::SPIN_SPEED;
            let phase = seconds * std::f32::consts::TAU / 2.4;
            let opacity = 0.6 + 0.35 * phase.cos();
            icons::play_solid(frame, glyph, p.text_muted.alpha(opacity), hit);
        }
        _ => frame.rect_clipped_compat(
            Rect::new(glyph.0 - 2.0, glyph.1 - 2.0, 4.0, 4.0),
            p.text_dim,
            2.0,
            hit,
        ),
    }
    let text = Rect::new(row.x + 23.0, row.y, (end - row.x - 23.0).max(0.0), row.h);
    let label = truncate_end(frame, label, app.fonts.ui_small, text.w);
    ui_text_small(
        frame,
        app,
        text.x,
        text,
        &label,
        p.text_muted,
        text.intersect(hit),
    );
    if !is_compaction {
        actions.hits.push((hit, Hit::Expand(ordinal)));
    }
}
