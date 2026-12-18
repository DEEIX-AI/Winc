//! 状态栏路径段的收缩：放不下时折叠中间的目录，再截短第一段和文件名。

use super::*;

/// 状态栏上显示的一段路径。
pub(super) struct Shown<'a> {
    /// 在各段中的下标；折叠若干段后的「…」为 `None`。
    pub(super) index: Option<usize>,
    /// 显示的文字。
    pub(super) name: Cow<'a, str>,
}

/// 返回 `shown` 各段连同段间箭头的总宽度（逻辑像素）。
pub(super) fn width(frame: &mut Frame<'_>, shown: &[Shown<'_>], size: f32) -> f32 {
    let names: f32 = (shown.iter())
        .map(|part| frame.measure(Font::ui(size), &part.name))
        .sum();
    names + CRUMB_GAP * shown.len().saturating_sub(1) as f32
}

/// 把各段的名字 `names` 排进 `max`（逻辑像素）宽以内。
///
/// 依次折叠靠近第一段的目录、截短第一段、去掉第一段、截短文件名。只有一段时，`path` 为真
/// 表示它是完整路径，按 [`shorten_path`] 截短。
pub(super) fn fit<'a>(
    frame: &mut Frame<'_>,
    names: &[&'a str],
    path: bool,
    size: f32,
    max: f32,
) -> Vec<Shown<'a>> {
    let whole = |index: usize| Shown {
        index: Some(index),
        name: Cow::Borrowed(names[index]),
    };
    let folded = || Shown {
        index: None,
        name: Cow::Borrowed("…"),
    };
    let Some(last) = names.len().checked_sub(1) else {
        return Vec::new();
    };
    if last == 0 {
        let name = match path {
            true => shorten_path(frame, names[0], size, max),
            false => ellipsize(frame, names[0], size, max),
        };
        return vec![Shown {
            index: Some(0),
            name,
        }];
    }
    // 第 1 到 `hidden` 段折叠成一个「…」；`hidden` 为 0 时全部显示。
    for hidden in 0..last {
        let mut shown = vec![whole(0)];
        shown.extend((hidden > 0).then(folded));
        shown.extend((hidden + 1..=last).map(whole));
        if width(frame, &shown, size) <= max {
            return shown;
        }
    }
    let tail = [folded(), whole(last)];
    let room = max - width(frame, &tail, size) - CRUMB_GAP;
    let [mark, file] = tail;
    if room > MIN_TEXT {
        let root = Shown {
            index: Some(0),
            name: ellipsize(frame, names[0], size, room),
        };
        return vec![root, mark, file];
    }
    let mark_w = frame.measure(Font::ui(size), &mark.name) + CRUMB_GAP;
    let file = Shown {
        index: Some(last),
        name: ellipsize(frame, names[last], size, (max - mark_w).max(0.0)),
    };
    vec![mark, file]
}

/// 绘制路径导航段与紧随其后的配置键路径，返回结束横坐标与各可点击段的命中区域。
///
/// `cap_single` 为 `Some(cap)` 时，工作区以外的单段完整路径最多占 `cap`（用于状态栏，避免单段
/// 长路径挤掉消息）。`dim` 为真时用于后台窗格：末段文件名画淡一些，且不显示菜单的按下态。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_trail(
    app: &mut App,
    frame: &mut Frame<'_>,
    bar: Rect,
    clip: Rect,
    mut x: f32,
    budget: f32,
    cap_single: Option<f32>,
    dim: bool,
) -> (f32, Vec<(Rect, usize)>) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let size = app.fonts.ui_small;
    let crumbs = app.crumbs();
    let max = match cap_single {
        Some(cap) if crumbs.len() == 1 => budget.min(cap),
        _ => budget,
    };
    let names: Vec<&str> = crumbs.iter().map(|crumb| crumb.name.as_str()).collect();
    let path = crumbs.first().is_some_and(|crumb| crumb.path.is_some());
    let shown = fit(frame, &names, path, size, max);
    let used = width(frame, &shown, size);
    let pill_h = (STATUS_HEIGHT - 8.0).min(bar.h - 8.0).max(0.0);
    let pill_y = bar.y + (bar.h - pill_h) / 2.0;
    let mut hits = Vec::new();

    for (at, part) in shown.iter().enumerate() {
        let (i, name) = (part.index, &part.name);
        let crumb = i.map(|i| &crumbs[i]);
        if at > 0 {
            let arrow = (x + CRUMB_GAP / 2.0, icon_center_y(app, bar, size));
            icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, clip);
            x += CRUMB_GAP;
        }

        // 有路径的段可点击：悬停时铺按钮底色，其目录菜单打开时显示为按下状态。
        if let Some(i) = i.filter(|_| crumb.is_some_and(|crumb| crumb.path.is_some())) {
            let w = frame.measure(Font::ui(size), name);
            let pill = Rect::new(x - CRUMB_PAD, pill_y, w + 2.0 * CRUMB_PAD, pill_h);
            let hovered = app.pointer.hover == Hover::Crumb(i);
            let pressed = !dim && app.overlays.menu_button == Some(MenuButton::Crumb(i));
            draw_button(frame, p, pill, clip, hovered, pressed);
            if pill.x < clip.right() {
                let visible = pill.w.min(clip.right() - pill.x);
                hits.push((Rect::new(pill.x, pill.y, visible, pill.h), i));
            }
        }

        let color = if !dim && i.is_some_and(|i| i + 1 == crumbs.len()) {
            p.text
        } else {
            p.text_muted
        };
        x = ui_text_small(frame, app, x, bar, name, color, clip);
    }

    // 配置文件中光标所在的键路径：接在文件名之后，颜色较淡，放不下时从中间截短，余下的
    // 宽度不超过 `MIN_TEXT` 时不显示。
    let room = budget - used - CRUMB_GAP;
    if let Some(key_path) = app.key_path().filter(|_| room > MIN_TEXT) {
        let arrow = (x + CRUMB_GAP / 2.0, icon_center_y(app, bar, size));
        icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, clip);
        x += CRUMB_GAP;
        let key_path = ellipsize(frame, &key_path, size, room);
        x = ui_text_small(frame, app, x, bar, &key_path, p.text_muted, clip);
    }

    (x, hits)
}

/// 绘制当前窗格顶部的路径导航栏（`editor.breadcrumbs` 为 `top` 时）。
///
/// 非顶部模式时清空本窗格的路径命中区域，避免切回底部或关闭后残留旧命中。
pub(in crate::view) fn draw_top_breadcrumbs(app: &mut App, frame: &mut Frame<'_>, front: bool) {
    if app.breadcrumbs() != winc_config::Breadcrumbs::Top {
        app.hits.crumbs.clear();
        return;
    }
    let bar = app.layout.breadcrumbs;
    if app.editor.active().is_none() || bar.w <= 0.0 || bar.h <= 0.0 {
        app.hits.crumbs.clear();
        return;
    }
    let x = bar.x + 14.0;
    let budget = (bar.right() - 14.0 - x).max(0.0);
    let (_, hits) = draw_trail(app, frame, bar, bar, x, budget, None, !front);
    app.hits.crumbs = hits;

    // 底部细分隔线把路径栏和正文首行分开；下方紧接插件工具栏时由工具栏画分隔线，不画双线。
    let toolbar_below = front && app.layout.plugin_toolbar.h > 0.0;
    if !toolbar_below {
        let line = Rect::new(bar.x, bar.bottom() - 1.0, bar.w, 1.0_f32.min(bar.h));
        frame.rect(line, app.palette.separator);
    }
}
