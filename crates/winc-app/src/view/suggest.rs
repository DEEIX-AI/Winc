//! 链接地址、写作命令和语言服务器候选的补全列表：光标下方的卡片，文件行为图标、文件名和所在
//! 目录（按目录补全时只有名字），命令行为名字和快捷键，候选行为名称和类型；下方放不下时显示在
//! 光标上方。语言服务器候选的说明卡片见 `doc`。

use super::popup_menu::{MARGIN, ROW_INSET, band_ink};
use super::*;
use crate::app::preview::markdown::suggest::Hit;
use crate::app::preview::markdown::suggest::SUGGEST_VISIBLE;
use crate::app::{MenuIcon, POPUP_PAD, ScrollArea};

mod doc;

/// 列表的最小、最大宽度（逻辑像素）。
const WIDTH: (f32, f32) = (240.0, 420.0);
/// 每行的高度（逻辑像素）：比菜单的行高一些，带图标的各行之间留出间隙。
const LIST_ROW: f32 = 28.0;
/// 每行底色上下各缩进的距离（逻辑像素）：相邻两行的底色之间相隔两倍于此。
const BAND_INSET: f32 = 2.0;
/// 行内左右两侧的留白（逻辑像素）：图标离底色左边、快捷键离底色右边的距离相同。
const PAD: f32 = 8.0;
/// 图标所占的宽度（逻辑像素），等于写作命令图标与文件图标的宽度。
const ICON: f32 = 12.0;
/// 图标与文字之间的距离（逻辑像素）。
const ICON_GAP: f32 = 8.0;
/// 文件名之后到目录的间距（逻辑像素）。
const DIR_GAP: f32 = 8.0;
/// 名称之后剩余的宽度不足此值时不绘制淡色说明（逻辑像素，24）。
///
/// 此宽度约容纳省略号和 3 个字符，更窄时说明无法辨认。
const MIN_DETAIL: f32 = 24.0;

/// 绘制补全列表（开着、有文件时），记下卡片和各行的位置。
///
/// 语言服务器候选的一行为图标、名称、紧随名称的淡色补充和靠右的淡色类型；选中项有说明时，在
/// 列表旁绘制说明卡片。
pub(super) fn draw_suggest(app: &mut App, frame: &mut Frame<'_>) {
    let Some(caret) = app.ime.cursor else {
        return;
    };
    let suggest = &app.preview.markdown.suggest;
    if suggest.at.is_none() || suggest.hits.is_empty() {
        return;
    }
    let n = suggest.hits.len();
    let commands = matches!(suggest.hits.first(), Some(Hit::Command(_)));
    let headings = matches!(suggest.hits.first(), Some(Hit::Heading(..)));
    let language = matches!(suggest.hits.first(), Some(Hit::LanguageServer(_)));
    let (size, small) = (app.fonts.ui, app.fonts.ui_small);
    let text_x = ROW_INSET + PAD + ICON + ICON_GAP;
    let widest = (suggest.hits.iter())
        .map(|hit| {
            let (name, suffix, dir) = row_texts(hit);
            let dir = if dir.is_empty() {
                0.0
            } else {
                DIR_GAP + frame.measure(Font::ui(small), &dir)
            };
            let suffix = match suffix {
                "" => 0.0,
                suffix => frame.measure(Font::ui(size), suffix),
            };
            frame.measure(Font::ui(size), &name) + suffix + dir
        })
        .fold(0.0, f32::max);
    let area = app.layout.editor;
    let w = (text_x + widest + PAD + ROW_INSET)
        .clamp(WIDTH.0, WIDTH.1)
        .min(area.w - 2.0 * MARGIN);
    let shown = n.min(SUGGEST_VISIBLE);
    let scrolls = n > shown;
    let h = 2.0 * POPUP_PAD + shown as f32 * LIST_ROW;
    let x = (caret.x - text_x)
        .min(area.right() - MARGIN - w)
        .max(area.x + MARGIN);
    let below = caret.bottom() + 4.0;
    let y = if below + h <= area.bottom() - MARGIN {
        below
    } else {
        (caret.y - 4.0 - h).max(area.y + MARGIN)
    };
    let card = Rect::new(x.round(), y.round(), w.round(), h);
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);
    let clip = card.inset(0.0, POPUP_PAD);
    let first = app.preview.markdown.suggest.first.min(n - shown);
    app.preview.markdown.suggest.first = first;
    let app_ref = &*app;
    let suggest = &app_ref.preview.markdown.suggest;
    let selected = suggest.selected;
    let mut hits = Vec::with_capacity(shown);
    for (i, hit) in suggest.hits.iter().enumerate().skip(first).take(shown) {
        let top = card.y + POPUP_PAD + (i - first) as f32 * LIST_ROW;
        let row = Rect::new(card.x, top, card.w, LIST_ROW);
        let band = row.inset(ROW_INSET, BAND_INSET);
        // 不同类的命令之间画一道分隔线，位于两行之间，不占高度。
        if i > first && group_of(app_ref, i) != group_of(app_ref, i - 1) {
            let line = Rect::new(band.x + PAD, row.y - 0.5, band.w - PAD * 2.0, 1.0);
            frame.rect_clipped(line, 0.0, p.separator, clip);
        }
        let (ink, dim) = if i == selected {
            frame.rect_clipped(band, RADIUS_ROW, p.accent_fill, clip);
            band_ink(p)
        } else {
            if app_ref.pointer.hover == Hover::Suggest(i) {
                frame.rect_clipped(band, RADIUS_ROW, p.hover, clip);
            }
            (p.text, p.text_dim)
        };
        let (name, suffix, dir) = row_texts(hit);
        let cy = icon_center_y(app_ref, row, size);
        let column = band.x + PAD;
        match hit {
            // 命令使用写作命令的图标。
            Hit::Command(command) => {
                let center = (column + ICON / 2.0, cy);
                crate::icons::writing(frame, center, command.glyph(), dim, clip);
            }
            // 候选类别使用大纲中同类符号的图标和颜色；选中的一行与文字同色。
            Hit::LanguageServer(row) => {
                let kind = crate::app::lsp::symbol_kind(row.kind);
                let (glyph, color) = super::workspace::outline::symbol_look(p, kind);
                let color = if i == selected { dim } else { color };
                icons::symbol(frame, (column, cy - 7.5), glyph, color, clip);
            }
            // 目录在选中的一行上与文字同色：目录的颜色与选中的底色相近。
            Hit::Entry(.., true) => {
                let color = if i == selected { ink } else { p.folder };
                let at = (column + (ICON - crate::icons::FOLDER_WIDTH) / 2.0, cy - 6.0);
                crate::icons::folder(frame, at, false, color, clip);
            }
            // 标题使用 Markdown 文件的图标。
            _ => {
                let (glyph, colors) =
                    crate::theme::file_kind(if headings { "a.md" } else { &name });
                let icon = MenuIcon::File(glyph, colors);
                let (iw, ih) = icon.size();
                let at = (column + (ICON - iw) / 2.0, cy - ih / 2.0);
                app_ref.draw_menu_icon(frame, icon, at, clip);
            }
        }
        let x = row.x + text_x;
        let right = band.right() - PAD;
        let shown_name = ellipsize(frame, &name, size, (right - x).max(0.0));
        let mut end = ui_text(frame, app_ref, x, row, &shown_name, ink, clip);
        if !suffix.is_empty() && right - end > MIN_DETAIL {
            let suffix = ellipsize(frame, suffix, size, right - end);
            end = ui_text(frame, app_ref, end, row, &suffix, dim, clip);
        }
        let room = right - end - DIR_GAP;
        if !dir.is_empty() && room > MIN_DETAIL {
            let dir = ellipsize(frame, &dir, small, room);
            // 命令的快捷键和候选的类型靠右对齐。
            let width = frame.measure(Font::ui(small), &dir);
            let at = match commands || language {
                true => right - width,
                false => end + DIR_GAP,
            };
            ui_text_small(frame, app_ref, at, row, &dir, dim, clip);
        }
        hits.push((row, i));
    }
    // 项数多于可见行数时画滚动条，样式与其他列表相同。
    if scrolls {
        let track = Rect::new(card.x, card.y + POPUP_PAD, card.w, shown as f32 * LIST_ROW);
        let (scroll, content) = (first as f32 * LIST_ROW, n as f32 * LIST_ROW);
        let owner = app.editor.active().map_or(0, |doc| doc.id.0);
        draw_scrollbar(
            app,
            frame,
            ScrollArea::Suggest,
            owner,
            track,
            scroll,
            content,
        );
    }
    app.hits.suggest = hits;
    app.hits.suggest_card = Some(card);
    if language {
        doc::draw_completion_doc(app, frame, card, caret);
    }
}

/// 返回一项在列表中的名称、紧随名称的补充和淡色的说明（文件的目录、标题的级别、命令的快捷键、
/// 候选的类型）。
fn row_texts(hit: &Hit) -> (Cow<'_, str>, &str, Cow<'_, str>) {
    match hit {
        Hit::File(path, _) => match path.rsplit_once('/') {
            Some((dir, name)) => (name.into(), "", dir.into()),
            None => (path.as_str().into(), "", "".into()),
        },
        Hit::Entry(name, ..) | Hit::SnippetChoice(name) => (name.as_str().into(), "", "".into()),
        Hit::Heading(level, text, _) => (text.as_str().into(), "", format!("H{level}").into()),
        Hit::LanguageServer(row) => (
            row.label.as_str().into(),
            row.suffix.as_str(),
            row.detail.as_str().into(),
        ),
        Hit::Command(command) => {
            let key = command.action().and_then(crate::keymap::shortcut);
            (command.label().into(), "", key.unwrap_or_default().into())
        }
    }
}

/// 返回补全列表第 `i` 项所属的类；不是命令时为 `None`。
fn group_of(app: &App, i: usize) -> Option<u8> {
    match app.preview.markdown.suggest.hits.get(i) {
        Some(Hit::Command(command)) => Some(command.group()),
        _ => None,
    }
}
