//! 日志左侧的分支面板：「全部分支」和分支选择器里的各组，按文件列表的样子排成树，正在看的那一个
//! 铺选中的底色。

use super::files::{
    LABEL, Label, Lane, ROW_PAD, arrow_x, draw_laid, label_clip, lay_label, row_base,
};
use super::*;
use crate::app::git::log::RowName;
use crate::app::git::log::{BRANCH_ROW, BranchRow};
use crate::view::git::commit::draw_count_pill_in;
use crate::view::git::track::{self, Count};
use crate::view::workspace::sidebar::CHAIN_GAP;

/// 分支名与其后提交数之间的距离（逻辑像素）。
const COUNT_GAP: f32 = 8.0;

/// 绘制标题栏最左边显示、隐藏分支面板的按钮：面板显示着时按下的样子。
pub(super) fn draw_branches_button(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &LogParts,
    hits: &mut Vec<(Rect, LogTarget)>,
) {
    let p = &*app.palette;
    let button = parts.branches_button();
    let hovered = app.pointer.hover == Hover::Log(LogTarget::BranchesToggle);
    // 按要切换到的状态画：关闭途中按钮已经弹起，打开途中已经按下。
    let on = app.state.log_branches.unwrap_or(true) && parts.branches.w > 0.0;
    let clip = if parts.branches_header.w > 0.0 {
        parts.branches_header
    } else {
        parts.list_header
    };
    draw_button(frame, p, button, clip, hovered, on);
    let ink = if hovered || on { p.text } else { p.text_muted };
    icons::sidebar(frame, center(button), on, ink, clip);
    hits.push((button.intersect(clip), LogTarget::BranchesToggle));
}

/// 绘制分支面板，返回最大滚动距离（逻辑像素）；名字展开后仍写不下的行记进 `long`。
///
/// 各行按文件列表的样子排成树（见 `files::draw_file_list`）：分组标题是折叠箭头、小号淡色的组名和右
/// 端的数量徽标，组里的分支、标签和按 `/` 分出的目录缩进一层，上级各层有缩进参考线；当前分支打勾，
/// 其余分支、标签前面是淡色的记号。正在按它筛选的行铺选中的底色，没有按分支筛选时「全部分支」铺选中
/// 的底色。放不下的名字在截断处淡出，鼠标停着时展开成全名，可以伸到提交列表上面。
pub(super) fn draw_branches(
    app: &App,
    frame: &mut Frame<'_>,
    view: &LogView,
    parts: &LogParts,
    (hits, long): (&mut Vec<(Rect, LogTarget)>, &mut Vec<usize>),
) -> f32 {
    let area = parts.branches;
    if area.w <= 0.0 {
        return 0.0;
    }
    let p = &*app.palette;
    // 右边缘从标题栏顶画到面板底，可左右拖动；悬停或拖动时改为较粗的强调色线条（与列表、
    // 详情之间的分隔线相同）。
    let resizing = app.log_branches_resizing();
    let edge_hovered = app.pointer.hover == Hover::Log(LogTarget::BranchesEdge);
    let edge_top = parts.header.y;
    let edge_h = area.bottom() - edge_top;
    if resizing || edge_hovered {
        frame.rect(
            Rect::new(area.right() - 1.5, edge_top, 2.0, edge_h),
            p.accent,
        );
    } else {
        frame.rect(
            Rect::new(area.right() - 1.0, edge_top, 1.0, edge_h),
            p.separator,
        );
    }
    let area = Rect::new(area.x, area.y, area.w - 1.0, area.h);
    // 打开、关闭途中面板只露出右边一段：各行按完整的宽度排，跟着右边缘从左边滑进、滑出。
    let full = parts.branches_w - 1.0;
    let slid = Rect::new(area.right() - full, area.y, full, area.h);
    // 展开、收起途中按行数较多的那一版画（见 `PanelFold`）。
    let fold = app.git.log.branch_fold.as_ref();
    let rows = fold.map_or_else(|| app.log_branch_rows(), |f| f.rows.clone());
    let opened = parts.branches.w >= parts.branches_w;
    let lane = Lane {
        names: &app.git.log.branch_names,
        content: (slid.x + 6.0 + ROW_PAD, slid.w - 12.0 - 2.0 * ROW_PAD),
        clip: area,
        // 全名可以伸到提交列表上面，右边留 8 逻辑像素；打开、关闭途中不伸出。
        spill: opened.then_some(parts.list.right() - 8.0),
    };
    let filter = &view.query.branches;
    let top = area.y + LOG_LIST_PAD - drawn_scroll(app.git.log.branches_scroll);
    let idle = app.idle_pointer();
    let mut spills = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let (y, clip) = fold_slot(fold, (top, i), area);
        let band = Rect::new(slid.x + 6.0, y, slid.w - 12.0, BRANCH_ROW);
        if clip.h <= 0.0 || band.bottom() < clip.y || band.y > clip.bottom() {
            continue;
        }
        let target = LogTarget::BranchRow(i);
        // 动画期间行在移动，不画悬停、不记命中范围。
        let hovered = fold.is_none() && idle && app.pointer.hover == Hover::Log(target);
        let named = |name: Option<&String>| name.is_some_and(|n| filter.contains(n));
        let chosen = match row {
            BranchRow::All => filter.is_empty() && view.query.branch_scope == BranchScope::All,
            BranchRow::LocalAll => {
                filter.is_empty() && view.query.branch_scope == BranchScope::Local
            }
            BranchRow::RemoteAll => {
                filter.is_empty() && view.query.branch_scope == BranchScope::Remote
            }
            BranchRow::Branch { index, .. } => named(app.git.branches.get(*index).map(|b| &b.name)),
            BranchRow::Tag(index) => named(app.git.tags.get(*index)),
            _ => false,
        };
        let shown = BranchLine {
            lane: &lane,
            row: band,
            hovered,
            color: row_color(p, chosen, false, hovered),
            clip,
            turned: match fold {
                Some(f) if f.parent == i => Some(f.reveal()),
                _ => None,
            },
        };
        let out = draw_branch_row(app, frame, row, &shown);
        if out.cut {
            long.push(i);
        }
        if fold.is_none() {
            if let Some(spill) = out.spill.filter(|_| hovered) {
                spills.push((spill, target));
            }
            hits.push((band.intersect(area), target));
        }
    }
    // 右边缘的命中范围向两侧各扩展 3 逻辑像素，放在命中表最前面，先于各行判定；打开、关闭
    // 途中不能拖动。
    if parts.branches.w >= parts.branches_w {
        let edge = Rect::new(
            area.right() - 3.0,
            parts.header.y,
            6.0,
            area.bottom() - parts.header.y,
        );
        hits.insert(0, (edge, LogTarget::BranchesEdge));
    }
    // 伸到提交列表上面的名字遮住了右边缘和下面的提交，先判定。
    for spill in spills {
        hits.insert(0, spill);
    }
    let content = LOG_LIST_PAD + rows.len() as f32 * BRANCH_ROW + LOG_LIST_PAD;
    (content - area.h).max(0.0)
}

/// 分支面板里一行的位置和状态。
struct BranchLine<'a> {
    lane: &'a Lane<'a>,
    /// 行的范围（底色铺满它）。
    row: Rect,
    hovered: bool,
    /// 行的底色；没有时为 `None`。
    color: Option<Color>,
    /// 能画的范围：展开、收起途中只到已露出的一段。
    clip: Rect,
    /// 这一行正在展开、收起时箭头转过的比例；没有时按是否展开画。
    turned: Option<f32>,
}

/// 一行画完的结果：名字伸出面板的那一段，名字展开后是否仍写不下。
struct BranchOut {
    spill: Option<Rect>,
    cut: bool,
}

/// 画分支面板的一行 `row`。
fn draw_branch_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: &BranchRow,
    line: &BranchLine<'_>,
) -> BranchOut {
    let p = &*app.palette;
    let (x, _) = line.lane.content;
    let band = line.row;
    let cy = band.y + BRANCH_ROW / 2.0;
    let chevron = |frame: &mut Frame<'_>, depth: usize, open: bool| {
        let turned = line.turned.unwrap_or(f32::from(u8::from(open)));
        let at = (arrow_x(x, depth), cy);
        icons::chevron_turned(frame, at, 6.0, turned * FRAC_PI_2, p.text_dim, line.clip);
    };
    let plain = |frame: &mut Frame<'_>, depth: usize| {
        row_base(
            app,
            frame,
            line.lane,
            (band, depth, band.x),
            line.color,
            line.clip,
        );
    };
    let group = |frame: &mut Frame<'_>, title: &str, count: usize, open: bool| {
        plain(frame, 0);
        chevron(frame, 0, open);
        let text = arrow_x(x, 0) + 10.0;
        ui_text_small(frame, app, text, band, title, p.text_dim, line.clip);
        let colors = (p.hover, p.text_muted);
        draw_count_pill_in(app, frame, band, &count.to_string(), colors, line.clip);
        BranchOut {
            spill: None,
            cut: false,
        }
    };
    match row {
        BranchRow::All | BranchRow::LocalAll | BranchRow::RemoteAll => {
            plain(frame, 0);
            let text = arrow_x(x, 0) + 10.0;
            let title = match row {
                BranchRow::LocalAll => t!("git-log-local-branches"),
                BranchRow::RemoteAll => t!("git-log-remote-branches"),
                _ => t!("git-log-all-branches"),
            };
            ui_text(frame, app, text, band, title, p.text, line.clip);
            BranchOut {
                spill: None,
                cut: false,
            }
        }
        BranchRow::Locals {
            recent,
            count,
            open,
        } => {
            let title = match recent {
                true => t!("git-branch-picker-recent"),
                false => t!("git-branch-picker-other"),
            };
            group(frame, title, *count, *open)
        }
        BranchRow::Remotes { count, open } => {
            group(frame, t!("git-branch-picker-remote"), *count, *open)
        }
        BranchRow::Tags { count, open } => {
            group(frame, t!("git-branch-picker-tags"), *count, *open)
        }
        // 分组里的目录：同文件列表的目录行，箭头、打开或合上的文件夹和名字。
        BranchRow::Folder {
            remote,
            path,
            label,
            depth,
            open,
            ..
        } => {
            let depth = depth + 1;
            let icon = arrow_x(x, depth) + 10.0;
            let key = RowName::Ref(format!("{remote}/{path}/"));
            let text = (label.as_str(), None);
            let marked = app.log_branch_matched(text.0);
            let out = draw_ref_name(
                app,
                frame,
                line,
                (key, true, text),
                (icon, depth),
                &marked,
                &[],
            );
            chevron(frame, depth, *open);
            icons::folder(
                frame,
                (icon, (cy - 6.0).round()),
                *open,
                p.folder,
                line.clip,
            );
            out
        }
        // 当前分支打勾，其余分支前面是淡色的分支记号（远程分支用远程的记号）。
        BranchRow::Branch {
            index,
            depth,
            label,
        } => {
            let depth = depth + 1;
            let icon = arrow_x(x, depth) + 10.0;
            let branch = app.git.branches.get(*index);
            let key = RowName::Ref(branch.map_or_else(String::new, |b| b.name.clone()));
            let text = (label.as_str(), None);
            // 有上游的本地分支名后跟着和上游差的提交数；远程分支、没有上游的不标。
            let counts = branch
                .filter(|b| !b.remote && b.upstream.is_some())
                .map(|b| track::counts(u32::from(b.ahead), u32::from(b.behind)))
                .unwrap_or_default();
            let marked = app.log_branch_matched(text.0);
            let out = draw_ref_name(
                app,
                frame,
                line,
                (key, false, text),
                (icon, depth),
                &marked,
                &counts,
            );
            let at = (icon + icons::FOLDER_WIDTH / 2.0, cy);
            match branch {
                Some(b) if b.current => icons::check(frame, at, 9.0, p.text, line.clip),
                Some(b) => {
                    let mark = match b.remote {
                        true => icons::RefMark::Remote,
                        false => icons::RefMark::Branch,
                    };
                    icons::ref_icon(frame, mark, at, p.text_dim, line.clip);
                }
                None => {}
            }
            out
        }
        BranchRow::Tag(index) => {
            let icon = arrow_x(x, 1) + 10.0;
            let tag = app.git.tags.get(*index).map_or("", String::as_str);
            let key = RowName::Ref(format!("refs/tags/{tag}"));
            let marked = app.log_branch_matched(tag);
            let out = draw_ref_name(
                app,
                frame,
                line,
                (key, false, (tag, None)),
                (icon, 1),
                &marked,
                &[],
            );
            let at = (icon + icons::FOLDER_WIDTH / 2.0, cy);
            icons::ref_icon(frame, icons::RefMark::Tag, at, p.text_dim, line.clip);
            out
        }
        BranchRow::Create(_) | BranchRow::CurrentHead(_) => BranchOut {
            spill: None,
            cut: false,
        },
    }
}

/// 画一行的底色、缩进参考线和名字（`key`、是否目录、文字）：图标从 `icon` 开始，在树里的第
/// `depth` 层。名字放不下时同文件列表在截断处淡出，鼠标停着时展开成全名。
///
/// `marked` 是搜索框的文字在名字里命中的字符下标，铺在名字下面（见 [`draw_name_marks`]）。
/// `counts` 是本地分支和上游差的提交数，紧跟在名字后面：先给它留出宽度，行窄时截短的是名字，
/// 鼠标停着展开全名时也不盖住它。
#[allow(clippy::too_many_arguments)]
fn draw_ref_name(
    app: &App,
    frame: &mut Frame<'_>,
    line: &BranchLine<'_>,
    (key, folder, text): (RowName, bool, (&str, Option<&str>)),
    (icon, depth): (f32, usize),
    marked: &[usize],
    counts: &[Count],
) -> BranchOut {
    let band = line.row;
    let left = icon + LABEL;
    let reserve = match counts.is_empty() {
        true => 0.0,
        false => COUNT_GAP + track::width(frame, app.fonts.ui_small, counts),
    };
    let label = Label {
        key,
        folder,
        text,
        color: app.palette.text,
        span: (left, (band.right() - ROW_PAD - reserve).max(left)),
    };
    let edge = line.lane.spill.unwrap_or(band.right() - ROW_PAD);
    let lane = Lane {
        spill: (reserve > 0.0)
            .then(|| (edge - reserve).max(left))
            .or(line.lane.spill),
        ..*line.lane
    };
    let laid = lay_label(app, frame, &lane, (&label, band, line.hovered));
    let place = (band, depth, laid.end + reserve);
    let spill = row_base(app, frame, line.lane, place, line.color, line.clip);
    let clip = label_clip(&lane, line.clip);
    draw_name_marks(app, frame, (&label, &laid, band), marked, clip);
    draw_laid(app, frame, (&label, &laid, band), line.color, clip);
    let at = (laid.end + COUNT_GAP, band);
    let clip = label_clip(line.lane, line.clip);
    track::draw(frame, app, at, counts, clip, |side| {
        track::ink(&app.palette, side)
    });
    BranchOut {
        spill,
        cut: laid.cut,
    }
}

/// 在名字下面铺搜索命中的底色：`marked` 是名字原文里命中的字符下标（升序，见
/// [`App::log_branch_matched`]），与提交列表筛选的命中标记同色、同圆角。
///
/// 命中落在哪一段文字上就标哪一段：目录行的名字按 `/` 拆成几部分画，跨段的命中不连成一段；折成
/// `…` 的几级、被截断淡出的部分没有文字，不标。名字正在展开、收回时标的是新的内容，与
/// [`draw_laid`] 后画的部分一致。
fn draw_name_marks(
    app: &App,
    frame: &mut Frame<'_>,
    (label, laid, row): (&Label<'_>, &Laid<'_>, Rect),
    marked: &[usize],
    clip: Rect,
) {
    if marked.is_empty() {
        return;
    }
    let (name, _) = label.text;
    let runs = marked_runs(name, marked);
    if runs.is_empty() {
        return;
    }
    let p = &*app.palette;
    let size = app.fonts.ui;
    // 名字只画到 `laid.end`（再往后是截断处的淡出），底色也画到这里为止。
    let clip = Rect::new(clip.x, clip.y, (laid.end - clip.x).max(0.0), clip.h).intersect(clip);
    // 各部分在行内的起点，与 `draw_file_parts`、`draw_dir_parts` 的排法相同：目录行各部分之间是
    // 「/」加两侧的 `CHAIN_GAP`。
    let mut x = label.span.0;
    let slash = frame.measure(Font::ui(size), "/") + 2.0 * CHAIN_GAP;
    // 各部分在名字原文里的位置：按顺序往后找，`…` 段在原文里没有对应的文字。
    let mut at = 0;
    for (k, part) in laid.parts.iter().enumerate() {
        let part = part.as_ref();
        // 分支、标签的名字只有一段，段与段之间的「/」只在目录行有。
        if k > 0 && label.folder {
            x += slash;
        }
        let start = match label.folder {
            true => match name[at..].find(part) {
                Some(found) => at + found,
                None => {
                    x += frame.measure(Font::ui(size), part);
                    continue;
                }
            },
            false => 0,
        };
        let end = start + part.len();
        for run in runs.iter().filter(|r| r.start >= start && r.end <= end) {
            let (from, to) = (run.start - start, run.end - start);
            let inset = frame.measure(Font::ui(size), &part[..from]);
            let width = frame.measure(Font::ui(size), &part[from..to]);
            let mark = Rect::new(x + inset - 1.0, row.y + 5.0, width + 2.0, row.h - 10.0);
            frame.rect_clipped(mark, 3.0, p.search_match, clip);
        }
        x += frame.measure(Font::ui(size), part);
        at = end;
    }
}

/// 把命中的字符下标（升序）合并成连续的字节范围：相邻的字符合成一段，铺成一个圆角矩形。
fn marked_runs(name: &str, marked: &[usize]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (at, ch) in marked.iter().filter_map(|&i| name.char_indices().nth(i)) {
        match runs.last_mut() {
            Some(run) if run.end == at => run.end = at + ch.len_utf8(),
            _ => runs.push(at..at + ch.len_utf8()),
        }
    }
    runs
}
