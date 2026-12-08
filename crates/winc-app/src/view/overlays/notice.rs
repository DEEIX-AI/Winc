//! 编辑区右上角的提示条。

use super::*;

/// 绘制提示 `notice`：靠在所在区域（[`App::overlay_area`]）的右侧，上边位于 `top`。
///
/// 左侧是提示种类的图标，正在进行的事情为转动的图标。有说明时以小字号淡色写在消息下方，提示条
/// 随之加高。消息和说明放不下时从中间截短，使提示条不超出所在区域。右侧依次是按钮（如「查看
/// 输出」）和关闭按钮，在提示条中垂直居中；正在进行的事情由「取消」结束，没有关闭按钮。
pub(super) fn draw_notice(
    app: &App,
    frame: &mut Frame<'_>,
    notice: &Notice,
    top: f32,
) -> NoticeHit {
    let p = &*app.palette;
    let area = app.overlay_area();
    let (size, small) = (app.fonts.ui, app.fonts.ui_small);
    let label = notice.action.as_ref().map(NoticeAction::label);
    let button_w = label.map_or(0.0, |label| {
        frame.measure(Font::ui(size), label) + 16.0 + 8.0
    });
    let closable = !notice.busy();
    let close_w = if closable { BUTTON_SMALL + 6.0 } else { 0.0 };
    // 左侧留给图标，文字右边留 16。
    let pad = NOTICE_TEXT_X + 16.0;
    let room = (area.w - 2.0 * NOTICE_MARGIN - 20.0 - pad - button_w - close_w).max(0.0);
    let message = ellipsize(frame, &notice.text, size, room);
    let detail = (notice.detail.as_deref()).map(|detail| ellipsize(frame, detail, small, room));
    let text_w = frame.measure(Font::ui(size), &message).max(
        detail
            .as_ref()
            .map_or(0.0, |detail| frame.measure(Font::ui(small), detail)),
    );
    let width = text_w + pad + button_w + close_w;
    // 消息一行与上边的距离不随说明变化；说明一行的高度为小字号的行高，提示条加高同样的高度。
    let detail_h = detail
        .as_ref()
        .map_or(0.0, |_| (small * LINE_HEIGHT_RATIO).round());
    let x = area.right() - NOTICE_MARGIN - width;
    let rect = Rect::new(x, top.round(), width, NOTICE_H + detail_h);
    let line_h = (size * LINE_HEIGHT_RATIO).round();
    let message_row = Rect::new(rect.x, rect.y + (NOTICE_H - line_h) / 2.0, rect.w, line_h);

    // 浮层统一用白底卡片，只用图标的颜色区分提示的种类，不整块铺底色。
    draw_card(frame, p, rect, RADIUS_BAR, p.popup_bg);
    let icon = (
        rect.x + NOTICE_ICON_X,
        text_icon_center_y(app, message_row, size, &message),
    );
    if notice.busy() {
        icons::refresh_turned(frame, icon, icons::spin_turn(), p.text_muted, rect);
    } else {
        draw_kind_icon(app, frame, notice.kind, icon, rect);
    }
    let text_x = rect.x + NOTICE_TEXT_X;
    ui_text(frame, app, text_x, message_row, &message, p.text, rect);
    if let Some(detail) = &detail {
        let row = Rect::new(rect.x, message_row.bottom(), rect.w, detail_h);
        ui_text_small(frame, app, text_x, row, detail, p.text_muted, rect);
    }

    let y = rect.y + (rect.h - BUTTON_SMALL) / 2.0;
    let close = closable.then(|| {
        let close = Rect::new(
            rect.right() - 6.0 - BUTTON_SMALL,
            y,
            BUTTON_SMALL,
            BUTTON_SMALL,
        );
        let hovered = app.pointer.hover == Hover::NoticeClose(notice.id);
        draw_button(frame, p, close, rect, hovered, false);
        let center = (close.x + close.w / 2.0, close.y + close.h / 2.0);
        icons::close(frame, center, 6.0, p.text_muted, close);
        close
    });
    let button = label.map(|label| {
        let w = button_w - 8.0;
        let button = Rect::new(rect.right() - close_w - 8.0 - w, y, w, BUTTON_SMALL);
        let hovered = app.pointer.hover == Hover::NoticeButton(notice.id);
        draw_button(frame, p, button, rect, hovered, false);
        ui_text(frame, app, button.x + 8.0, button, label, p.accent, rect);
        button
    });
    NoticeHit {
        id: notice.id,
        card: rect,
        button,
        close,
    }
}
