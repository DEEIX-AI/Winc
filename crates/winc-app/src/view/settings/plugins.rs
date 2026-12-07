//! 已安装插件、插件设置和社区插件列表的绘制。

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::{center, draw_button, draw_switch, label, outline, two_lines};
use crate::app::{App, Focus, MenuButton};
use crate::icons;
use crate::layout::{
    CommunityView, PLUGIN_SETTING_INDENT, Setting, SettingRow, SettingsLayout, SettingsPart,
    description_room, plugin_detail_lines, plugin_doc_buttons, plugin_gear_rect, plugin_menu_rect,
};
use crate::theme::*;
use crate::view::{ButtonRole, draw_action_button, ellipsize, ui_text, ui_text_small};

/// 绘制插件专用行，返回是否已由本函数处理。
pub(super) fn draw_plugin_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    clip: Rect,
) -> bool {
    match row.setting {
        Setting::Plugin(index) => draw_plugin(app, frame, row, index, clip),
        Setting::PluginHeader(index) => draw_plugin_header(app, frame, row, index, clip),
        Setting::PluginGlobalScope | Setting::PluginKeysNote(_) => {
            draw_muted(app, frame, row.row, row.setting.label(), clip);
        }
        Setting::PluginKey(..) => draw_plugin_key(app, frame, row, clip),
        Setting::PluginProject => {
            let text = app
                .settings
                .listed
                .plugin_project
                .as_deref()
                .unwrap_or_else(|| row.setting.label());
            draw_muted(app, frame, row.row, text, clip);
        }
        Setting::PluginNoSettings => draw_muted(
            app,
            frame,
            row.row.inset(SETTINGS_INSET, 0.0),
            row.setting.label(),
            clip,
        ),
        Setting::PluginProblem(plugin, index) => {
            if let Some(text) = app
                .settings
                .listed
                .plugin_details_page
                .get(plugin)
                .and_then(|info| info.problems.get(index))
            {
                draw_details(app, frame, row.row, text, app.palette.warning, clip);
            }
        }
        Setting::PluginExpandedDetails(index) => {
            if let Some(text) = app.settings.listed.plugin_expanded_details.get(index) {
                draw_details(app, frame, row.row, text, app.palette.text_muted, clip);
            }
        }
        Setting::PluginUpdateAll => draw_update_all_row(app, frame, row, clip),
        Setting::CommunityRefresh => {
            draw_notice_row(app, frame, row, clip);
        }
        Setting::CommunityStatus => {
            draw_status_row(app, frame, row, clip);
        }
        Setting::CommunityRetry => {
            draw_retry_row(app, frame, row, clip);
        }
        Setting::CommunityPlugin(index) => {
            draw_community_plugin(app, frame, row, index, clip);
        }
        Setting::PluginRememberedEmpty(_) => {
            draw_remembered_empty(app, frame, row, clip);
        }
        Setting::PluginRememberedValue(plugin, index) => {
            draw_remembered_value(app, frame, row, plugin, index, clip);
        }
        _ => return false,
    }
    true
}

pub(super) fn draw_breadcrumb(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    back: Rect,
) {
    let p = &*app.palette;
    let header = layout.header;
    let clip = Rect::new(
        header.x,
        header.y,
        (layout.close.x - header.x).max(0.0),
        header.h,
    );
    let focused = app.settings.keyboard
        && app.focus == Focus::Settings
        && app.settings.selected == Setting::PluginBreadcrumb;
    let hovered = app.settings.hover == Some(SettingsPart::PluginBack);
    draw_button(frame, p, back, clip, hovered, false);
    if focused {
        outline(frame, p.accent, back, RADIUS_ROW, clip);
    }
    ui_text(
        frame,
        app,
        back.x + 4.0,
        header,
        layout.page.title(),
        p.accent,
        back,
    );
    let arrow = (back.right() + 6.0, header.y + header.h / 2.0);
    icons::chevron(frame, arrow, 6.5, icons::Direction::Right, p.text_dim, clip);
    if let Some((name, _)) = app
        .settings
        .listed
        .plugin_page
        .and_then(|index| app.plugin_row(index))
    {
        let left = arrow.0 + 10.0;
        let text = ellipsize(
            frame,
            name,
            app.fonts.ui,
            (clip.right() - left - 4.0).max(0.0),
        );
        ui_text(frame, app, left, header, &text, p.text, clip);
    }
}

fn draw_plugin(app: &App, frame: &mut Frame<'_>, row: &SettingRow, index: usize, clip: Rect) {
    let Some((name, warning)) = app.plugin_row(index) else {
        return;
    };
    let detail = app
        .settings
        .listed
        .plugin_details
        .get(index)
        .map_or("", String::as_str);
    let p = &app.palette;
    let x = row.row.x + SETTINGS_INSET;
    let (top, bottom) = two_lines(Rect {
        h: SETTINGS_ROW_TALL,
        ..row.row
    });
    let menu = plugin_menu_rect(row.control);
    let gear = plugin_gear_rect(row.control);
    let room = description_room(row.row, gear);
    let name_x = if app.plugin_has_details(index) {
        let expanded = app.settings.listed.expanded_plugin == Some(index);
        icons::chevron(
            frame,
            (x + 3.0, top.y + top.h / 2.0),
            6.5,
            if expanded {
                icons::Direction::Down
            } else {
                icons::Direction::Right
            },
            p.text_dim,
            clip,
        );
        x + PLUGIN_SETTING_INDENT
    } else {
        x
    };
    let badge = app
        .settings
        .listed
        .plugin_details_page
        .get(index)
        .is_some_and(|info| info.update)
        .then(|| t!("settings-plugin-update-available"));
    let badge_w = badge.map_or(0.0, |text| {
        frame.measure(Font::ui(app.fonts.ui_small), text) + UPDATE_BADGE_PAD * 2.0
    });
    let name_room = (room - (name_x - x) - badge_w - UPDATE_BADGE_GAP).max(0.0);
    let name = ellipsize(frame, name, app.fonts.ui, name_room);
    let end = ui_text(frame, app, name_x, top, &name, p.text, clip);
    if let Some(text) = badge {
        let h = (top.h - 6.0).min(18.0);
        let pill = Rect::new(
            end + UPDATE_BADGE_GAP,
            (top.y + (top.h - h) / 2.0).round(),
            badge_w,
            h,
        );
        frame.rect_clipped(pill, 4.0, p.accent.alpha(p.accent.a * 0.16), clip);
        ui_text_small(
            frame,
            app,
            pill.x + UPDATE_BADGE_PAD,
            pill,
            text,
            p.accent,
            clip,
        );
    }
    let color = if warning { p.warning } else { p.text_muted };
    let lines = crate::layout::wrap_text(detail, room, |s| {
        frame.measure(Font::ui(app.fonts.ui_small), s)
    });
    for (i, line) in lines.into_iter().enumerate() {
        let at = Rect::new(x, bottom.y + i as f32 * SETTINGS_DESC_LINE, room, bottom.h);
        // 单独绘制分隔点，使它不受相邻文字的字形影响。
        let mut left = x;
        for piece in line.split_inclusive('·') {
            if let Some(text) = piece.strip_suffix('·') {
                left = ui_text_small(frame, app, left, at, text, color, clip);
                left = ui_text_small(frame, app, left, at, "·", color, clip);
            } else {
                ui_text_small(frame, app, left, at, piece, color, clip);
            }
        }
    }
    draw_row_button(app, frame, SettingsPart::PluginGear(index), gear, clip);
    draw_row_button(app, frame, SettingsPart::PluginMenu(index), menu, clip);
    if app.plugin_has_switch(index) {
        draw_switch(app, frame, row, clip);
    }
}

/// 「有可用更新」标记中文字左右的内边距（逻辑像素）。
const UPDATE_BADGE_PAD: f32 = 6.0;

/// 「有可用更新」标记与插件名之间的间距（逻辑像素）。
const UPDATE_BADGE_GAP: f32 = 8.0;

/// 绘制插件列表顶部的可用更新数与「全部更新」按钮。
fn draw_update_all_row(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let count = app.settings.listed.plugin_update_count();
    let room = description_room(row.row, row.control);
    let text = t!("settings-plugin-updates-available", count = count);
    let text = ellipsize(frame, &text, app.fonts.ui, room);
    let x = row.row.x + SETTINGS_INSET;
    ui_text(frame, app, x, row.row, &text, app.palette.text, clip);
    let enabled = !app.plugin_update_all_running();
    let hovered = enabled && app.settings.hover == Some(SettingsPart::Action(row.setting));
    draw_action_button(
        app,
        frame,
        row.control,
        &t!("settings-plugin-update-all", count = count),
        ButtonRole::Normal,
        enabled,
        hovered,
    );
}

fn draw_row_button(app: &App, frame: &mut Frame<'_>, part: SettingsPart, rect: Rect, clip: Rect) {
    let p = &*app.palette;
    let hovered = app.settings.hover == Some(part);
    let focused = matches!(part, SettingsPart::PluginGear(index)
        if app.settings.keyboard && app.focus == Focus::Settings
            && app.settings.selected == Setting::PluginGear(index));
    let open = matches!(part, SettingsPart::PluginMenu(index)
        if app.overlays.menu_button == Some(MenuButton::PluginMenu(index)));
    let pressed = app.pointer.settings_plugin_pressed == Some(part) && hovered;
    draw_button(frame, p, rect, clip, hovered, pressed || open);
    if focused {
        outline(frame, p.accent, rect, RADIUS_ROW, clip);
    }
    let color = if hovered || focused || open {
        p.text
    } else {
        p.text_muted
    };
    match part {
        SettingsPart::PluginGear(_) => icons::gear(frame, center(rect), color, clip),
        SettingsPart::PluginMenu(_) => icons::more(frame, center(rect), color, clip),
        _ => {}
    }
}

fn draw_plugin_header(
    app: &App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    index: usize,
    clip: Rect,
) {
    let Some((name, warning)) = app.plugin_row(index) else {
        return;
    };
    let Some(info) = app.settings.listed.plugin_details_page.get(index) else {
        return;
    };
    let p = &*app.palette;
    let x = row.row.x + SETTINGS_INSET;
    let font = Font::ui(app.fonts.ui);
    let right = app.plugin_doc_right(row, index);
    let buttons = plugin_doc_buttons(row.row, right, &info.docs, |text| frame.measure(font, text));
    for &(kind, rect) in &buttons {
        let hovered = app.settings.hover == Some(SettingsPart::PluginDoc(index, kind));
        let label = kind.label();
        draw_action_button(app, frame, rect, label, ButtonRole::Normal, true, hovered);
    }
    let edge = buttons.first().map_or(row.control, |&(_, rect)| rect);
    let room = description_room(row.row, edge);
    let (top, bottom) = two_lines(Rect {
        y: row.row.y + 4.0,
        ..row.row
    });
    let name_size = app.fonts.ui + 3.0;
    let name = ellipsize(frame, name, name_size, room);
    label(frame, app, name_size, (x, top), &name, p.text, clip);

    let font = app.fonts.ui_small;
    let mut left = x;
    for text in [
        info.version.as_deref(),
        info.id.as_deref(),
        Some(info.status.as_str()),
    ]
    .into_iter()
    .flatten()
    {
        if left >= x + room {
            break;
        }
        if left != x {
            left = ui_text_small(frame, app, left + 6.0, bottom, "·", p.text_dim, clip) + 6.0;
        }
        let color = if warning && text == info.status {
            p.warning
        } else {
            p.text_muted
        };
        let text = ellipsize(frame, text, font, (x + room - left).max(0.0));
        left = ui_text_small(frame, app, left, bottom, &text, color, clip);
    }
    if app.plugin_has_switch(index) {
        draw_switch(app, frame, row, clip);
    }
}

fn draw_muted(app: &App, frame: &mut Frame<'_>, row: Rect, text: &str, clip: Rect) {
    let text = ellipsize(frame, text, app.fonts.ui_small, row.w);
    ui_text_small(frame, app, row.x, row, &text, app.palette.text_muted, clip);
}

fn draw_details(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    text: &str,
    color: cpui_render::Color,
    clip: Rect,
) {
    let lines = plugin_detail_lines(row, text, |text| {
        frame.measure(Font::ui(app.fonts.ui_small), text)
    });
    let mut line = Rect::new(
        row.x + SETTINGS_INSET,
        row.y + 8.0,
        (row.w - SETTINGS_INSET * 2.0).max(0.0),
        SETTINGS_DESC_LINE,
    );
    for text in lines {
        ui_text_small(frame, app, line.x, line, text, color, line.intersect(clip));
        line.y += SETTINGS_DESC_LINE;
    }
}

fn draw_notice_row(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let x = row.row.x + SETTINGS_INSET;
    let (top, bottom) = two_lines(Rect {
        h: SETTINGS_ROW_TALL,
        ..row.row
    });
    let room = crate::layout::description_room(row.row, row.control);
    let title = ellipsize(
        frame,
        t!("settings-plugin-community-title"),
        app.fonts.ui,
        room,
    );
    ui_text(frame, app, x, top, &title, p.text, clip);
    let notice = t!("settings-plugin-community-notice");
    let lines = crate::layout::wrap_text(notice, room, |text| {
        frame.measure(Font::ui(app.fonts.ui_small), text)
    });
    for (i, line) in lines.into_iter().enumerate() {
        let at = Rect::new(x, bottom.y + i as f32 * SETTINGS_DESC_LINE, room, bottom.h);
        ui_text_small(frame, app, x, at, line, p.text_muted, clip);
    }
    let enabled = !app.community_loading();
    let hovered = enabled && app.settings.hover == Some(SettingsPart::Action(row.setting));
    draw_action_button(
        app,
        frame,
        row.control,
        t!("settings-plugin-community-refresh"),
        ButtonRole::Normal,
        enabled,
        hovered,
    );
}

fn draw_status_row(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let label = match &app.settings.listed.community.view {
        CommunityView::Loading => t!("settings-plugin-community-loading"),
        _ => t!("settings-plugin-community-empty"),
    };
    ui_text_small(
        frame,
        app,
        row.row.x + SETTINGS_INSET,
        row.row,
        label,
        p.text_muted,
        clip,
    );
}

fn draw_retry_row(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let x = row.row.x + SETTINGS_INSET;
    let (top, bottom) = two_lines(Rect {
        h: SETTINGS_ROW_TALL,
        ..row.row
    });
    let room = crate::layout::description_room(row.row, row.control);
    icons::warning(frame, (x + 6.0, top.y + top.h / 2.0), p.warning, clip);
    let heading = ellipsize(
        frame,
        t!("settings-plugin-error"),
        app.fonts.ui,
        (room - 18.0).max(0.0),
    );
    ui_text(frame, app, x + 18.0, top, &heading, p.warning, clip);
    let message = match &app.settings.listed.community.view {
        CommunityView::Error(message) => message.as_str(),
        _ => "",
    };
    let lines = crate::layout::wrap_text(message, room, |text| {
        frame.measure(Font::ui(app.fonts.ui_small), text)
    });
    for (i, line) in lines.into_iter().enumerate() {
        let at = Rect::new(x, bottom.y + i as f32 * SETTINGS_DESC_LINE, room, bottom.h);
        ui_text_small(frame, app, x, at, line, p.text_muted, clip);
    }
    let hovered = app.settings.hover == Some(SettingsPart::Action(row.setting));
    draw_action_button(
        app,
        frame,
        row.control,
        t!("settings-plugin-community-retry"),
        ButtonRole::Normal,
        true,
        hovered,
    );
}

fn draw_community_plugin(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    index: usize,
    clip: Rect,
) {
    let Some(item) = (match &app.settings.listed.community.view {
        CommunityView::Loaded(items) => items.get(index).cloned(),
        _ => None,
    }) else {
        return;
    };
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let x = row.row.x + SETTINGS_INSET;
    let (top, bottom) = two_lines(Rect {
        h: SETTINGS_ROW_TALL,
        ..row.row
    });
    let menu = crate::layout::plugin_menu_rect(row.control);
    let room = crate::layout::description_room(row.row, menu);
    let name = ellipsize(frame, &item.full_name, app.fonts.ui, room);
    ui_text(frame, app, x, top, &name, p.text, clip);

    let mut line_index = 0usize;
    if !item.description.is_empty() {
        let lines = crate::layout::wrap_text(&item.description, room, |text| {
            frame.measure(Font::ui(app.fonts.ui_small), text)
        });
        for line in lines {
            let at = Rect::new(
                x,
                bottom.y + line_index as f32 * SETTINGS_DESC_LINE,
                room,
                bottom.h,
            );
            ui_text_small(frame, app, x, at, line, p.text_muted, clip);
            line_index += 1;
        }
    }

    let meta_rect = Rect::new(
        x,
        bottom.y + line_index as f32 * SETTINGS_DESC_LINE,
        room,
        bottom.h,
    );
    let meta = ellipsize(frame, &item.meta, app.fonts.ui_small, room);
    ui_text_small(frame, app, x, meta_rect, &meta, p.text_dim, clip);
    line_index += 1;

    let url_rect = Rect::new(
        x,
        bottom.y + line_index as f32 * SETTINGS_DESC_LINE,
        room,
        bottom.h,
    );
    let url = ellipsize(frame, &item.html_url, app.fonts.ui_small, room);
    let end = ui_text_small(frame, app, x, url_rect, &url, p.accent, clip);
    let hit = Rect::new(x - 2.0, url_rect.y, (end - x + 4.0).max(0.0), url_rect.h);
    if app.settings.hover == Some(SettingsPart::CommunityUrl(index)) {
        let underline = Rect::new(x, (url_rect.bottom() - 4.0).round(), end - x, 1.0);
        frame.rect_clipped(underline, 0.0, p.accent, clip);
    }
    app.hits.community_urls.push((index, hit));

    if app.settings.hover == Some(SettingsPart::CommunityMenu(index)) {
        frame.rect_clipped(menu, RADIUS_ROW, p.hover, clip);
    }
    icons::more(
        frame,
        (menu.x + menu.w / 2.0, menu.y + menu.h / 2.0),
        p.text_muted,
        clip,
    );

    let (label, enabled) = if item.installed {
        (t!("settings-plugin-community-installed"), false)
    } else {
        (t!("settings-plugin-community-install"), true)
    };
    let hovered = enabled && app.settings.hover == Some(SettingsPart::Action(row.setting));
    draw_action_button(
        app,
        frame,
        row.control,
        label,
        ButtonRole::Normal,
        enabled,
        hovered,
    );
}

fn draw_remembered_empty(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    ui_text_small(
        frame,
        app,
        row.row.x + SETTINGS_INSET,
        row.row,
        t!("settings-plugin-remembered-empty"),
        p.text_muted,
        clip,
    );
}

/// 绘制插件设置页「快捷键」一组中的一行：左侧是标题，插件指定而不能修改的键在标题后注明，
/// 右侧是生效的键。能点击的行在悬停时铺浅色，插件未开启时文字为淡色。
fn draw_plugin_key(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let Some(line) = app.settings.listed.plugin_key(row.setting) else {
        return;
    };
    let p = &*app.palette;
    if line.row.is_some() && app.settings.hover == Some(SettingsPart::Action(row.setting)) {
        frame.rect_clipped(row.row.inset(4.0, 4.0), RADIUS_ROW, p.hover, clip);
    }
    let hovered = app.settings.hover == Some(SettingsPart::Action(row.setting));
    let right = super::keys::draw_keys(app, frame, row.row, &line.keys, hovered, clip);
    let color = if line.row.is_some() {
        p.text
    } else {
        p.text_muted
    };
    let left = row.row.x + SETTINGS_INSET;
    let room = (right - 10.0 - left).max(0.0);
    let title = ellipsize(frame, &line.title, app.fonts.ui, room);
    let end = ui_text(frame, app, left, row.row, &title, color, clip);
    let note_room = (right - 10.0 - end - 8.0).max(0.0);
    if line.fixed && note_room > 24.0 {
        let note = t!("settings-keys-plugin-assigned");
        let note = ellipsize(frame, note, app.fonts.ui_small, note_room);
        ui_text_small(frame, app, end + 8.0, row.row, &note, p.text_dim, clip);
    }
}

fn draw_remembered_value(
    app: &App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    plugin: usize,
    index: usize,
    clip: Rect,
) {
    let Some((title, value)) = app
        .settings
        .listed
        .plugin_remembered(plugin)
        .and_then(|info| info.remembered.get(index))
    else {
        return;
    };
    let p = &*app.palette;
    let left = row.row.x + SETTINGS_INSET;
    let right = row.row.right() - SETTINGS_INSET;
    let inner = (right - left).max(0.0);
    let max_val_w = (inner * 0.55).max(60.0);
    let value_text = ellipsize(frame, value, app.fonts.ui, max_val_w);
    let value_w = frame.measure(Font::ui(app.fonts.ui), &value_text);
    let title_room = (inner - value_w - 16.0).max(0.0);
    let title_text = ellipsize(frame, title, app.fonts.ui, title_room);
    ui_text(frame, app, left, row.row, &title_text, p.text, clip);
    ui_text(
        frame,
        app,
        right - value_w,
        row.row,
        &value_text,
        p.text_muted,
        clip,
    );
}
