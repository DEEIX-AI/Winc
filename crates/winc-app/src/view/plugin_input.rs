//! 插件运行时输入模态对话框的绘制。

use cpui_render::{Frame, Rect};
use winc_config::plugin::InputType;
use winc_i18n::t;

use super::*;
use crate::layout::{PluginInputLayout, PluginInputPart};

/// 控件外环与键盘焦点细线向字段视口外侧扩出的裁剪余量（逻辑像素）。
const FIELD_RING_OUTSET: f32 = 4.0;

/// 绘制插件运行时输入对话框：淡遮罩与居中卡片。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let layout = app.plugin_input_layout();
    let p = &*app.palette;
    let covered = frame.covered(layout.card, RADIUS_CARD);
    frame.rect_except(app.layout.window, 0.0, p.scrim, covered);
    draw_card_frame(frame, p, layout.card, RADIUS_CARD);
    draw_card(app, frame, &layout);
}

fn draw_card(app: &mut App, frame: &mut Frame<'_>, layout: &PluginInputLayout) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let Some(dialog) = app.overlays.plugin_input.as_ref() else {
        return;
    };
    let title = dialog.title.clone();
    let subtitle = dialog.plugin_name.clone();
    let hover = dialog.hover;
    let focus = dialog.focus;
    let remember = dialog.remember;
    let confirm_label = dialog.confirm_label();
    let confirm_enabled = dialog.all_valid();
    let scroll = dialog.scroll;

    let card = layout.card;
    frame.rounded(card, RADIUS_CARD, p.editor_bg);

    // 标题行与副标题行。
    let title_text = ellipsize(frame, &title, app.fonts.ui, layout.title.w);
    ui_text(
        frame,
        app,
        layout.title.x,
        layout.title,
        &title_text,
        p.text,
        card,
    );
    let subtitle_text = ellipsize(frame, &subtitle, app.fonts.ui_small, layout.subtitle.w);
    ui_text_small(
        frame,
        app,
        layout.subtitle.x,
        layout.subtitle,
        &subtitle_text,
        p.text_muted,
        card,
    );
    draw_button(
        frame,
        p,
        layout.close,
        card,
        hover == Some(PluginInputPart::Close),
        false,
    );
    icons::close(frame, center(layout.close), 7.0, p.text_muted, layout.close);

    // 字段区，超过 8 项时在视口内裁剪并绘制滚动滑块，裁剪范围留出外环余量。
    let viewport = layout.viewport;
    let field_clip = viewport
        .inset(-FIELD_RING_OUTSET, -FIELD_RING_OUTSET)
        .intersect(card);
    let field_count = layout.rows.len();
    for index in 0..field_count {
        let row = &layout.rows[index];
        if row.bounds.bottom() + FIELD_RING_OUTSET < field_clip.y
            || row.bounds.y - FIELD_RING_OUTSET > field_clip.bottom()
        {
            continue;
        }
        draw_field_row(app, frame, index, row, field_clip, hover, focus);
    }
    if layout.max_scroll > 0.0 && viewport.h > 0.0 {
        let h = (viewport.h * viewport.h / layout.content_height).max(16.0);
        let y = viewport.y + (viewport.h - h) * (scroll / layout.max_scroll).clamp(0.0, 1.0);
        let thumb = Rect::new(card.right() - 7.0, y, 3.0, h);
        frame.rect_clipped(thumb, 1.5, p.text_dim.alpha(0.5), card);
    }

    // 底部：左下角记住勾选框，右下角取消与主按钮。
    if let Some(rect) = layout.remember {
        let room = (rect.w - 22.0).max(0.0);
        let label = ellipsize(
            frame,
            t!("settings-plugin-input-remember"),
            app.fonts.ui,
            room,
        );
        draw_check_option(app, frame, rect, &label, remember);
    }
    draw_action_button(
        app,
        frame,
        layout.cancel,
        t!("settings-plugin-input-cancel"),
        ButtonRole::Normal,
        true,
        hover == Some(PluginInputPart::Cancel),
    );
    draw_action_button(
        app,
        frame,
        layout.confirm,
        confirm_label,
        ButtonRole::Primary,
        confirm_enabled,
        hover == Some(PluginInputPart::Confirm),
    );

    // 非文本控件上的键盘焦点细线，与已有功能对话框保持一致。
    let (ring, clip) = match focus {
        PluginInputPart::Field(index) => {
            let kind = app
                .overlays
                .plugin_input
                .as_ref()
                .and_then(|d| d.fields.get(index))
                .map(|f| f.spec.kind);
            match (kind, layout.rows.get(index)) {
                (Some(InputType::Boolean), Some(row)) => (
                    Some(Rect::new(
                        row.control.x - 1.0,
                        row.control.y + row.control.h / 2.0 - 7.0,
                        14.0,
                        14.0,
                    )),
                    field_clip,
                ),
                (Some(InputType::Choice), Some(row)) => (Some(row.control), field_clip),
                _ => (None, card),
            }
        }
        PluginInputPart::Browse(index) => (
            layout.rows.get(index).and_then(|row| row.browse),
            field_clip,
        ),
        PluginInputPart::Remember => (
            layout
                .remember
                .map(|row| Rect::new(row.x - 1.0, row.y + row.h / 2.0 - 7.0, 14.0, 14.0)),
            card,
        ),
        PluginInputPart::Cancel => (Some(layout.cancel), card),
        PluginInputPart::Confirm => (Some(layout.confirm), card),
        PluginInputPart::Close => (None, card),
    };
    if let Some(rect) = ring {
        super::dialog::focus_outline(
            frame,
            rect.inset(-2.0, -2.0),
            RADIUS_ROW + 2.0,
            p.accent,
            clip,
        );
    }
}

fn draw_field_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    index: usize,
    row: &crate::layout::PluginInputRowLayout,
    clip: Rect,
    hover: Option<PluginInputPart>,
    focus: PluginInputPart,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let Some(dialog) = app.overlays.plugin_input.as_ref() else {
        return;
    };
    let Some(field) = dialog.fields.get(index) else {
        return;
    };
    let title = field.spec.title.clone();
    let description = field.spec.description.clone();
    let placeholder = field.spec.placeholder.clone();
    let kind = field.spec.kind;
    let checked = field.checked;
    let choice = field.choice.clone();
    let error = field.visible_error().map(str::to_owned);
    let has_error = error.is_some();
    let focused =
        app.focus == crate::app::Focus::PluginInput && focus == PluginInputPart::Field(index);

    // 左侧标题。
    let label = ellipsize(frame, &title, app.fonts.ui, row.label.w);
    ui_text(frame, app, row.label.x, row.label, &label, p.text, clip);

    // 右侧控件，裁剪到包含外环余量的字段视口内部。
    frame.within(clip, |frame| {
        match kind {
            InputType::Boolean => {
                draw_check_option(app, frame, row.control, "", checked);
            }
            InputType::Choice => {
                field_box(app, frame, row.control, p.editor_bg, false, has_error);
                if hover == Some(PluginInputPart::Field(index)) {
                    frame.rounded(row.control, RADIUS_ROW, p.hover);
                }
                let area = row.control.inset(DIALOG_FIELD_INSET, 0.0);
                let arrows = (area.right() - 3.0, row.control.y + row.control.h / 2.0);
                icons::up_down(frame, arrows, p.text_dim, clip);
                let text = truncate_end(frame, &choice, app.fonts.ui, (area.w - 20.0).max(0.0));
                let color = if has_error { p.error } else { p.text };
                ui_text(frame, app, area.x, row.control, &text, color, clip);
            }
            InputType::Text
            | InputType::Number
            | InputType::File
            | InputType::Folder
            | InputType::SaveFile => {
                field_box(app, frame, row.control, p.editor_bg, focused, has_error);
                let area = row.control.inset(DIALOG_FIELD_INSET, 0.0);
                if let Some(mut dialog) = app.overlays.plugin_input.take() {
                    let caret = if let Some(field) = dialog.fields.get_mut(index) {
                        draw_form_field(app, frame, area, &mut field.text, &placeholder, focused)
                    } else {
                        None
                    };
                    app.overlays.plugin_input = Some(dialog);
                    if caret.is_some() {
                        app.ime.cursor = caret;
                    }
                }
                if let Some(browse) = row.browse {
                    draw_action_button(
                        app,
                        frame,
                        browse,
                        t!("settings-plugin-input-browse"),
                        ButtonRole::Normal,
                        true,
                        hover == Some(PluginInputPart::Browse(index)),
                    );
                }
            }
        }
        if let (Some(rect), Some(message)) = (row.error, error.as_deref()) {
            let text = ellipsize(frame, message, app.fonts.ui_small, rect.w);
            ui_text_small(frame, app, rect.x, rect, &text, p.error, clip);
        }
        if let Some(rect) = row.description {
            let text = ellipsize(frame, &description, app.fonts.ui_small, rect.w);
            ui_text_small(frame, app, rect.x, rect, &text, p.text_muted, clip);
        }
    });
}
