//! 等宽格子中需要整形的文字：一段文字整形一次，按渲染层给出的字形簇逐个绘制。
//!
//! 每个字形簇（见 [`cpui_render::TextCluster`]）画在簇内字符所占的显示列中，光标和选区按显示列
//! 定位，因此总落在两个字形簇之间。编辑区和终端共用；两者计算显示列的方式不同，由调用方给出。
//! 含从右向左文字的段（如阿拉伯文、希伯来文）整段按双向重排后的字形一次绘制，保留字母连写和
//! 词序；一段中的空格把同一短语的词连在一起，其余文字仍按簇逐个绘制，使各簇落在自己的显示列中。

use cpui_render::{Color, Direction, Font, Frame, Rect};
use winc_core::text::shaping::needs_shaping;

/// 一次整形的字符数上限（字符）：更长的一段分几次整形，每次接在上一次最后一个完整的字形簇之后。
///
/// 64 大于常见字形簇的长度（字母与其符号、印度文字的连写辅音），也是按字素移动光标时的查找上限。
pub(in crate::view) const SHAPED_RUN: usize = 64;

/// 是否与前面的字一起整形：需要整形的字符，以及印度文字和阿拉伯文中控制连写的零宽（不）连接符。
pub(in crate::view) fn joins(c: char) -> bool {
    needs_shaping(c) || matches!(c, '\u{200c}' | '\u{200d}')
}

/// 返回从 `chars` 开头开始整形的一段文字的字符数（至多 [`SHAPED_RUN`] 个）。
///
/// 开头连续的整形字符组成一段。含从右向左文字的段还把以空格隔开的后续文字并入，使一段短语
/// 按双向重排整体绘制：逐词分段会颠倒从右向左的词序。末尾不与文字相连的空格不计入。
pub(in crate::view) fn run_len(chars: &[char]) -> usize {
    let max = chars.len().min(SHAPED_RUN);
    if max == 0 {
        return 0;
    }
    let mut end = 1;
    while end < max && joins(chars[end]) {
        end += 1;
    }
    let mut buf = [0; 4];
    let rtl = chars[..end]
        .iter()
        .any(|&c| Direction::of(c.encode_utf8(&mut buf)).is_rtl());
    if !rtl {
        return end;
    }
    loop {
        let mut next = end;
        while next < max && chars[next] == ' ' {
            next += 1;
        }
        if next == end || next == max || !joins(chars[next]) {
            break;
        }
        end = next + 1;
        while end < max && joins(chars[end]) {
            end += 1;
        }
    }
    end
}

/// 整形绘制 `run`（至多 [`SHAPED_RUN`] 个字符），返回绘制的字节数；无法整形时返回 0。
///
/// 从左向右的段中，每个字形簇占其字符的显示列之和（`cells_of` 给出单个字符的列数）：较窄时
/// 居中，较宽时按比例缩小字号。`whole` 为假时只画第一个簇；`more` 为真表示同一段文字在 `run`
/// 之后还有，最后一个簇可能不完整，留到下一次。含从右向左文字的段在 `whole` 为真时整段按
/// 双向重排绘制，在所占显示列中居中，超出时同样按比例缩小字号。
#[allow(clippy::too_many_arguments)]
pub(in crate::view) fn draw_shaped_run(
    frame: &mut Frame<'_>,
    (font, cell): (Font, f32),
    (x, baseline): (f32, f32),
    run: &str,
    cells_of: impl Fn(char) -> usize,
    (whole, more): (bool, bool),
    color: Color,
    clip: Rect,
) -> usize {
    let dir = Direction::of(run);
    let mut clusters = [(0, 0, 0.0, false); SHAPED_RUN];
    let mut count = 0;
    frame.clusters(font, run, dir, |cluster| {
        if count < SHAPED_RUN {
            clusters[count] = (
                cluster.range.start,
                cluster.range.end,
                cluster.width,
                cluster.rtl,
            );
            count += 1;
        }
    });
    let clusters = &mut clusters[..count];
    // 从右向左的段整段绘制：逐簇重新整形会丢掉相邻字母的连写，按原文字符顺序摆放也会打乱
    // 双向重排后的词序。段尾未画完的簇留给下一次，与逐簇绘制时一致。
    if whole && clusters.iter().any(|cluster| cluster.3) {
        let mut end = run.len();
        if more
            && let Some(&(start, _, _, _)) = clusters.iter().find(|cluster| cluster.1 == run.len())
        {
            end = start;
        }
        let text = &run[..end];
        if text.is_empty() {
            return 0;
        }
        let cells = text.chars().map(&cells_of).sum::<usize>().max(1);
        let room = cells as f32 * cell;
        let dir = Direction::of(text);
        let width = frame.measure_line(font, text, dir);
        let mut font = font;
        if width > room {
            font.size *= room / width;
        }
        frame.cell_text(font, (x, baseline), cell, cells, text, color, clip);
        return end;
    }
    clusters.sort_unstable_by_key(|&(start, ..)| start);
    let mut chars = run.char_indices().peekable();
    let (mut column, mut drawn) = (0, 0);
    for (n, &(start, end, width, _)) in clusters.iter().enumerate() {
        if n > 0 && (!whole || (more && end == run.len())) {
            break;
        }
        let mut span = 0;
        while let Some(&(at, c)) = chars.peek().filter(|&&(at, _)| at < end) {
            if at < start {
                column += cells_of(c);
            } else {
                span += cells_of(c);
            }
            chars.next();
        }
        // 只有不占列的字符（孤立的组合符号）时仍画在一列中。
        let cells = span.max(1);
        let room = cells as f32 * cell;
        let mut font = font;
        if width > room {
            font.size *= room / width;
        }
        let at = (x + column as f32 * cell, baseline);
        frame.cell_text(font, at, cell, cells, &run[start..end], color, clip);
        column += span;
        drawn = end;
    }
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_to_left_run_keeps_words_together() {
        let run = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            let at = chars.iter().position(|&c| needs_shaping(c)).unwrap();
            run_len(&chars[at..])
        };
        assert_eq!(
            run("Farmer : علي حسين السيدان"),
            "علي حسين السيدان".chars().count()
        );
        assert_eq!(run("علي  حسين  "), "علي  حسين".chars().count());
        assert_eq!(run("علي، حسين"), "علي، حسين".chars().count());
        // 从左向右的整形文字仍逐词成段。
        assert_eq!(run("नमस्ते दुनिया"), "नमस्ते".chars().count());
    }
}
