//! 编辑建议的预览：原文中被去掉的部分和其后新增的行，以及预览不在可见范围内时的提示。

use winc_editor::EditSuggestion;
use winc_i18n::t;

use super::*;

/// 提示的高度、左右内边距及与文本区边缘的距离（逻辑像素）。
const HINT_H: f32 = 24.0;
const HINT_PAD: f32 = 10.0;
const HINT_GAP: f32 = 8.0;

impl Screen<'_> {
    /// 在行 `row` 处绘制编辑建议 `shown`：给被修改或删除的行铺底色，在锚点行之后绘制新内容。
    pub(super) fn draw_suggestion(
        &self,
        frame: &mut Frame<'_>,
        row: &Row<'_>,
        shown: &EditSuggestion,
    ) {
        let (p, clip) = (&*self.app.palette, self.text_rect);
        let extra = match row.line == shown.anchor {
            true => shown.rows(),
            false => 0,
        };
        let real = self.doc.rows_of(row.line).saturating_sub(extra);
        let band = |y: f32, rows: usize| Rect::new(clip.x, y, clip.w, rows as f32 * self.lh);
        if shown.old.contains(&row.line) {
            let shade = p.diff_deleted;
            frame.rect_clipped(band(row.y, real), 0.0, shade.line, clip);
            for range in &shown.removed {
                if range.start < row.line_end && range.end > row.line_start {
                    let start = range.start.max(row.line_start);
                    let end = range.end.min(row.line_end);
                    self.spans(row, start, end, &mut |top, x0, x1| {
                        diff::draw_word_mark(frame, (x0, x1), (top, self.lh), shade.word, clip);
                    });
                }
            }
        }
        if extra == 0 {
            return;
        }
        let shade = p.diff_added;
        let rule = self.doc.cell_rule(self.tab_width);
        let axis = self.app.metrics.text_x(row.x0);
        let mut at = real;
        for line in &shown.lines {
            for part in 0..line.breaks.rows() {
                let down = at as f32 * self.lh;
                at += 1;
                let y = row.y + down;
                if y > clip.bottom() {
                    return;
                }
                if y + self.lh < clip.y {
                    continue;
                }
                frame.rect_clipped(band(y, 1), 0.0, shade.line, clip);
                let range = line.breaks.range(part, line.chars.len());
                let indent = line.breaks.indent_units(part);
                let gaps = text::Gaps::NONE;
                let chars = &line.chars[range.clone()];
                let x = text::RowX::segment(chars, indent, rule, gaps, range.start);
                for added in &line.added {
                    let (from, to) = (added.start.max(range.start), added.end.min(range.end));
                    if from < to {
                        let at = |col: usize| axis.x(x.x_of(col - range.start));
                        let span = (at(from), at(to));
                        diff::draw_word_mark(frame, span, (y, self.lh), shade.word, clip);
                    }
                }
                let style = LineStyle {
                    tokens: &line.tokens,
                    faded: &[],
                    brackets: &[],
                };
                let origin = (row.x0, row.baseline + down);
                let run = (&line.chars[..], range);
                draw_glyph_run(self.app, frame, run, style, origin, (&x, gaps), clip);
            }
        }
    }
}

/// 编辑建议不在可见范围内时，在文本区靠近它的一侧提示按 `Tab` 前往。
pub(super) fn draw_away_hint(app: &App, frame: &mut Frame<'_>) {
    if app.panes.drawing_background {
        return;
    }
    let Some((line, above)) = app.edit_suggestion_away() else {
        return;
    };
    let (p, area) = (&*app.palette, app.layout.text);
    let label = t!("edit-suggestion-away", line = line + 1);
    let width = frame.measure(Font::ui(app.fonts.ui), &label) + 2.0 * HINT_PAD;
    let y = match above {
        true => area.y + HINT_GAP,
        false => area.bottom() - HINT_GAP - HINT_H,
    };
    let card = Rect::new(area.x + (area.w - width) / 2.0, y, width, HINT_H);
    draw_card_frame(frame, p, card, RADIUS_POPUP);
    frame.rounded(card, RADIUS_POPUP, p.popup_bg);
    ui_text(frame, app, card.x + HINT_PAD, card, &label, p.text, card);
}
