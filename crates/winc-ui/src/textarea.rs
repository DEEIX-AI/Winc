//! Shared multiline text layout, selection, input method and caret rendering.

use cpui_render::{Color, Font, Frame, Rect};
use unicode_segmentation::UnicodeSegmentation;
use winc_theme::Palette;

use crate::field::{FieldView, TextField};

/// Rendering context supplied by the application.
pub struct TextAreaStyle<'a> {
    /// Font used for measurement and drawing.
    pub font: Font,
    /// Active interface palette.
    pub palette: &'a Palette,
    /// Input method composition text.
    pub preedit: &'a str,
    /// Byte offset of the input method caret.
    pub preedit_cursor: Option<usize>,
    /// Optical distance from the text center to the baseline.
    pub optical_center: f32,
    /// Current phase of the caret blink.
    pub caret_visible: bool,
}

/// Geometry produced while painting a text area.
#[derive(Default)]
pub struct AreaPaint {
    /// Input method candidate window position.
    pub caret: Option<Rect>,
    /// Region to invalidate when the caret blinks.
    pub blink: Option<Rect>,
}

impl TextAreaStyle<'_> {
    fn text(
        &self,
        frame: &mut Frame<'_>,
        x: f32,
        row: Rect,
        text: &str,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let baseline = (row.y + row.h / 2.0 + self.optical_center).round();
        frame.text(self.font, (x, baseline), text, color, clip)
    }

    fn caret(&self, frame: &mut Frame<'_>, x: f32, row: Rect, clip: Rect) -> Rect {
        let width = 1.5;
        let x = (x - width / 2.0).min(clip.right() - width);
        let rect = Rect::new(x, row.y + (row.h - 16.0) / 2.0, width, 16.0);
        if self.caret_visible {
            frame.rect_clipped(rect, 0.0, self.palette.caret, clip);
        }
        rect.intersect(clip)
    }
}

/// 多行输入框的行高（逻辑像素）。
pub const AREA_LINE: f32 = 20.0;

/// 多行输入框（[`TextField::multiline`]）按宽度折好的行：[`wrap_area_field`] 排一次，框的高度
/// 按它的行数定，再交给 [`draw_area_field`] 绘制：一帧里只测量一次宽度、只做一次折行。
pub struct AreaWrap {
    /// 排版用的文字：输入法组字中的文字插在光标处。
    display: String,
    /// 组字中的文字的字节数。
    preedit: usize,
    /// 每个显示行的起点（`display` 里的字节偏移）。
    row_starts: Vec<usize>,
    /// 组字文字的起点和终点：（行，x）；没有组字时都是光标的位置。
    preedit_span: ((u32, f32), (u32, f32)),
    /// 光标的位置：（行，x）。组字时位于输入法在组字文字中的光标处，输入法要求隐藏时为 `None`。
    caret: Option<(u32, f32)>,
    /// 每个字素边界的（输入框文字里的字节偏移，x），见 [`FieldView::stops`]。
    stops: Vec<(usize, f32)>,
    /// 每个边界在第几个显示行，见 [`FieldView::rows`]。
    rows: Vec<u32>,
    /// 因宽度不足而折行的各显示行的末尾，见 [`FieldView::ends`]。
    ends: Vec<(u32, usize, f32)>,
}

impl AreaWrap {
    /// 折行以后有几行。
    pub fn lines(&self) -> usize {
        self.row_starts.len()
    }
}

/// 折行过程中的一个字素边界：`display` 中的字节偏移、x 坐标和所在的显示行。
struct Boundary {
    pos: usize,
    x: f32,
    row: u32,
}

/// 把多行输入框 `field` 的文字按 `width` 折行，换行符开始新的一行；记下每个字素边界在哪一行、
/// 哪个位置（供点击、拖选和上下移动）。
///
/// 一行放不下时在最近的可折行处折行，整个词移到下一行；一个词比一行还宽时从放不下的字素处
/// 折行。哪里可以折行与编辑区相同（[`winc_core::wrap::can_break`]）：`，。）` 不放在行首，`（`
/// 不留在行末。有焦点时输入法组字中的文字插在光标处一起折行。
pub fn wrap_area_field(
    style: &TextAreaStyle<'_>,
    frame: &mut Frame<'_>,
    width: f32,
    field: &mut TextField,
    focused: bool,
) -> AreaWrap {
    let preedit = if focused { style.preedit } else { "" };
    let caret = field.caret();
    let pl = preedit.len();
    // 排版用的文字：组字中的文字插在光标处。记下的边界都换回输入框文字里的位置。
    let display = {
        let text = tabs_as_spaces(field.text());
        format!("{}{preedit}{}", &text[..caret], &text[caret..])
    };
    let to_field = |pos: usize| if pos <= caret { pos } else { pos - pl };
    let in_preedit = |pos: usize| pos > caret && pos <= caret + pl;

    // 复用上一帧的三张表，不必每帧重新分配。
    let mut stops = std::mem::take(&mut field.view.stops);
    let mut rows = std::mem::take(&mut field.view.rows);
    let mut ends = std::mem::take(&mut field.view.ends);
    stops.clear();
    rows.clear();
    ends.clear();
    let (mut x, mut row) = (0.0, 0u32);
    let mut all = vec![Boundary { pos: 0, x, row }];
    // 每个显示行的起点（排版文字里的字节偏移）。
    let mut row_starts = vec![0];
    // 当前行中最近一个可折行的边界在 `all` 中的下标，以及上一个字素的最后一个字符。
    let mut opportunity: Option<usize> = None;
    let mut previous: Option<char> = None;
    let widths = grapheme_widths(frame, style.font, &display);
    for ((start, grapheme), &w) in display.grapheme_indices(true).zip(&widths) {
        let end = start + grapheme.len();
        if grapheme == "\n" {
            row += 1;
            x = 0.0;
            row_starts.push(end);
            opportunity = None;
            previous = None;
            all.push(Boundary { pos: end, x, row });
            continue;
        }
        let first = grapheme.chars().next().unwrap_or(' ');
        if previous.is_some_and(|p| winc_core::wrap::can_break(p, first)) {
            opportunity = Some(all.len() - 1);
        }
        previous = grapheme.chars().next_back();
        // 放不下：从最近的可折行处起换到下一行；该行没有可折行处时只把这个字素换到下一行。
        // 折行处的边界归入下一行的开头，上一行末尾的位置另记在 `ends` 中。
        while x > 0.0 && x + w > width {
            let last = all.len() - 1;
            let at = opportunity.filter(|&i| all[i].x > 0.0).unwrap_or(last);
            let shift = all[at].x;
            if !in_preedit(all[at].pos) {
                ends.push((row, to_field(all[at].pos), shift));
            }
            row += 1;
            row_starts.push(all[at].pos);
            for boundary in &mut all[at..] {
                boundary.x -= shift;
                boundary.row = row;
            }
            x -= shift;
            opportunity = None;
        }
        x += w;
        all.push(Boundary { pos: end, x, row });
    }
    // 组字文字的起点和终点；没有组字时两者都是光标的位置。
    let place = |pos: usize| {
        let found = all.iter().find(|b| b.pos >= pos).or(all.last());
        found.map_or((0, 0.0), |b| (b.row, b.x))
    };
    let (mut pre_start, mut pre_end) = (place(caret), place(caret + pl));
    // 光标位于折行处并显示在上一行末尾。
    if pl == 0
        && field.caret_upstream()
        && let Some(&(row, _, x)) = ends.iter().find(|&&(_, pos, _)| pos == caret)
    {
        (pre_start, pre_end) = ((row, x), (row, x));
    }
    let caret_at = match pl {
        0 => Some(pre_end),
        _ => style
            .preedit_cursor
            .filter(|&at| preedit.is_char_boundary(at))
            .map(|at| place(caret + at)),
    };
    for boundary in all.iter().filter(|b| !in_preedit(b.pos)) {
        stops.push((to_field(boundary.pos), boundary.x));
        rows.push(boundary.row);
    }
    AreaWrap {
        display,
        preedit: pl,
        row_starts,
        preedit_span: (pre_start, pre_end),
        caret: caret_at,
        stops,
        rows,
        ends,
    }
}

/// 在 `area` 里绘制多行输入框 `field`：选区、文字、组字的下划线和光标，`wrap` 是按 `area` 的
/// 宽度折好的行（见 [`wrap_area_field`]）。
///
/// 文字超出高度时纵向滚动，使光标所在的行始终可见。
///
/// 有焦点时返回光标的矩形，供输入法候选框定位。
pub fn draw_area_field(
    style: &TextAreaStyle<'_>,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    wrap: AreaWrap,
    placeholder: &str,
    focused: bool,
) -> AreaPaint {
    let p = style.palette;
    let AreaWrap {
        display,
        preedit: pl,
        row_starts,
        preedit_span: (pre_start, pre_end),
        caret,
        stops,
        rows,
        ends,
    } = wrap;

    // 纵向滚动：光标或文字变了，光标（组字文字的末尾）所在的行露在区域里；都没变时保持
    // 滚轮设定的滚动量。滚动量不超出文字范围。
    let mut blink = None;
    let caret_row = pre_end.0;
    let visible = (area.h / AREA_LINE).floor().max(1.0) as u32;
    let last_row = row_starts.len() as u32 - 1;
    let follow = (field.caret(), display.len());
    let mut scroll = field.view.scroll;
    if field.view.follow != Some(follow) {
        let caret_top = caret_row as f32 * AREA_LINE;
        if caret_top < scroll {
            scroll = caret_top;
        } else if caret_row >= visible
            && caret_top + AREA_LINE > scroll + visible as f32 * AREA_LINE
        {
            scroll = (caret_row + 1 - visible) as f32 * AREA_LINE;
        }
    }
    let max = (last_row + 1).saturating_sub(visible) as f32 * AREA_LINE;
    let scroll = scroll.clamp(0.0, max);
    let top = area.y - scroll;
    field.view = FieldView {
        area,
        origin: area.x,
        scroll,
        stops,
        rows,
        ends,
        top,
        line_height: AREA_LINE,
        measured: None,
        follow: Some(follow),
        wheeled: None,
    };
    let view = &field.view;
    let band = |row: u32| Rect::new(area.x, top + row as f32 * AREA_LINE, area.w, AREA_LINE);

    if display.is_empty() {
        style.text(frame, area.x, band(0), placeholder, p.text_dim, area);
        // 光标与输入文字后的位置相同，位于文字起点，不向左越出文字区域。
        if focused {
            blink = Some(style.caret(frame, area.x, band(0), area.inset(-3.0, 0.0)));
        }
        return AreaPaint {
            caret: focused.then(|| Rect::new(area.x, area.y + 2.0, 2.0, 16.0)),
            blink,
        };
    }

    // 选区：逐行绘制（有选区时没有组字，边界就是输入框里的位置）。边界按行排列，逐行向下计算。
    let (from, to) = field.selection();
    if from != to {
        let color = if focused {
            p.selection
        } else {
            p.selected_inactive
        };
        let mut start = 0;
        for r in 0..=last_row {
            let end = start + view.rows[start..].partition_point(|&row| row <= r);
            let in_row = &view.stops[start..end];
            start = end;
            let (Some(first), Some(last)) = (in_row.first(), in_row.last()) else {
                continue;
            };
            let (a, b) = (from.max(first.0), to.min(last.0));
            // 这一行里有选中的字，或者选区跨过了这一行末尾的换行符。
            let crosses_end = from <= last.0 && to > last.0;
            if a >= b && !crosses_end {
                continue;
            }
            let x_at = |pos: usize| in_row.iter().find(|s| s.0 >= pos).map_or(last.1, |s| s.1);
            // 选区跨过行尾时多绘制 6 逻辑像素，表示换行符也被选中。
            let tail = if to > last.0 { 6.0 } else { 0.0 };
            let (x0, x1) = (area.x + x_at(a), area.x + x_at(b) + tail);
            let rect = Rect::new(x0, band(r).y + 1.0, (x1 - x0).max(2.0), AREA_LINE - 2.0);
            frame.rect_clipped(rect, 3.0, color, area);
        }
    }

    // 文字：每个显示行一段，从这一行的起点到下一行的起点，去掉行尾的换行符。
    let color = if focused { p.text } else { p.text_muted };
    for (r, &start) in row_starts.iter().enumerate() {
        let end = row_starts.get(r + 1).copied().unwrap_or(display.len());
        let segment = display[start..end].trim_end_matches('\n');
        let line = band(r as u32);
        if line.bottom() > area.y && line.y < area.bottom() {
            style.text(frame, area.x, line, segment, color, area);
        }
    }

    // 组字文字下面一道强调色的下划线（跨行时每行各绘制一段）。
    if pl > 0 {
        for r in pre_start.0..=pre_end.0 {
            let x0 = if r == pre_start.0 { pre_start.1 } else { 0.0 };
            let x1 = if r == pre_end.0 { pre_end.1 } else { area.w };
            let line = band(r);
            let underline = Rect::new(area.x + x0, line.y + line.h / 2.0 + 8.0, x1 - x0, 1.0);
            frame.rect_clipped(underline, 0.0, p.accent, area);
        }
    }

    if let Some((row, x)) = caret.filter(|_| focused && from == to) {
        blink = Some(style.caret(frame, area.x + x, band(row), area.inset(-3.0, 0.0)));
    }
    let (row, x) = caret.unwrap_or(pre_end);
    AreaPaint {
        caret: focused.then(|| Rect::new(area.x + x, band(row).y + 2.0, 2.0, 16.0)),
        blink,
    }
}

/// 返回绘制用的文字：制表符换成空格。两者都占一个字节，字素边界的字节偏移不变。
pub fn tabs_as_spaces(text: &str) -> std::borrow::Cow<'_, str> {
    match text.contains('\t') {
        true => text.replace('\t', " ").into(),
        false => text.into(),
    }
}

/// 返回 `text` 中每个字素按字体 `font` 绘制时所占的宽度（逻辑像素），换行符为 0。
///
/// 界面文字整行排版，有字距调整和连字：单独量每个字素再相加，会与绘制出的位置错开。每段（两个
/// 换行符之间）各按一行排版。
pub fn grapheme_widths(frame: &mut Frame<'_>, font: Font, text: &str) -> Vec<f32> {
    let mut widths = Vec::new();
    for (k, paragraph) in text.split('\n').enumerate() {
        if k > 0 {
            widths.push(0.0);
        }
        let chars: Vec<char> = paragraph.chars().collect();
        let advances = frame.advances(font, &chars);
        let mut at = 0;
        for grapheme in paragraph.graphemes(true) {
            let n = grapheme.chars().count();
            widths.push(advances[at..at + n].iter().sum());
            at += n;
        }
    }
    widths
}
