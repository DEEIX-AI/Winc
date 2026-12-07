//! 日志标签的几何：三段标题栏与分支面板、提交列表、详情一栏对齐，以及各栏的尺寸常量。

use cpui_render::Rect;

/// 标题栏的高度（逻辑像素）。
///
/// 等于差异视图的标题栏高度，使两类标签的标题栏对齐。
pub(crate) const LOG_HEADER: f32 = 36.0;
/// 筛选输入框与分支按钮之间的间距（逻辑像素）。
pub(crate) const LOG_FILTER_GAP: f32 = 8.0;
/// 详情一栏最下面一行快捷键或比较提示的高度（逻辑像素）。
pub(crate) const DETAILS_FOOTER: f32 = 30.0;
/// 详情一栏的最小宽度与最大宽度（逻辑像素）。
///
/// 取自调参：300 可容纳提交说明和文件名；宽于 520 时提交列表过窄。拖动分隔线后不受上限
/// 限制，只为列表保留 [`LIST_MIN`]。
const DETAILS_MIN: f32 = 300.0;
const DETAILS_MAX: f32 = 520.0;
/// 标题栏筛选输入框的最宽和最窄宽度（逻辑像素）。
const SEARCH_MAX: f32 = 220.0;
const SEARCH_MIN: f32 = 120.0;
/// 标题栏不窄于该宽度时筛选输入框最宽（逻辑像素，取自调参），再窄 `SEARCH_SPAN` 时最窄。
const SEARCH_ROOMY: f32 = 760.0;
const SEARCH_SPAN: f32 = 240.0;
/// 列表和详情上下排列时详情占的比例。
const STACKED_DETAILS: f32 = 0.45;
/// 提交列表的最小宽度（逻辑像素）。
///
/// 取自调参：可容纳提交图、作者名和时间三栏。
const LIST_MIN: f32 = 360.0;

/// 详情中文件行的高度（逻辑像素）。
///
/// 由图标按钮的高度决定：容纳 24 像素高的图标按钮，上下各留 1 像素。
pub(crate) const LOG_FILE_ROW: f32 = 26.0;
/// 提交列表第一行上方的留白（逻辑像素）。
///
/// 留白属于滚动内容，使第一行与标题栏的分隔线之间保持间距，滚动时各行仍可移到标题栏下方，
/// 选中行的底色不与分隔线相接。取值等于侧栏各块之间的间距（`SIDEBAR_GAP`）；详情一栏的
/// 第一行与之对齐（[`details_top`]）。
pub(crate) const LOG_LIST_PAD: f32 = crate::theme::SIDEBAR_GAP;

/// 返回详情一栏第一行（高 24 逻辑像素的说明）的上沿到该栏顶部的距离（逻辑像素）。
///
/// 该偏移使左侧列表第一行与右侧说明垂直居中对齐，两栏的第一行文字位于同一基线。
pub(crate) fn details_top(line_height: f32) -> f32 {
    LOG_LIST_PAD + (line_height - 24.0) / 2.0
}

/// 左侧分支面板的默认宽度（逻辑像素）：小号字约 24 个字符，常见的分支名（含远程名）写得下，
/// 更长的截短，可拖动右边缘加宽。
pub(crate) const BRANCHES_W: f32 = 200.0;
/// 拖动后分支面板的最小、最大宽度（逻辑像素）。
///
/// 上限是默认宽度的五倍：留出树里各层缩进（各占 [`crate::theme::TREE_INDENT`]）与图标之后，
/// 仍能写下 `origin/feature/2025-q4-some-long-branch-description` 这类很长的远程分支名。实际
/// 可见的上限还要受提交列表、详情一栏的最小宽度限制（见 [`log_parts`]）。
const BRANCHES_RANGE: (f32, f32) = (140.0, 1000.0);

/// 日志标签的几何。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LogParts {
    /// 顶部标题栏的垂直范围：与编辑区同宽、高 [`LOG_HEADER`]，三段标题共用这一高度。
    pub header: Rect,
    /// 分支面板上方的标题；面板关闭或放不下时宽度为 0。
    pub branches_header: Rect,
    /// 提交列表上方的标题。
    pub list_header: Rect,
    /// 详情一栏上方的标题；收起或上下排列时宽度为 0。
    pub details_header: Rect,
    /// 左侧的分支面板；不显示时宽度为 0。
    pub branches: Rect,
    /// 分支面板完全打开时的宽度；放不下时为 0。
    pub branches_w: f32,
    /// 左侧的提交列表。
    pub list: Rect,
    /// 右侧的详情一栏；`stacked` 时在列表下方。
    pub details: Rect,
    /// 放不下并排的列表和详情：详情在列表下方，分隔线不能拖动。
    pub stacked: bool,
}

impl LogParts {
    /// 显示、隐藏分支面板的按钮：面板开着时在左侧标题栏，关着时在列表标题栏最左边。
    pub(crate) fn branches_button(&self) -> Rect {
        let header = if self.branches_header.w > 0.0 {
            self.branches_header
        } else {
            self.list_header
        };
        tool_in(header, 0, false)
    }

    /// 提交列表标题栏右端从右往左的第 `i` 个按钮（从 0 起）。
    ///
    /// 详情并排显示时从右往左是刷新、「⋯」；否则从右往左依次是详情栏开关、刷新、「⋯」。
    fn list_tool(&self, i: usize) -> Rect {
        tool_in(self.list_header, i, true)
    }

    /// 详情栏开关：详情并排显示时在整条标题栏最右边（详情标题栏右端），否则在列表标题栏最右边。
    pub(crate) fn details_toggle(&self) -> Rect {
        if self.details_header.w > 0.0 {
            tool_in(self.details_header, 0, true)
        } else {
            self.list_tool(0)
        }
    }

    /// 刷新按钮：始终在列表标题栏右端。详情并排时是该栏最右边；否则在详情栏开关的左边。
    pub(crate) fn refresh_button(&self) -> Rect {
        self.list_tool(if self.details_header.w > 0.0 { 0 } else { 1 })
    }

    /// 选择显示哪几列的「⋯」按钮：在列表标题栏右端，刷新的左边；详情收起或上下排列时还在
    /// 开关的左边。
    pub(crate) fn columns_button(&self) -> Rect {
        self.list_tool(if self.details_header.w > 0.0 { 1 } else { 2 })
    }

    /// 列表标题栏左侧各项最远画到的位置：「⋯」按钮左边留 8（逻辑像素）。
    pub(crate) fn header_limit(&self) -> f32 {
        self.columns_button().x - 8.0
    }

    /// 列表标题栏左侧的提交筛选输入框。
    ///
    /// 分支面板关着时在面板开关右边；开着时开关在左侧标题栏，输入框从列表标题栏左端起。
    pub(crate) fn search(&self) -> Rect {
        let header = self.list_header;
        let x = if self.branches_header.w > 0.0 {
            header.x + 8.0
        } else {
            self.branches_button().right() + 6.0
        };
        // 列表标题栏从 `SEARCH_ROOMY` 窄到 `SEARCH_ROOMY - SEARCH_SPAN` 时，输入框按比例变窄，
        // 窄窗格里不超过右端工具按钮的左边界。
        let t = ((header.w - (SEARCH_ROOMY - SEARCH_SPAN)) / SEARCH_SPAN).clamp(0.0, 1.0);
        let room = (self.header_limit() - x).max(0.0);
        let w = (SEARCH_MIN + (SEARCH_MAX - SEARCH_MIN) * t).min(room);
        Rect::new(x, header.y + 6.0, w.round(), header.h - 12.0)
    }

    /// 左侧标题栏里的分支、标签搜索输入框；面板关闭时宽度为 0。
    ///
    /// 在面板开关右边，随面板变窄而变窄，不超出标题栏右边缘。
    pub(crate) fn branch_search(&self) -> Rect {
        let header = self.branches_header;
        if header.w <= 0.0 {
            return Rect::new(header.x, header.y + 6.0, 0.0, header.h - 12.0);
        }
        let x = self.branches_button().right() + 6.0;
        let room = (header.right() - 8.0 - x).max(0.0);
        Rect::new(x, header.y + 6.0, room.round(), header.h - 12.0)
    }
}

/// 标题栏 `header` 中边长 24 的按钮：`from_right` 时是从右往左的第 `i` 个（彼此相隔 4，最右
/// 一个离右边缘 10），否则是左边距 8 的第 `i` 个（逻辑像素）。
fn tool_in(header: Rect, i: usize, from_right: bool) -> Rect {
    let (size, gap) = (24.0, 4.0);
    let x = if from_right {
        header.right() - 10.0 - size - i as f32 * (size + gap)
    } else {
        header.x + 8.0 + i as f32 * (size + gap)
    };
    Rect::new(x, header.y + (header.h - size) / 2.0, size, size)
}

/// 按列表、详情和分支面板的位置排出与之对齐的三段标题。
fn with_headers(
    header: Rect,
    branches: Rect,
    branches_w: f32,
    list: Rect,
    details: Rect,
    stacked: bool,
) -> LogParts {
    let (y, h) = (header.y, header.h);
    let details_w = if stacked { 0.0 } else { details.w };
    LogParts {
        header,
        branches_header: Rect::new(branches.x, y, branches.w, h),
        list_header: Rect::new(list.x, y, list.w, h),
        details_header: Rect::new(details.x, y, details_w, h),
        branches,
        branches_w,
        list,
        details,
        stacked,
    }
}

/// 返回日志标签中各部分的位置。
///
/// 标题栏分成与分支面板、提交列表、详情一栏对齐的三段；详情默认约占 38% 的宽度，拖动分隔线后
/// 为 `details_w`。最左边是分支面板，宽 `branches_w`（拖动右边缘后的宽度，`None` 是默认宽度），
/// 露出 `branches`（0 到 1，打开、关闭途中在两者之间），左侧标题随之一同收起；列表和详情不够
/// 最小宽度时面板变窄，窄到最小宽度仍放不下时不显示。详情收起或上下排列时右侧标题宽度为 0。
pub(crate) fn log_parts(
    editor: Rect,
    (details_w, details_shown): (Option<f32>, f32),
    (branches_w, branches): (Option<f32>, f32),
) -> LogParts {
    let header = Rect::new(editor.x, editor.y, editor.w, LOG_HEADER);
    let body_h = (editor.h - LOG_HEADER).max(0.0);
    let (min, max) = BRANCHES_RANGE;
    let details_need = if details_shown > 0.0 {
        DETAILS_MIN
    } else {
        0.0
    };
    let width =
        (branches_w.unwrap_or(BRANCHES_W).clamp(min, max)).min(editor.w - LIST_MIN - details_need);
    let branches_w = if width >= min { width.round() } else { 0.0 };
    let side = branches_w * branches;
    let branches = Rect::new(editor.x, header.bottom(), side, body_h);
    let editor = Rect::new(editor.x + side, editor.y, editor.w - side, editor.h);
    // 详情栏收起时列表占满剩余空间。
    if details_shown <= 0.0 {
        let stacked = editor.w < LIST_MIN + DETAILS_MIN;
        let list = Rect::new(editor.x, header.bottom(), editor.w, body_h);
        let details = if stacked {
            Rect::new(editor.x, list.bottom(), editor.w, 0.0)
        } else {
            Rect::new(list.right(), header.bottom(), 0.0, body_h)
        };
        return with_headers(header, branches, branches_w, list, details, stacked);
    }
    // 并排放不下最小宽度的列表和详情：详情放到列表下方。
    if editor.w < LIST_MIN + DETAILS_MIN {
        let details_h = ((body_h * STACKED_DETAILS).round() * details_shown).round();
        let list = Rect::new(editor.x, header.bottom(), editor.w, body_h - details_h);
        let details = Rect::new(editor.x, list.bottom(), editor.w, details_h);
        return with_headers(header, branches, branches_w, list, details, true);
    }
    // 窗口较窄时详情最多占一半宽度；较宽时至少为列表保留 `LIST_MIN`。
    let max = (editor.w - LIST_MIN).max(editor.w * 0.5);
    let details_w = match details_w {
        Some(w) => w.max(DETAILS_MIN),
        None => (editor.w * 0.38).clamp(DETAILS_MIN, DETAILS_MAX),
    }
    .min(max);
    let details_w = (details_w * details_shown).round();
    let list = Rect::new(editor.x, header.bottom(), editor.w - details_w, body_h);
    let details = Rect::new(list.right(), header.bottom(), details_w, body_h);
    with_headers(header, branches, branches_w, list, details, false)
}
