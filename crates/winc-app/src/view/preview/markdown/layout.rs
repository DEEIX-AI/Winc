//! Markdown 预览每一帧的排版：沿用上一帧的结果、就地刷新保留的范围（[`Near`]），或重新排版。

use std::collections::HashMap;
use std::sync::Arc;

use cpui_render::{Frame, Rect};

use crate::app::App;
use crate::app::preview::markdown::LiveLeaf;
use crate::app::preview::markdown::laid::*;
use crate::layout::drawn_scroll;

use super::room_below;

/// 本帧排版的依据。
pub(super) struct LayoutInput<'a> {
    /// 解析结果。
    pub(super) parsed: &'a Arc<winc_preview::markdown::Markdown>,
    /// 排版条件。
    pub(super) key: Key,
    /// 解析结果的标识（`Arc` 的地址），见 [`Laid::source`]。
    pub(super) source: usize,
    /// 光标所在的叶子块，不能编辑时为 `None`。
    pub(super) live: Option<&'a LiveLeaf>,
    /// `live` 的标识，见 [`LiveKey`]。
    pub(super) live_key: Option<&'a LiveKey>,
    /// 需要保留排版结果的范围。
    pub(super) near: Near,
    /// 预览区域。
    pub(super) area: Rect,
    /// 内容四周的留白（逻辑像素）。
    pub(super) pad: f32,
    /// 刚读好的图片。
    pub(super) loaded: Vec<std::path::PathBuf>,
    /// 刚开合的折叠块的链接地址。
    pub(super) toggled: Option<String>,
    /// 是否刚收起或展开了标题。
    pub(super) refold: bool,
}

/// 本帧的排版结果。
pub(super) struct LayoutOutput {
    /// 排版结果。
    pub(super) laid: Laid,
    /// 重排之前光标在旧排版里的高度，见 [`old_caret`]。
    pub(super) still: Option<(usize, f32)>,
    /// 重排之前各块的绘制位置和是否滑动，见 [`Before`]。
    pub(super) before: Option<(Before, bool, bool)>,
}

/// 返回原文位置 `byte` 所在的顶层块。
fn block_at_byte(parsed: &winc_preview::markdown::Markdown, byte: usize) -> Option<usize> {
    parsed
        .ranges
        .iter()
        .rposition(|range| range.start <= byte && byte <= range.end)
        .or_else(|| {
            parsed
                .ranges
                .iter()
                .position(|range| range.start > byte)
                .map(|i| i.saturating_sub(1))
        })
}

/// 返回估算位置 `tops` 中与 `[from, to]`（内容坐标）相交的块范围。
fn estimated_blocks_in(tops: &[f32], from: f32, to: f32) -> std::ops::Range<usize> {
    let first = tops.partition_point(|&t| t <= from).saturating_sub(1);
    first..tops.partition_point(|&t| t < to).max(first)
}

/// 把残缺排版中的绝对字符位置记为（顶层块，块内字符位置），供后续补齐时重映射。
fn text_anchor(laid: &Laid, pos: usize) -> Option<(usize, usize)> {
    if laid.blocks.is_empty() {
        return None;
    }
    let pos = pos.min(laid.chars);
    if pos == laid.chars {
        // 文末后面可能还有字符数为 0 的占位块：定位到第一块从此处开始的块，保留“在其前”的边界；
        // 没有这样的块时定位到最后一个真实块的末尾。
        let first = laid.starts.partition_point(|&start| start < pos);
        if first < laid.blocks.len() {
            return Some((first, 0));
        }
        let last = laid.blocks.len() - 1;
        return Some((last, laid.blocks[last].block.chars));
    }
    let i = laid
        .starts
        .partition_point(|&start| start <= pos)
        .saturating_sub(1)
        .min(laid.blocks.len() - 1);
    Some((i, pos.saturating_sub(laid.starts[i])))
}

fn map_text_anchor(laid: &Laid, anchor: (usize, usize)) -> usize {
    let Some(entry) = laid.blocks.get(anchor.0) else {
        return laid.chars();
    };
    let start = laid.starts.get(anchor.0).copied().unwrap_or(laid.chars());
    start + anchor.1.min(entry.block.chars)
}

/// 按 `input` 排出本帧的 Markdown 文档。
///
/// 排版条件和文字都未变时沿用上一帧的结果；视口移到保留的范围之外时就地刷新该范围
/// （[`Laid::refresh_near`]）；其余情况重新排版，内容未变的块沿用旧结果。
pub(super) fn resolve_layout(
    app: &mut App,
    frame: &mut Frame<'_>,
    input: LayoutInput<'_>,
) -> LayoutOutput {
    let LayoutInput {
        parsed,
        key,
        source,
        live,
        live_key,
        mut near,
        area,
        pad,
        loaded,
        toggled,
        refold,
    } = input;
    let mut still = None;
    let mut before = None;
    // 排版条件、文字和光标所在的叶子块都未变，也没有图片读好、块开合或未排完的块。
    let unchanged = |laid: &Laid| {
        laid.key == key
            && laid.source == source
            && laid.live.as_ref() == live_key
            && loaded.is_empty()
            && toggled.is_none()
            && !refold
            && !laid.pending()
    };
    let laid = match app.preview.markdown.layout.take() {
        Some(laid)
            if unchanged(&laid)
                && (laid.near.as_ref()).is_none_or(|kept| kept.covers(&near, area.h)) =>
        {
            laid
        }
        // 只滚动或跳转到了保留的范围之外：就地刷新，选区、查找结果和光标位置保留。
        Some(mut laid) if unchanged(&laid) => {
            laid.refresh_near(app, frame, parsed, live, near);
            laid
        }
        old => {
            let hscroll = old.as_ref().map(|l| l.hscroll.clone()).unwrap_or_default();
            let followed = old
                .as_ref()
                .filter(|l| l.source == source && l.live.as_ref() == live_key)
                .and_then(|l| l.followed);
            // 继续上一帧未完成的排版：排版条件和文字都未变，选区、查找结果和光标位置保留。
            let resumed = old.as_ref().is_some_and(|l| {
                l.key == key
                    && l.source == source
                    && l.live.as_ref() == live_key
                    && loaded.is_empty()
                    && toggled.is_none()
                    && !refold
            });
            // 文字变了：选区、查找用的文字作废。只是重排（宽度、图片变了）时选区留着。
            let source_changed = old.as_ref().is_none_or(|l| l.source != source);
            if source_changed {
                app.preview.markdown.selection = None;
            }
            // 同一份解析结果的续排会补上前面占位的字符，绝对字符号会整体后移：先按旧排版中的
            // 顶层块和块内位置记住选区和拖选单位，排完后再换回新的绝对位置。
            let remap = (!source_changed)
                .then(|| old.as_ref())
                .flatten()
                .and_then(|laid| {
                    laid.pending().then(|| {
                        let selection = app.preview.markdown.selection.and_then(|(a, b)| {
                            Some((text_anchor(laid, a)?, text_anchor(laid, b)?))
                        });
                        let drag_unit =
                            app.preview.markdown.drag_unit.and_then(|(count, (a, b))| {
                                Some((count, (text_anchor(laid, a)?, text_anchor(laid, b)?)))
                            });
                        (selection, drag_unit)
                    })
                });
            // 拖动块放下后按新顺序排版时，各块从换序前的位置滑到新位置。解析在后台进行时，
            // 新的解析结果到达之前排版仍是旧的，过渡在按新解析结果排版的那一帧开始。
            let revision = app.editor.active().map(|doc| doc.revision);
            let slide = app.preview.markdown.drag.slide;
            let pending = slide.is_some() && slide == revision;
            let reordered = pending && source_changed;
            // 新解析尚未到达（同一份解析结果的重排）时保留标记；文档再次修改时放弃这次过渡。
            if slide.is_some() && (reordered || slide != revision) {
                app.preview.markdown.drag.slide = None;
            }
            if !resumed {
                app.preview.markdown.find_doc = None;
                let clicked = app.preview.markdown.clicked.take();
                still = old_caret(app, old.as_ref(), source, live_key, clicked);
                let slide = std::mem::take(&mut app.preview.markdown.slide) || reordered;
                // 在预览中输入了文字：各块直接到位（见 `Before::motion`），不记录各块的位置。
                let revision = app.editor.active().map(|d| d.revision);
                let typed = (old.as_ref())
                    .and_then(|l| l.live.as_ref())
                    .is_some_and(|k| Some(k.2) != revision);
                if typed && !slide && !refold && !reordered {
                    app.preview.markdown.motion = None;
                } else {
                    // 收起、展开标题、拖动块之后，各块同样滑到新位置，不只在可编辑的预览中。
                    before = old
                        .as_ref()
                        .filter(|l| l.key == key && (app.markdown_live() || refold || reordered))
                        .map(|l| (Before::of(app, l), slide, reordered));
                }
            }
            // 文字未变时保留旧的各块供沿用，并记录视口顶边所在的块，排版期间保持其屏幕位置。
            let same = (old.as_ref())
                .filter(|l| l.source == source && l.blocks.len() == parsed.blocks.len());
            let top = drawn_scroll(app.preview.markdown.scroll());
            // 顶边在该块里所占的比例：块的高度变了，顶边仍在同一块的相同比例处。
            let held = same.and_then(|l| {
                let (i, off) = l.place_at(top - l.pad)?;
                Some((i, off / room_below(l, i).max(1.0)))
            });
            let was_pending = same.is_some_and(Laid::pending);
            let old_present = old.is_some();
            // 首次排版超过保留阈值时分帧：先真实排版视口、光标和实际跳转目标，其余块按估算高度
            // 占位，后续帧沿用既有 CatchUp/Later 机制在预算内逐块排版。
            let initial = !old_present && parsed.blocks.len() > SHED_BLOCKS;
            let mut initial_window = None;
            let mut initial_extra = Vec::new();
            if initial {
                let (est_tops, est_heights) = estimated_layout(parsed, key);
                let len = parsed.blocks.len();
                let est_total = est_tops.last().copied().unwrap_or(0.0)
                    + est_heights.last().copied().unwrap_or(0.0)
                    + pad * 2.0;
                let max_scroll = (est_total - area.h).max(0.0);
                let old_near_blocks = near.blocks.clone();
                initial_extra.extend(old_near_blocks);
                let mut hold = |range: std::ops::Range<usize>| {
                    if !range.is_empty() {
                        initial_extra.push(range.clone());
                        near.blocks.push(range);
                    }
                };
                let mut view = drawn_scroll(app.preview.markdown.scroll()) - pad;
                // 只显示预览时从源代码行对齐到预览：首帧就排并保留目标附近的块。
                if let (Some(id), Some(doc)) = (app.preview.markdown.align, app.editor.active())
                    && doc.id == id
                {
                    let line = doc.scroll_line.round().max(0.0) as usize;
                    let i = parsed
                        .lines
                        .partition_point(|&l| l <= line)
                        .saturating_sub(1)
                        .min(len.saturating_sub(1));
                    view = est_tops.get(i).copied().unwrap_or(view).min(max_scroll);
                    let seen = estimated_blocks_in(&est_tops, view, view + area.h);
                    hold(seen.start.saturating_sub(16)..(seen.end + 16).min(len));
                    hold(i.saturating_sub(16)..(i + 16).min(len));
                }
                initial_window = Some(estimated_blocks_in(
                    &est_tops,
                    view - area.h,
                    view + area.h * 2.0,
                ));
                // 当前光标所在块。
                if let Some(rope) = app.editor.active().and_then(|d| d.text().rope()) {
                    let head = app.editor.active().map_or(0, |d| d.selection.head);
                    let byte = rope.char_to_byte(head.min(rope.len_chars()));
                    if let Some(i) = block_at_byte(parsed, byte) {
                        hold(i.saturating_sub(1)..(i + 2).min(len));
                    }
                }
                // 待跳转的标题锚点：目标块及估算的整屏都真实排版并保留绘制项，随后滚过去时
                // 首帧不会只剩高度而空白。
                if let Some((_, anchor)) = app.preview.markdown.pending_anchor.as_ref()
                    && let Some(i) = parsed.heading_keys().iter().position(|key| {
                        key.as_deref()
                            == Some(
                                crate::app::preview::markdown::percent_decode(anchor)
                                    .to_lowercase()
                                    .as_str(),
                            )
                    })
                {
                    let y = est_tops.get(i).copied().unwrap_or(view);
                    // 末尾标题会被 scroll_to 钳制到最大滚动位置，可见区从锚点前一屏开始。
                    let scroll = y.min(max_scroll);
                    let seen = estimated_blocks_in(&est_tops, scroll, scroll + area.h);
                    hold(seen.start.saturating_sub(16)..(seen.end + 16).min(len));
                    hold(i.saturating_sub(16)..(i + 16).min(len));
                }
                // 待定位的原文位置：目标通常居中显示，保留目标上下的一屏。
                if let Some((_, pos)) = app.preview.markdown.target.as_ref()
                    && let Some(rope) = app.editor.active().and_then(|d| d.text().rope())
                {
                    let byte = rope.char_to_byte((*pos).min(rope.len_chars()));
                    if let Some(i) = block_at_byte(parsed, byte) {
                        let y = est_tops.get(i).copied().unwrap_or(view);
                        let h = est_heights.get(i).copied().unwrap_or(area.h);
                        let scroll = (y + h / 2.0 - area.h / 2.0).clamp(0.0, max_scroll);
                        let seen = estimated_blocks_in(&est_tops, scroll, scroll + area.h);
                        hold(seen.start.saturating_sub(16)..(seen.end + 16).min(len));
                        hold(i.saturating_sub(16)..(i + 16).min(len));
                    }
                }
            }
            // 首次分帧尚未补完时文字又改了：按块内容哈希把尚未排版的占位块对齐到新解析结果，
            // 改动的块和新增的块立即真实排版，其余占位块继续在后续帧预算内补完。
            let pending_old = old.as_ref().filter(|l| l.pending());
            let mapped_old: Option<Vec<BlockEntry>> = pending_old
                .filter(|l| l.source != source || l.blocks.len() != parsed.blocks.len())
                .map(|l| {
                    let mut buckets: HashMap<u64, Vec<BlockEntry>> = HashMap::new();
                    for (i, entry) in l.blocks.iter().enumerate() {
                        if l.stale.get(i).copied().unwrap_or(false) {
                            buckets
                                .entry(entry.content)
                                .or_default()
                                .push(entry.clone());
                        }
                    }
                    for bucket in buckets.values_mut() {
                        bucket.reverse();
                    }
                    let mut mapped = Vec::with_capacity(parsed.blocks.len());
                    for &content in &parsed.hashes {
                        let entry =
                            buckets
                                .get_mut(&content)
                                .and_then(Vec::pop)
                                .unwrap_or_else(|| BlockEntry {
                                    hash: 0,
                                    content: u64::MAX,
                                    block: Arc::new(winc_typeset::LaidBlock::default()),
                                });
                        mapped.push(entry);
                    }
                    mapped
                });
            let mut window = same
                .map(|l| l.blocks_in(top - l.pad - area.h, top + area.h * 2.0))
                .or_else(|| {
                    pending_old.map(|l| l.blocks_in(top - l.pad - area.h, top + area.h * 2.0))
                })
                .or_else(|| initial_window.clone());
            let mut kept = same.map(|l| l.blocks.clone());
            // 有图片刚读好时，用到它的块大小变了，需要重排；折叠块开合时，它所在的块需要重排；
            // 其余块沿用上次的结果。
            let mut reuse = old.filter(|l| l.key == key).map(|l| {
                l.fresh()
                    .into_iter()
                    .filter(|entry| {
                        !entry.block.uses_any(&loaded)
                            && toggled
                                .as_deref()
                                .is_none_or(|url| !entry.block.links_to(url))
                    })
                    .collect()
            });
            let complete = std::mem::take(&mut app.preview.markdown.catch_up.complete_once);
            let full = complete
                || app.preview.markdown.drag.session.is_some()
                || app.preview.markdown.drag.press.is_some();
            let deadline = if full {
                std::time::Instant::now() + std::time::Duration::from_secs(3600)
            } else {
                app.preview.markdown.catch_up.deadline()
            };
            // 视口上方的块高度变化后，视口内的块可能与排版前估计的不同：仍有未排的块时再排一轮。
            let mut initial_now = initial;
            let mut mapped_old = mapped_old;
            let mut laid = loop {
                let later = (window.clone()).map(|window| Later {
                    old: if initial_now {
                        &[]
                    } else if let Some(mapped) = mapped_old.as_deref() {
                        mapped
                    } else {
                        kept.as_deref().unwrap_or(&[])
                    },
                    window,
                    extra: if initial_now {
                        initial_extra.clone()
                    } else {
                        Vec::new()
                    },
                    deadline,
                    initial: initial_now,
                });
                let fresh = reuse.take().unwrap_or_default();
                let laid = lay_out(
                    app,
                    frame,
                    parsed,
                    key,
                    source,
                    live,
                    fresh,
                    later,
                    Some(near.clone()),
                );
                let y = held.map_or(top - pad, |(i, share)| {
                    laid.tops[i] + share.min(1.0) * room_below(&laid, i)
                });
                let seen = laid.blocks_in(y, y + area.h);
                let waits = |i: usize| laid.stale.get(i).copied().unwrap_or(false);
                let same_window = window.as_ref() == Some(&seen);
                let any_wait = seen.clone().any(waits);
                if same_window || !any_wait {
                    break laid;
                }
                (reuse, window) = (Some(laid.fresh()), Some(seen));
                kept = Some(laid.blocks);
                mapped_old = None;
                initial_now = false;
            };
            if let Some((selection, drag_unit)) = remap {
                if let Some((a, b)) = selection {
                    app.preview.markdown.selection =
                        Some((map_text_anchor(&laid, a), map_text_anchor(&laid, b)));
                }
                if let Some((count, (a, b))) = drag_unit {
                    app.preview.markdown.drag_unit = Some((
                        count,
                        (map_text_anchor(&laid, a), map_text_anchor(&laid, b)),
                    ));
                }
                laid.caret.set(None);
            }
            // 分帧排版、图片加载完成、收起或展开标题后，视口顶边所在块的屏幕位置不变。
            let anchored = was_pending || laid.pending() || !loaded.is_empty() || refold;
            if let Some((i, share)) = held.filter(|_| anchored) {
                let y = laid.tops[i] + share.min(1.0) * room_below(&laid, i) + pad;
                app.preview.markdown.set_scroll(y);
                still = None;
            }
            app.preview.markdown.catch_up.pending = laid.pending();
            if laid.pending() {
                app.preview.markdown.find_doc = None;
            }
            // 释放了要画的项的块不再使用排版缓存，缓存只保留其余的块用到的条目。
            if laid.near.is_some() {
                let used = laid.blocks.iter().map(|entry| &*entry.block.memo);
                app.preview.markdown.memo.keep_only(used);
            }
            laid.hscroll = hscroll;
            laid.followed = followed;
            laid
        }
    };
    LayoutOutput {
        laid,
        still,
        before,
    }
}
