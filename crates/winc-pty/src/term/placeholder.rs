//! 以单元格颜色和组合字符指定的图片区域。

use super::row::{Cell, Extra};
use super::width::cells;
use crate::protocol::{Color, Line, Style};

/// 占一格的图片占位符。
pub const PLACEHOLDER: char = '\u{10eeee}';

const DIACRITICS: [u32; 297] = [
    0x305, 0x30d, 0x30e, 0x310, 0x312, 0x33d, 0x33e, 0x33f, 0x346, 0x34a, 0x34b, 0x34c, 0x350,
    0x351, 0x352, 0x357, 0x35b, 0x363, 0x364, 0x365, 0x366, 0x367, 0x368, 0x369, 0x36a, 0x36b,
    0x36c, 0x36d, 0x36e, 0x36f, 0x483, 0x484, 0x485, 0x486, 0x487, 0x592, 0x593, 0x594, 0x595,
    0x597, 0x598, 0x599, 0x59c, 0x59d, 0x59e, 0x59f, 0x5a0, 0x5a1, 0x5a8, 0x5a9, 0x5ab, 0x5ac,
    0x5af, 0x5c4, 0x610, 0x611, 0x612, 0x613, 0x614, 0x615, 0x616, 0x617, 0x657, 0x658, 0x659,
    0x65a, 0x65b, 0x65d, 0x65e, 0x6d6, 0x6d7, 0x6d8, 0x6d9, 0x6da, 0x6db, 0x6dc, 0x6df, 0x6e0,
    0x6e1, 0x6e2, 0x6e4, 0x6e7, 0x6e8, 0x6eb, 0x6ec, 0x730, 0x732, 0x733, 0x735, 0x736, 0x73a,
    0x73d, 0x73f, 0x740, 0x741, 0x743, 0x745, 0x747, 0x749, 0x74a, 0x7eb, 0x7ec, 0x7ed, 0x7ee,
    0x7ef, 0x7f0, 0x7f1, 0x7f3, 0x816, 0x817, 0x818, 0x819, 0x81b, 0x81c, 0x81d, 0x81e, 0x81f,
    0x820, 0x821, 0x822, 0x823, 0x825, 0x826, 0x827, 0x829, 0x82a, 0x82b, 0x82c, 0x82d, 0x951,
    0x953, 0x954, 0xf82, 0xf83, 0xf86, 0xf87, 0x135d, 0x135e, 0x135f, 0x17dd, 0x193a, 0x1a17,
    0x1a75, 0x1a76, 0x1a77, 0x1a78, 0x1a79, 0x1a7a, 0x1a7b, 0x1a7c, 0x1b6b, 0x1b6d, 0x1b6e, 0x1b6f,
    0x1b70, 0x1b71, 0x1b72, 0x1b73, 0x1cd0, 0x1cd1, 0x1cd2, 0x1cda, 0x1cdb, 0x1ce0, 0x1dc0, 0x1dc1,
    0x1dc3, 0x1dc4, 0x1dc5, 0x1dc6, 0x1dc7, 0x1dc8, 0x1dc9, 0x1dcb, 0x1dcc, 0x1dd1, 0x1dd2, 0x1dd3,
    0x1dd4, 0x1dd5, 0x1dd6, 0x1dd7, 0x1dd8, 0x1dd9, 0x1dda, 0x1ddb, 0x1ddc, 0x1ddd, 0x1dde, 0x1ddf,
    0x1de0, 0x1de1, 0x1de2, 0x1de3, 0x1de4, 0x1de5, 0x1de6, 0x1dfe, 0x20d0, 0x20d1, 0x20d4, 0x20d5,
    0x20d6, 0x20d7, 0x20db, 0x20dc, 0x20e1, 0x20e7, 0x20e9, 0x20f0, 0x2cef, 0x2cf0, 0x2cf1, 0x2de0,
    0x2de1, 0x2de2, 0x2de3, 0x2de4, 0x2de5, 0x2de6, 0x2de7, 0x2de8, 0x2de9, 0x2dea, 0x2deb, 0x2dec,
    0x2ded, 0x2dee, 0x2def, 0x2df0, 0x2df1, 0x2df2, 0x2df3, 0x2df4, 0x2df5, 0x2df6, 0x2df7, 0x2df8,
    0x2df9, 0x2dfa, 0x2dfb, 0x2dfc, 0x2dfd, 0x2dfe, 0x2dff, 0xa66f, 0xa67c, 0xa67d, 0xa6f0, 0xa6f1,
    0xa8e0, 0xa8e1, 0xa8e2, 0xa8e3, 0xa8e4, 0xa8e5, 0xa8e6, 0xa8e7, 0xa8e8, 0xa8e9, 0xa8ea, 0xa8eb,
    0xa8ec, 0xa8ed, 0xa8ee, 0xa8ef, 0xa8f0, 0xa8f1, 0xaab0, 0xaab2, 0xaab3, 0xaab7, 0xaab8, 0xaabe,
    0xaabf, 0xaac1, 0xfe20, 0xfe21, 0xfe22, 0xfe23, 0xfe24, 0xfe25, 0xfe26, 0x10a0f, 0x10a38,
    0x1d185, 0x1d186, 0x1d187, 0x1d188, 0x1d189, 0x1d1aa, 0x1d1ab, 0x1d1ac, 0x1d1ad, 0x1d242,
    0x1d243, 0x1d244,
];

fn number(color: Color) -> u32 {
    match color {
        Color::Default => 0,
        Color::Indexed(i) => u32::from(i),
        Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
    }
}

/// 一行内连续引用同一图片相邻列的占位格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageRun {
    /// 在终端行内的起始列。
    pub start: usize,
    /// 连续格数。
    pub len: usize,
    /// 图片编号。
    pub image_id: u32,
    /// 放置编号。
    pub placement_id: u32,
    /// 图片内的行号。
    pub row: usize,
    /// 图片内的起始列。
    pub col: usize,
}

impl ImageRun {
    fn cell(
        start: usize,
        style: Style,
        marks: impl Iterator<Item = char>,
        left: Option<Self>,
    ) -> Self {
        let mut codes = marks.filter_map(|c| DIACRITICS.binary_search(&(c as u32)).ok());
        let low = number(style.fg);
        let placement_id = number(style.underline_color);
        let left = left.filter(|p| {
            p.start + p.len == start
                && p.image_id & 0xffffff == low
                && p.placement_id == placement_id
        });
        let row = codes.next().unwrap_or_else(|| left.map_or(0, |p| p.row));
        let left = left.filter(|p| p.row == row);
        let col = codes
            .next()
            .unwrap_or_else(|| left.map_or(0, |p| p.col + p.len));
        let left = left.filter(|p| p.col + p.len == col);
        let high = codes
            .next()
            .filter(|&n| n <= 255)
            .map_or_else(|| left.map_or(0, |p| p.image_id >> 24), |n| n as u32);
        Self {
            start,
            len: 1,
            image_id: low | (high << 24),
            placement_id,
            row,
            col,
        }
    }

    /// 重排时按原来的左邻格还原坐标，在换行边界写全组合字符。
    pub(super) fn reflow(
        start: usize,
        cell: Cell,
        extra: &mut Option<Extra>,
        left: Option<Self>,
        boundary: bool,
    ) -> Self {
        let style = Style {
            fg: cell.fg,
            underline_color: extra.as_ref().map_or(Color::Default, |e| e.underline_color),
            ..Default::default()
        };
        let marks = extra.as_ref().map_or("", |e| &e.combining).chars();
        let run = Self::cell(start, style, marks, left);
        if boundary && run.col < DIACRITICS.len() {
            let marks = &mut extra.get_or_insert_default().combining;
            marks.clear();
            for i in [run.row, run.col, (run.image_id >> 24) as usize] {
                if let Some(c) = char::from_u32(DIACRITICS[i]) {
                    marks.push(c);
                }
            }
        }
        run
    }
}

impl Line {
    /// 从左到右还原省略的行、列和图片编号高位，合并连续格。
    pub fn image_runs(&self, mut emit: impl FnMut(ImageRun)) {
        if !self.text.contains(PLACEHOLDER) {
            return;
        }
        let mut chars = cells(&self.text).peekable();
        let mut styles = self.runs.iter().peekable();
        let mut style = Style::default();
        let mut col = 0;
        let mut run: Option<ImageRun> = None;
        while let Some((ch, width)) = chars.next() {
            if ch == PLACEHOLDER {
                while let Some(s) = styles.next_if(|s| usize::from(s.start) <= col) {
                    style = s.style;
                }
                let marks = std::iter::from_fn(|| chars.next_if(|&(_, w)| w == 0).map(|(c, _)| c));
                let cell = ImageRun::cell(col, style, marks, run);
                if let Some(p) = &mut run {
                    if p.start + p.len == col
                        && p.image_id == cell.image_id
                        && p.placement_id == cell.placement_id
                        && p.row == cell.row
                        && p.col + p.len == cell.col
                    {
                        p.len += 1;
                        col += width;
                        continue;
                    }
                    emit(*p);
                }
                run = Some(cell);
            }
            col += width;
        }
        if let Some(p) = run {
            emit(p);
        }
    }
}

/// 每个终端保留的图片放置数上限。
pub const MAX_PLACEMENTS: usize = 2048;

/// 按图片编号和放置编号索引的虚拟放置。
pub type VirtualPlacements =
    std::collections::BTreeMap<(u32, u32), crate::protocol::ImagePlacement>;

impl ImageRun {
    /// 未指定放置编号时选取该图片的首个虚拟放置。
    pub fn placement(
        self,
        placements: &VirtualPlacements,
    ) -> Option<&crate::protocol::ImagePlacement> {
        let start = (self.image_id, self.placement_id);
        let end = (
            self.image_id,
            if self.placement_id == 0 {
                u32::MAX
            } else {
                self.placement_id
            },
        );
        let (_, p) = placements.range(start..=end).next()?;
        (self.row < usize::from(p.rows) && self.col < usize::from(p.cols)).then_some(p)
    }
}

#[test]
fn image_runs_inherit_only_matching_coordinates_and_colours() {
    let mut term = crate::Terminal::new(32, 2, 0);
    term.feed(
        concat!(
            "ab\x1b[38;2;1;2;3;58;5;7m",
            "\u{10eeee}\u{30d}\u{30e}\u{310}",
            "\u{10eeee}\u{10eeee}\u{30d}\u{10eeee}\u{30d}\u{33d}",
            "\u{10eeee}\u{30d}\u{305}\u{10eeee}\u{30e}",
            "\x1b[58;2;4;5;6m\u{10eeee}",
            "\x1b[38;5;42m\u{10eeee}\u{1d244}\u{10eeee}"
        )
        .as_bytes(),
    );
    let mut runs = Vec::new();
    term.line(0)
        .image_runs(|p| runs.push((p.start, p.len, p.image_id, p.placement_id, p.row, p.col)));
    assert_eq!(
        runs,
        [
            (2, 4, 0x03010203, 7, 1, 2),
            (6, 1, 0x010203, 7, 1, 0),
            (7, 1, 0x010203, 7, 2, 0),
            (8, 1, 0x010203, 0x040506, 0, 0),
            (9, 2, 42, 0x040506, 296, 0),
        ]
    );
}
