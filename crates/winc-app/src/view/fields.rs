//! Input field painting adapters for the application.

use super::*;
pub(super) use winc_ui::textarea::{AREA_LINE, AreaWrap};
use winc_ui::textarea::{TextAreaStyle, grapheme_widths, tabs_as_spaces};

pub(super) fn textarea_style(app: &App) -> TextAreaStyle<'_> {
    TextAreaStyle {
        font: Font::ui(app.fonts.ui),
        palette: &app.palette,
        preedit: &app.ime.field_preedit,
        preedit_cursor: app.preedit_cursor(&app.ime.field_preedit),
        optical_center: optical_center(app, app.fonts.ui),
        caret_visible: app.blink.visible,
    }
}

pub(super) fn wrap_area_field(
    app: &App,
    frame: &mut Frame<'_>,
    width: f32,
    field: &mut TextField,
    focused: bool,
) -> AreaWrap {
    winc_ui::textarea::wrap_area_field(&textarea_style(app), frame, width, field, focused)
}

pub(super) fn draw_area_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    wrap: AreaWrap,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    let painted = winc_ui::textarea::draw_area_field(
        &textarea_style(app),
        frame,
        area,
        field,
        wrap,
        placeholder,
        focused,
    );
    if let Some(rect) = painted.blink {
        app.note_blink_rect(rect);
    }
    painted.caret
}

/// 输入光标的宽度（逻辑像素）。
const CARET_W: f32 = 1.5;

/// 绘制输入光标：在 `row` 内垂直居中，不超出 `clip`。
///
/// `x` 是字素边界的横坐标，光标以该边界为中线：两侧的字形都不被光标遮住。
fn draw_field_caret(app: &App, frame: &mut Frame<'_>, p: &Palette, x: f32, row: Rect, clip: Rect) {
    let x = (x - CARET_W / 2.0).min(clip.right() - CARET_W);
    let rect = Rect::new(x, row.y + (row.h - 16.0) / 2.0, CARET_W, 16.0);
    app.note_blink_rect(rect.intersect(clip));
    if app.blink.visible {
        frame.rect_clipped(rect, 0.0, p.caret, clip);
    }
}

/// 遮盖输入框中一个圆点占的宽度（逻辑像素）。
const MASK_W: f32 = 10.0;
/// 遮盖输入框中圆点的直径（逻辑像素）：不随字体变化，圆点大小在各平台上一致。
const MASK_DOT: f32 = 6.0;

/// 从 `x` 起绘制 `count` 个圆点，返回末尾的横坐标。
fn draw_mask(frame: &mut Frame<'_>, x: f32, area: Rect, count: usize, color: Color) -> f32 {
    let y = area.y + (area.h - MASK_DOT) / 2.0;
    for i in 0..count {
        let dot_x = x + i as f32 * MASK_W + (MASK_W - MASK_DOT) / 2.0;
        let dot = Rect::new(dot_x, y, MASK_DOT, MASK_DOT);
        frame.rect_clipped(dot, MASK_DOT / 2.0, color, area);
    }
    x + count as f32 * MASK_W
}

/// 绘制浮动条中的一个输入框：选区、文本、输入法组字和光标。
///
/// 文本比 `area` 宽时横向滚动，使光标始终可见。同时把本次绘制的几何信息写入 `field.view`，
/// 供点击和拖选时使用。失去焦点时文字变淡并保留非活动选区。
///
/// 有焦点时返回光标的矩形，供输入法候选框定位。
pub(super) fn draw_bar_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    draw_single_line_field(app, frame, area, field, placeholder, focused, true)
}

/// 绘制表单中的一个单行输入框：选区、文本、输入法组字和光标。
///
/// 复用单行输入框的测量、横向滚动、组字与光标逻辑，但失去焦点时不绘制选区，且已有取值
/// 保持正文文字颜色，仅空输入框以淡色显示占位文字。
pub(super) fn draw_form_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    draw_single_line_field(app, frame, area, field, placeholder, focused, false)
}

fn draw_single_line_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
    dim_unfocused: bool,
) -> Option<Rect> {
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui);
    let put = |frame: &mut Frame<'_>, x: f32, text: &str, color: Color| {
        ui_text(frame, app, x, area, text, color, area)
    };
    let preedit = if focused {
        app.ime.field_preedit.as_str()
    } else {
        ""
    };
    // 遮盖输入框把每个字素绘制为一个圆点，输入法组字中的文本同样遮盖。
    let masked = field.is_masked();
    let count = |text: &str| text.graphemes(true).count();

    // 记录每个字素簇（grapheme）边界相对文本起点的 x 偏移（逻辑像素）。文字和字号都没变时沿用
    // 上一帧量好的结果（`FieldView::measured`）：输入框每帧都画，文字很长时测量是主要开销。
    let mut stops = std::mem::take(&mut field.view.stops);
    let size = font.size;
    let fresh = field
        .view
        .measured
        .as_ref()
        .is_some_and(|(text, at)| text == field.text() && *at == size);
    if !fresh || stops.is_empty() {
        stops.clear();
        let mut width = 0.0;
        stops.push((0, 0.0));
        let widths = match masked {
            true => Vec::new(),
            false => grapheme_widths(frame, font, &tabs_as_spaces(field.text())),
        };
        for (k, (start, grapheme)) in field.text().grapheme_indices(true).enumerate() {
            width += widths.get(k).copied().unwrap_or(MASK_W);
            stops.push((start + grapheme.len(), width));
        }
        field.view.measured = Some((field.text().to_owned(), size));
    }
    let width = stops.last().map_or(0.0, |&(_, x)| x);

    // 仅当光标（连同输入法组字中的文本）超出可见范围时才横向滚动；文本变短时滚动量相应回收。
    let caret_x = stops[stops.partition_point(|&(pos, _)| pos < field.caret())].1;
    let preedit_w = if masked {
        count(preedit) as f32 * MASK_W
    } else {
        frame.measure(font, preedit)
    };
    let room = area.w - 4.0;
    let mut scroll = field.view.scroll;
    // 滚轮滚动之后，光标和文字都未变化时不跟随光标。
    let here = (field.caret(), field.text().len());
    let wheeled = field
        .view
        .wheeled
        .filter(|&at| at == here && preedit.is_empty());

    if wheeled.is_none() {
        if caret_x + preedit_w - scroll > room {
            scroll = caret_x + preedit_w - room;
        }
        scroll = scroll.min(caret_x);
    }

    scroll = scroll.min((width + preedit_w - room).max(0.0)).max(0.0);
    let origin = area.x - scroll;
    field.view = FieldView {
        area,
        origin,
        scroll,
        stops,
        measured: field.view.measured.take(),
        wheeled,
        ..FieldView::default()
    };

    let text = tabs_as_spaces(field.text());
    let text = text.as_ref();
    let caret_rect = |x: f32| Rect::new(x, area.y + (area.h - 16.0) / 2.0, 2.0, 16.0);

    if text.is_empty() && preedit.is_empty() {
        let shown = fit(frame, placeholder, app.fonts.ui, area.w, false);
        ui_text(frame, app, area.x, area, &shown, p.text_dim, area);

        // 没有文本时，光标绘制在占位文本左侧，不覆盖占位文本的第一个字符。
        if focused {
            draw_field_caret(app, frame, p, area.x - 3.0, area, area.inset(-3.0, 0.0));
        }

        return focused.then(|| caret_rect(area.x));
    }

    let (from, to) = field.selection();

    if from != to && (focused || dim_unfocused) {
        let (x0, x1) = (origin + field.view.x_of(from), origin + field.view.x_of(to));
        let rect = Rect::new(x0, area.y + (area.h - 20.0) / 2.0, x1 - x0, 20.0);
        let color = if focused {
            p.selection
        } else {
            p.selected_inactive
        };
        frame.rect_clipped(rect, 3.0, color, area);
    }

    // 输入法组字中的文本插在光标处，绘制在光标前后两段文本之间。
    let color = if focused || !dim_unfocused {
        p.text
    } else {
        p.text_muted
    };
    let (before, after) = text.split_at(field.caret());
    let mut x = if masked {
        draw_mask(frame, origin, area, count(before), color)
    } else {
        put(frame, origin, before, color)
    };

    // 光标：组字时位于输入法在组字文字中的光标处，输入法要求隐藏时不显示。
    let mut caret = Some(x);
    if !preedit.is_empty() {
        let start = x;
        x = if masked {
            draw_mask(frame, x, area, count(preedit), p.text)
        } else {
            put(frame, x, preedit, p.text)
        };
        let underline = Rect::new(start, area.y + area.h / 2.0 + 8.0, x - start, 1.0);
        frame.rect_clipped(underline, 0.0, p.accent, area);
        caret = app.preedit_cursor(preedit).map(|at| {
            let head = &preedit[..at];
            match masked {
                true => start + count(head) as f32 * MASK_W,
                false => start + frame.measure(font, head),
            }
        });
    }

    if masked {
        draw_mask(frame, x, area, count(after), color);
    } else {
        put(frame, x, after, color);
    }

    // 有选区时不显示光标，选区本身已指示位置。
    if let Some(caret) = caret.filter(|_| focused && from == to) {
        draw_field_caret(app, frame, p, caret, area, area.inset(-3.0, 0.0));
    }

    focused.then(|| caret_rect(caret.unwrap_or(x)))
}
