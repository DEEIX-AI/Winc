//! 社区插件列表子视图的行绘制：提示与刷新、错误与重试、加载与空状态，以及社区仓库行。

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::two_lines;
use crate::app::App;
use crate::icons;
use crate::layout::{CommunityView, Setting, SettingRow, SettingsPart};
use crate::theme::*;
use crate::view::{ButtonRole, draw_action_button, ellipsize, ui_text, ui_text_small};

/// 绘制社区插件子视图的一行，返回是否已由本函数处理。
pub(super) fn draw_community_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    clip: Rect,
) -> bool {
    match row.setting {
        Setting::CommunityRefresh => {
            draw_notice_row(app, frame, row, clip);
            true
        }
        Setting::CommunityStatus => {
            draw_status_row(app, frame, row, clip);
            true
        }
        Setting::CommunityRetry => {
            draw_retry_row(app, frame, row, clip);
            true
        }
        Setting::CommunityPlugin(index) => {
            draw_community_plugin(app, frame, row, index, clip);
            true
        }
        _ => false,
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
