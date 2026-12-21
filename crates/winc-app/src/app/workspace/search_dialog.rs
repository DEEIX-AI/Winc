//! 在文件中查找的对话框：标题行是标题、结果统计，右端是范围（整个项目或当前文件所在的目录）、「在底
//! 部显示」和关闭按钮；下面依次是查询框（右端是搜索选项和「过滤」）、文件掩码、各处匹配和选中处的上
//! 下文。拖动标题行的空白处移动、拖动边缘改变大小，按 Esc、关闭按钮或打开一处结果时关闭。
//!
//! 「在面板中显示」把结果放进面板的「搜索」标签：顶部一行是查询和结果统计，左边是各处匹配，右边是
//! 选中处的上下文，与对话框共用查询、结果和选中项；面板标题栏上的「在对话框中打开」回到对话框。
//! 位置浮窗（书签、用法、定义）的「在面板中显示」把条目放进面板，每种条目一个标签，与「搜索」标签
//! 并列。

mod dock;
pub(crate) mod records;
pub(crate) mod rows;
mod session;

pub(crate) use records::{DockFile, DockRow, RecordSel, SearchRecord};

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use cpui_render::Rect;
use winc_editor::{FileResult, LineMatch, ProjectSearch, Query};
use winc_syntax::Token;

use super::global::SEARCH_DELAY;
use super::picker::PICKER_ROW;
use super::*;
use crate::app::editor::definition::{Place, Places, PlacesKind};
use winc_layout::{PanelButton, PickerParts};

/// 对话框中输入框和预览标题行的高度（逻辑像素）。
const FIELD_H: f32 = 28.0;
const PREVIEW_HEAD: f32 = 30.0;
/// 卡片顶边到标题行里按钮的距离（逻辑像素）；标题行下面、输入框下面也留这么多。
const INSET: f32 = 12.0;
/// 卡片左右两边到内容的距离（逻辑像素），同其他对话框：输入框的边框、列表和预览中选中一行的
/// 底色、标题的左边、关闭按钮里叉的右边都在这条线上。
pub(crate) const SIDE: f32 = winc_theme::SETTINGS_PAD;
/// 快速打开面板的一行里，底色比行缩进的距离（逻辑像素，见 `draw_rows`）。
const ROW_INSET: f32 = 6.0;
/// 输入的文字、列表和预览的文件图标共用的左边（离卡片左边，逻辑像素）：输入框的边框往里
/// 8，列表的图标在行里缩进 `PICKER_ICON_X`。
const TEXT_X: f32 = SIDE - ROW_INSET + crate::app::PICKER_ICON_X;
/// 关闭按钮里叉的边长（逻辑像素）。
pub(crate) const CLOSE_MARK: f32 = 7.0;
/// 范围分段控件中一段的宽度（逻辑像素）。
const SEGMENT_W: f32 = 72.0;
/// 预览区上下的留白（逻辑像素）。
pub(crate) const PREVIEW_PAD: f32 = 4.0;
/// 边缘上可以拖动改变大小的宽度（逻辑像素）。
const EDGE: f32 = 6.0;
/// 对话框的默认大小和最小大小（逻辑像素）。
const DEFAULT_SIZE: (f32, f32) = (760.0, 600.0);
const MIN_SIZE: (f32, f32) = (480.0, 360.0);

/// 记录开关打开时，流式期间 sync+rebuild 的最小间隔（毫秒）：后端每 ≤50ms 送一批，这里把
/// 批次合并成每 250ms 换一次快照，界面按自己的节奏取最新结果（引擎版本照常递增，不受影响）。
/// 到点由 [`App::poll_sync_search_dialog`] 把 `synced_at + 本间隔` 作为精确唤醒时刻交回事件循环
/// （不是等下一个 100ms 心跳），结果刷新延迟因此钉在 250ms + 一个调度量子内。
/// 搜索结束（Done）与用户交互不走节流，见 [`App::poll_sync_search_dialog`]、
/// [`App::flush_search_sync`]。**这是记录开关内唯一允许的可见差异（结果刷新节奏 ≤250ms）。**
const RECORD_SYNC_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);

/// 流式批次这一拍怎么同步（见 [`App::poll_sync_search_dialog`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamSync {
    /// 立刻把最新结果换上（终态、没有节流）。
    Sync,
    /// 结果没人看得见：整段跳过（连 `Place` 克隆都不做），记下待补。
    Hidden,
    /// 还在节流窗口里：到给定时刻再换——[`App::poll_search_dialog`] 按它精确唤醒。
    Wait(std::time::Instant),
    /// 没有待换的批次：什么都不做（不空转、不刷新节流基准）。
    Idle,
}

/// 流式批次的同步决定（HIGH-1）：搜索结束（`!running`）必须立刻同步终态——测试与「搜完就看」
/// 都靠它，可见性守卫只挡还在跑的批次；开着记录开关时按可见性与 ≥250ms 节流合并，`Wait` 给出
/// 到点的精确唤醒时刻，把最坏刷新延迟钉在 [`RECORD_SYNC_INTERVAL`] 内（而不是「窗口 + 下一个
/// 100ms 心跳」的 ~300ms）。关开关的平铺路径不走这里（见 [`App::poll_sync_search_dialog`]）。
fn stream_sync_decision(
    running: bool,
    visible: bool,
    pending: bool,
    synced_at: Option<Instant>,
    now: Instant,
) -> StreamSync {
    if !running {
        return StreamSync::Sync;
    }
    if !visible {
        return StreamSync::Hidden;
    }
    if !pending {
        return StreamSync::Idle;
    }
    match synced_at {
        Some(at) if now.saturating_duration_since(at) < RECORD_SYNC_INTERVAL => {
            StreamSync::Wait(at + RECORD_SYNC_INTERVAL)
        }
        _ => StreamSync::Sync,
    }
}

/// 对话框中可以点击的部位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogPart {
    /// 标题行的空白处：按住拖动。
    Title,
    /// 右上角的关闭按钮。
    Close,
    /// 关闭按钮左边的「在底部显示」。
    Dock,
    /// 统计文字左边的「停止」：搜索进行中时才画得出来，让后台搜索尽快结束（见
    /// [`App::stop_search_dialog`]）。
    StopSearch,
    /// 复制全部匹配行。
    CopyAll,
    /// 在编辑器中打开结果。
    OpenInEditor,
    /// 查询输入框。
    Query,
    /// 查询框右端的「过滤」：显示或隐藏文件掩码。
    MaskToggle,
    /// 文件掩码输入框。
    Mask,
    /// 范围：0 整个项目，1 目录，2 当前文件。
    Scope(usize),
    /// 搜索选项开关：0 区分大小写，1 全字匹配，2 正则。
    Option(usize),
    /// 结果列表中的一行。
    Row(usize),
    /// 其余部分（预览区）。
    Body,
    /// 边缘：横向、纵向各自是 -1（左、上）、0 或 1（右、下）。
    Edge(i8, i8),
}

/// 「在文件中查找」的搜索范围：整个项目、指定目录、当前文件或所有打开的文档。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SearchScope {
    #[default]
    Project,
    Directory,
    File,
    /// 所有打开的文档：走 `start_in_open`（与侧栏「仅在已打开文件中搜索」同一条路径），结果进
    /// 记录列表；**只有记录开关打开时这一段才存在**（见 [`App::search_records_on`]）。
    OpenedDocs,
}

impl SearchScope {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Project => 0,
            Self::Directory => 1,
            Self::File => 2,
            Self::OpenedDocs => 3,
        }
    }

    /// 范围分段控件里显示几段：记录开关关着时没有「所有打开的文档」这一段（红线：关开关时
    /// 现有路径零改动）。
    pub(crate) fn segments(records: bool) -> usize {
        if records { 4 } else { 3 }
    }
}

/// 对话框各部件的位置。
#[derive(Debug, Clone, Copy)]
pub(crate) struct DialogParts {
    pub card: Rect,
    /// 标题行：按住可以拖动对话框，从卡片顶边到 `bar` 的下沿。
    pub header: Rect,
    /// 标题行里放标题、结果统计和按钮的一条：左边是标题和结果统计，右端依次是范围、「在底部
    /// 显示」和关闭按钮。
    pub bar: Rect,
    pub close: Rect,
    pub dock: Rect,
    pub open_in_editor: Rect,
    pub copy_all: Rect,
    /// 范围分段控件的底槽和其中的四段（整个项目、目录、当前文件、所有打开的文档）；记录开关关着
    /// 时只有前三段（见 [`SearchScope::segments`]），第四段是空矩形，点不到也画不出。
    pub track: Rect,
    pub scopes: [Rect; 4],
    /// 范围左边的「停止」按钮；**只有记录开关打开时才占位**（关着时是空矩形，统计文字仍一直排到
    /// 范围控件，红线：关开关时路径零改动），占了位之后位置一直留着（免得搜索开始时整行跳动），
    /// 只在搜索进行中时画出来、才点得到。
    pub stop: Rect,
    /// 查询框、其中查询文字的区域、搜索选项开关和「过滤」。
    pub query_row: Rect,
    pub query: Rect,
    pub options: [Rect; 3],
    pub mask_toggle: Rect,
    /// 文件掩码的输入框；隐藏时高度为 0。
    pub mask: Rect,
    /// 结果列表，按快速打开面板的行排布。
    pub list: PickerParts,
    /// 预览的标题行（文件名和所在目录）和代码区。
    pub preview_head: Rect,
    pub preview: Rect,
}

/// 在文件中查找的对话框的状态；关闭后保留，下次打开沿用位置、大小、查询、选项和结果。
#[derive(Default)]
pub struct SearchDialog {
    pub(crate) open: bool,
    /// 拖动或改过大小后的位置；`None` 时在编辑区中居中。
    pub(crate) frame: Option<Rect>,
    pub(crate) query: crate::field::TextField,
    /// 文件掩码：逗号分隔的 glob；显示时只搜索匹配的文件。
    pub(crate) mask: crate::field::TextField,
    pub(crate) mask_on: bool,
    /// 搜索范围：整个项目、目录或当前文件。
    pub(crate) scope: SearchScope,
    /// 范围是「目录」时搜索的目录。
    pub(crate) dir: Option<PathBuf>,
    /// 范围是「当前文件」时搜索的文档（未命名文档也支持）。
    pub(crate) file_doc: Option<DocumentId>,
    pub(crate) engine: ProjectSearch,
    pub(crate) case_sensitive: bool,
    pub(crate) whole_word: bool,
    pub(crate) regex: bool,
    /// 查询变化后开始搜索的时刻。
    pub(crate) due: Option<Instant>,
    /// 列出的各处匹配，沿用位置浮窗的条目。
    pub(crate) places: Option<Places>,
    /// 列出的条目序号（全部条目）。
    pub(crate) hits: Vec<usize>,
    /// 各条目匹配的长度（字符）。
    pub(crate) lens: Vec<usize>,
    version: Option<u64>,
    pub(crate) selected: usize,
    pub(crate) scroll: f32,
    /// 预览区的内容，见 [`Context`]。
    context: Option<Context>,
    /// 预览区代码的横向滚动量（逻辑像素）；`None` 时自动滚到露出匹配，换了选中处时恢复为
    /// `None`。
    pub(crate) preview_x: Option<f32>,
    /// 结果各行的高亮状态，见 [`rows::RowStates`]。
    pub(crate) rows: rows::RowStates,
    /// 新的搜索还没有结果，列出的仍是上一次的结果（淡色显示）。
    pub(crate) stale: bool,
    /// 上一次的结果换成新的结果时回到第一条。
    reset_pending: bool,
    /// 面板里有「搜索」标签，列出查找结果。
    pub(crate) docked: bool,
    /// 列出的不是查找结果，而是从位置浮窗放进面板的书签、用法或定义（见
    /// [`App::pin_places`]）；再次查找时换回查找结果。
    pub(crate) pinned: Option<PlacesKind>,
    /// 列出的是书签时，排在最前的文档和列出时书签的摘要：书签增删或文档修改后重新列出（见
    /// [`App::refresh_pinned_bookmarks`]）。
    pinned_bookmarks: Option<PinnedBookmarks>,
    /// 放进面板的各种条目，每种一个标签，按放进来的先后排列。正在列出的一种的条目在上面各字段中，
    /// 它在这里的一项存着换下来的查找结果的列表；切换时互换（见 [`Listed`]）。
    pins: Vec<(PlacesKind, Listed)>,
    /// 面板正在显示结果标签（而不是终端）。
    pub(crate) in_panel: bool,
    /// 本次运行中移动过的结果标签各在哪一侧（右侧为真），最近移动的在后（见
    /// [`App::result_tab_right`]）。
    pub(crate) sides: Vec<(ResultTab, bool)>,
    /// 「搜索」标签是从现场恢复的，还没有重新搜索：显示时搜索（见 [`App::poll_search_dialog`]）。
    rerun: bool,
    /// Vim 模式中对话框处于普通模式：输入框按 `Esc` 进入，字母键在结果中移动而不输入查询（见
    /// [`App::vim_list_key`]）；回到输入、重新打开或点击输入框时结束。
    pub(crate) vim_normal: bool,
    /// 记录模式下已冻结的记录，**最新在前**（`frozen[0]` 是最近冻结的一条）；关着开关时也留在
    /// 内存里，再打开恢复显示。
    pub(crate) frozen: Vec<SearchRecord>,
    /// `frozen[0]` 正是活动记录当前所列结果的快照（新查询刚冻结、结果还没换上）：重建可见行时
    /// 不再摊平活动记录，同一批匹配不显示两遍；新结果换入时由 `sync_search_dialog` 清掉。
    pub(crate) frozen_active: bool,
    /// 活动记录（当前这次搜索）的记录层折叠。
    pub(crate) active_collapsed: bool,
    /// 活动记录的文件层折叠（按绝对路径，与冻结记录互不串台）。
    pub(crate) active_collapsed_files: HashSet<PathBuf>,
    /// 可见行摊平后的三层列表（记录 → 文件 → 匹配），见 [`DockRow`]；重建时机见
    /// [`App::rebuild_dock_rows`]。
    pub(crate) dock_rows: Vec<DockRow>,
    /// 每条记录的文件分组（完整路径、显示用的路径、匹配数），下标是记录号，组内下标是
    /// [`DockRow::File`] 的第二个下标。
    pub(crate) dock_files: Vec<Vec<DockFile>>,
    /// 记录模式下选中的匹配行的稳定键（防流式重建漂移），见 [`RecordSel`]。
    pub(crate) record_selected: Option<RecordSel>,
    /// 「Find All」后自动关掉浮动对话框：正在等的这次搜索的查询文本（见
    /// [`App::run_search_dialog`]）。搜完命中>0 就关，0 命中或换了查询就作废。
    auto_close: Option<String>,
    /// 列出的这批结果对应的查询（`sync_search_dialog` 装入结果时记下）：`stale` 窗口里引擎已经
    /// 换成新查询而 `hits` 还是上一批的，记录标题按它取（见 `record_head`）。
    listed_query: Option<Query>,
    /// 选中冻结记录里的一处匹配时，预览用的 Place 与匹配长度（clone 一份，不动 `places`，那组
    /// 字段与 pins 共用）。
    pub(crate) frozen_preview: Option<(Place, usize)>,
    /// 记录列表的光标行（`dock_rows` 的下标）。
    pub(crate) dock_cursor: usize,
    /// 上次构建 `dock_rows` 时的记录模式开关状态，见 [`App::refresh_dock_rows`]。
    pub(crate) dock_rows_on: bool,
    /// 上次构建 `dock_rows` 时「同一行只显示一条」的开关状态，见 [`App::refresh_dock_rows`]。
    pub(crate) dedup_on: bool,
    /// 与 `dock_rows` 等长的每行要画的高亮区间：「同一行只显示一条」开着时，同行其余命中的高亮
    /// 并进保留的那处（见 `dedup_groups`），绘制按它分段；关着时为空，绘制退回 `Place` 自己的
    /// `marks`（见 `draw_record_match_row`）。
    pub(crate) dock_row_marks: Vec<Vec<std::ops::Range<usize>>>,
    /// 上一次把结果换进 `places`/`hits` 的时刻：记录开关打开时，流式批次按
    /// [`RECORD_SYNC_INTERVAL`] 节流合并（见 [`App::poll_sync_search_dialog`]）。
    synced_at: Option<Instant>,
    /// 上一次流式同步因为「停靠标签不可见、对话框也关着」被整段跳过：结果重新可见时由
    /// [`App::catch_up_search_results`] 补一次全量同步，第一帧就是终态（见 HIGH-1(b)）。
    sync_skipped_hidden: bool,
    /// 冻结记录段的可见行缓存（`rec >= 1` 的部分）：活动记录每批重摊，冻结段原样拼在后面，
    /// 只有冻结记录本身变化时才由 [`App::rebuild_dock_rows`] 整体重算（见 HIGH-1(d)）。
    dock_rows_frozen: Vec<DockRow>,
    /// 冻结记录段的文件信息缓存，下标是 `rec - 1`；`dock_files` 只放活动记录（下标 0）。
    dock_files_frozen: Vec<Vec<DockFile>>,
    /// 冻结记录段的合并高亮缓存，与 `dock_rows_frozen` 等长；关着「同一行只显示一条」时为空。
    dock_row_marks_frozen: Vec<Vec<std::ops::Range<usize>>>,
}

/// 面板里的一个结果标签：`None` 是「搜索」标签，其余是放进来的某一种条目。
pub(crate) type ResultTab = Option<PlacesKind>;

/// 一份列表：条目、选中项、滚动量，以及列出书签时排在最前的文档和书签的摘要（见
/// [`SearchDialog::pinned_bookmarks`]）。
#[derive(Default)]
struct Listed {
    places: Option<Places>,
    hits: Vec<usize>,
    lens: Vec<usize>,
    selected: usize,
    scroll: f32,
    bookmarks: Option<PinnedBookmarks>,
}

/// 辅助栏列出的书签：哪个文档的书签排在最前（见 [`App::bookmark_places`]），以及列出时整个
/// 工作区书签的摘要（见 [`App::bookmarks_digest`]）。摘要为 `None` 时下次唤醒就重新列出。
#[derive(Clone, Copy)]
struct PinnedBookmarks {
    first: Option<DocumentId>,
    digest: Option<u64>,
}

impl SearchDialog {
    /// 列出的条目与 `list` 互换，预览和各行的高亮状态重新生成。
    fn swap_list(&mut self, list: &mut Listed) {
        std::mem::swap(&mut self.places, &mut list.places);
        std::mem::swap(&mut self.hits, &mut list.hits);
        std::mem::swap(&mut self.lens, &mut list.lens);
        std::mem::swap(&mut self.selected, &mut list.selected);
        std::mem::swap(&mut self.scroll, &mut list.scroll);
        std::mem::swap(&mut self.pinned_bookmarks, &mut list.bookmarks);
        self.rows.reset();
        self.context = None;
        self.preview_x = None;
        self.stale = false;
    }
}

/// 选中行、首行、预览文字与着色范围。
type SearchContext = (usize, usize, Vec<String>, Vec<Vec<Token>>);
type ContextLines = (Vec<String>, Vec<Vec<Token>>, bool);

/// 缓存的预览内容。
struct Context {
    /// 选中处的路径和行号。
    at: (PathBuf, usize),
    /// 要取的行数；文件较短时多于 `lines` 的行数。
    taken: usize,
    /// 首行的行号。
    first: usize,
    lines: Vec<String>,
    tokens: Vec<Vec<Token>>,
    document: Option<(winc_editor::DocumentId, u64, &'static str, u64)>,
    /// 所用的词法规则均已就绪。
    settled: bool,
    pending: Option<mpsc::Receiver<ContextLines>>,
}

/// 辅助栏的「搜索」标签中各部件的位置。
#[derive(Debug, Clone, Copy)]
pub(crate) struct DockParts {
    /// 顶部一行，与快速打开的输入行相同：放大镜、查询，右端是结果统计、搜索选项和导出按钮；
    /// `query` 是查询文字最多能占的区域。
    pub summary: Rect,
    pub query: Rect,
    pub options: [Rect; 3],
    /// 搜索选项左边的「停止」按钮；**只有记录开关打开时才占位**（关着时是空矩形，查询框仍一直
    /// 排到搜索选项，红线：关开关时路径零改动），占了位之后位置一直留着（免得搜索开始时整行跳
    /// 动），只在搜索进行中时画出来、才点得到。
    pub stop: Rect,
    pub actions_divider: Rect,
    pub copy_all: Rect,
    pub open_in_editor: Rect,
    /// 结果列表，按快速打开面板的行排布。
    pub list: PickerParts,
    /// 右边的预览区。
    pub preview: Rect,
}

impl SearchDialog {
    fn query_of(&self) -> Query {
        Query {
            text: self.query.text().to_owned(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            include: if self.mask_on {
                self.mask.text().to_owned()
            } else {
                String::new()
            },
            ..Query::default()
        }
    }

    /// 搜索正在后台进行，或查询变化后还没开始搜（防抖窗口里）：统计行上画「停止」按钮。
    pub(crate) fn searching(&self) -> bool {
        self.engine.is_running() || self.due.is_some()
    }
}

impl App {
    /// 「在文件中查找」打开在哪里：设置中没写时按键位方案，`idea`、`eclipse` 为对话框（Eclipse 的
    /// 「搜索」同样是对话框）。
    pub(crate) fn search_style(&self) -> winc_config::SearchStyle {
        use winc_config::SearchStyle;
        use winc_keymap::Preset;
        self.config.find_in_files.unwrap_or_else(|| {
            let keymap = self.config.keymap.as_deref().and_then(Preset::from_key);
            match keymap.unwrap_or_default() {
                Preset::Idea | Preset::Eclipse => SearchStyle::Dialog,
                Preset::VsCode => SearchStyle::Sidebar,
            }
        })
    }

    /// 打开对话框：焦点在编辑区、有合适的选区（没有选区时为光标所在的词）时用它作为查询，否则
    /// 沿用上次的查询（见 [`Self::files_search_seed`]）；查询全选，焦点放进输入框。没有打开目录时
    /// 改为在侧栏中只搜打开的文件（见 [`Self::show_global_search`]）。
    pub(in crate::app) fn open_search_dialog(&mut self) {
        let seed = self.files_search_seed();
        self.open_search_dialog_with(seed);
    }

    /// 从侧栏的搜索面板打开对话框，带上面板的查询、过滤条件和搜索选项；面板没有查询时与
    /// [`Self::open_search_dialog`] 相同。
    pub(in crate::app) fn open_search_dialog_from_panel(&mut self) {
        let g = &self.panels.global;
        let query = g.query.text().to_owned();
        let include = g.include.text().trim().to_owned();
        let (case, word, regex) = (g.case_sensitive, g.whole_word, g.regex);
        let dir = (!include.is_empty() && !include.contains([',', '*', '?', '[', '{']))
            .then(|| {
                let root = self.editor.root()?;
                let rel = include.strip_prefix("./").unwrap_or(&include);
                let path = root.join(rel);
                winc_backend::fs::is_dir(&path).then_some(path)
            })
            .flatten();
        let d = &mut self.search_dialog;
        let options = (d.case_sensitive, d.whole_word, d.regex);
        (d.case_sensitive, d.whole_word, d.regex) = (case, word, regex);
        if options != (case, word, regex) {
            d.engine.clear();
        }
        if let Some(dir) = dir {
            d.scope = SearchScope::Directory;
            d.dir = Some(dir);
            d.mask_on = false;
            return self.open_search_dialog_core((!query.is_empty()).then_some(query), true);
        }
        if !include.is_empty() {
            d.mask.set_text(&include);
            d.mask_on = true;
        }
        if query.is_empty() {
            return self.open_search_dialog();
        }
        self.open_search_dialog_with(Some(query));
    }

    /// 打开对话框并限定在指定目录 `dir` 中搜索（如文件树右键「在文件夹中查找」）。
    pub(in crate::app) fn open_search_dialog_in_dir(&mut self, dir: PathBuf) {
        let seed = self.files_search_seed();
        let d = &mut self.search_dialog;
        let moved = d.scope != SearchScope::Directory || d.dir.as_ref() != Some(&dir);
        d.scope = SearchScope::Directory;
        d.dir = Some(dir);
        if moved {
            d.engine.clear();
        }
        self.open_search_dialog_core(seed, true);
    }

    /// 打开对话框，`seed` 有值时作为查询。
    pub(in crate::app) fn open_search_dialog_with(&mut self, seed: Option<String>) {
        self.open_search_dialog_core(seed, false);
    }

    fn open_search_dialog_core(&mut self, seed: Option<String>, keep_dir: bool) {
        if self.editor.workspace.is_none() {
            self.show_global_search(false, seed);
            return;
        }
        self.sync_search_history_fields();
        let active_doc = self.active_searchable_document().map(|d| d.id);
        let dir = if keep_dir {
            self.search_dialog.dir.clone()
        } else {
            (self.editor.active()).and_then(|doc| {
                doc.path
                    .as_deref()?
                    .parent()
                    .map(std::path::Path::to_path_buf)
            })
        };
        let d = &mut self.search_dialog;
        d.open = true;
        let moved = (d.scope == SearchScope::Directory && d.dir != dir)
            || (d.scope == SearchScope::File && d.file_doc != active_doc);
        d.dir = dir;
        d.file_doc = active_doc;
        if (d.scope == SearchScope::Directory && d.dir.is_none())
            || (d.scope == SearchScope::File && d.file_doc.is_none())
        {
            d.scope = SearchScope::Project;
        }
        let changed = moved
            | seed.is_some_and(|seed| {
                let changed = seed != d.query.text();
                if changed {
                    d.query.remember();
                    d.query.set_text(&seed);
                }
                changed
            });
        d.query.select_all();
        d.vim_normal = false;
        self.set_focus(Focus::SearchDialog);
        // 对话框刚打开就是可见的：流式期间被可见性守卫跳过的同步在这里补上（HIGH-1(b)），
        // 接下来的列表、选中与预览都按全量结果走。
        self.catch_up_search_results();
        self.list_results();
        let d = &self.search_dialog;
        if changed || d.engine.query().is_none() {
            self.search_dialog_changed(true);
        }
        // 重新滚动，让选中的一行在对话框的列表中可见。
        let selected = self.search_dialog.selected;
        self.search_dialog_select(selected);
        self.reset_blink();
        self.request_redraw();
    }

    /// 返回当前激活的、支持单文件全文搜索的文本文档（排除终端、差异、表格与非文本文档）。
    pub(crate) fn active_searchable_document(&self) -> Option<&winc_editor::Document> {
        if self.combined_active() || self.table_find_active() {
            return None;
        }
        self.editor
            .active()
            .filter(|d| !d.terminal && d.title.is_none() && d.edits_text() && d.diff.is_none())
    }

    /// 把当前文件查找条的查询和选项直接送到辅助栏的「搜索」标签，列出当前文件的全部匹配。
    ///
    /// 支持已保存文件、未保存修改和未命名文档，即使未打开工作区也能使用。
    pub(in crate::app) fn dock_find_in_current_file(&mut self) {
        let Some(doc) = self.active_searchable_document() else {
            return;
        };
        let doc_id = doc.id;
        let dir = doc
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(PathBuf::from);
        let query = self.bars.search.query.clone();
        if query.is_empty() {
            return;
        }
        let (case, word, regex) = (
            self.bars.search.case_sensitive,
            self.bars.search.whole_word,
            self.bars.search.regex,
        );
        self.close_search();
        self.list_results();
        let d = &mut self.search_dialog;
        d.query.remember();
        d.query.set_text(&query);
        (d.case_sensitive, d.whole_word, d.regex) = (case, word, regex);
        d.scope = SearchScope::File;
        d.file_doc = Some(doc_id);
        if dir.is_some() {
            d.dir = dir;
        }
        // 随后就停靠并关掉对话框，这里不算「Find All 自动关闭」。
        self.run_search_dialog(false);
        self.dock_search_results();
    }

    /// 对话框是否处于 Vim 的普通模式（见 [`SearchDialog::vim_normal`]）：Vim 模式关掉以后不算。
    pub(crate) fn search_dialog_normal(&self) -> bool {
        self.vim.is_some() && self.search_dialog.vim_normal
    }

    /// 对话框中按 `Esc`：关闭对话框。Vim 模式中先进入普通模式，在结果中移动（见
    /// [`SearchDialog::vim_normal`]），普通模式中再按一次才关闭。
    pub(in crate::app) fn search_dialog_escape(&mut self) {
        if self.vim.is_some() && !self.search_dialog_normal() {
            self.search_dialog.vim_normal = true;
            self.request_redraw();
        } else {
            self.close_search_dialog();
        }
    }

    /// 关闭对话框，焦点回到编辑区。
    pub(in crate::app) fn close_search_dialog(&mut self) {
        self.search_dialog.open = false;
        // 手动关掉（Esc、关闭按钮、从对话框跳转）之后，还在等的那次「Find All 自动关闭」作废，
        // 免得用户重新打开窗口又被它关上。
        self.search_dialog.auto_close = None;
        self.search_dialog.query.remember();
        let query = self.search_dialog.query.text().to_owned();
        self.record_search_history(&query);
        if matches!(self.focus, Focus::SearchDialog | Focus::SearchMask) {
            self.set_focus(Focus::Editor);
        }
        self.request_redraw();
    }

    /// 停止搜索（对话框标题行、停靠「搜索」标签统计行上的「停止」）：让后台搜索尽快结束，已经收到
    /// 的结果留着（见 [`ProjectSearch::stop`]）；防抖窗口里还没开始的搜索一并取消。
    pub(in crate::app) fn stop_search_dialog(&mut self) {
        self.search_dialog.due = None;
        // 用户主动停下的搜索不再触发「Find All 后自动关闭」。
        self.search_dialog.auto_close = None;
        self.search_dialog.engine.stop();
        self.request_redraw();
    }

    /// 查询或选项变化：`now` 为 `true` 时立即搜索，否则等待 [`SEARCH_DELAY`]。
    ///
    /// 立即重跑（打开对话框并带上查询、改选项、改范围、改过滤）都不是「Find All」，搜完不自动
    /// 关窗——用户还要接着改条件；打字触发的搜索到点执行时才算，见 [`Self::poll_search_dialog`]。
    pub(in crate::app) fn search_dialog_changed(&mut self, now: bool) {
        if now || self.search_dialog.query.text().is_empty() {
            self.run_search_dialog(false);
        } else {
            self.search_dialog.due = Some(Instant::now() + SEARCH_DELAY);
            // 还在等的那次「Find All 自动关闭」作废：新查询到点执行时重新记（免得输入到一半窗口
            // 就没了）。
            self.search_dialog.auto_close = None;
        }
        self.request_redraw();
    }

    /// 按对话框中的查询从头搜索所选范围；查询为空时清空结果。
    ///
    /// `find_all` 为 `true` 表示这次是用户的「Find All」（防抖到点执行的查询驱动搜索，对齐 N++
    /// 按下 Find All 按钮）：命中>0 时搜完自动关掉浮动对话框，0 命中保留，见
    /// [`Self::finish_auto_close`]。打开对话框带查询、改选项、改范围、改过滤的立即重跑都传
    /// `false`——那些是配置动作，搜完要留着对话框继续改。
    fn run_search_dialog(&mut self, find_all: bool) {
        self.list_results();
        // 「Find All」对齐 N++：命中>0 就自动关掉浮动对话框（0 命中保留），只在记录开关打开时
        // 生效。先记下这次的查询，搜完再按它核对，避免中途换了查询还照关。
        self.search_dialog.auto_close = (find_all
            && self.search_records_on()
            && self.search_dialog.open
            && !self.search_dialog.query.text().is_empty())
        .then(|| self.search_dialog.query.text().to_owned());
        // 记录开关关着时「所有打开的文档」这一段不存在：范围退回整个项目（红线）。
        if self.search_dialog.scope == SearchScope::OpenedDocs && !self.search_records_on() {
            self.search_dialog.scope = SearchScope::Project;
        }
        // 范围是整个项目或目录而没有打开的目录时，下面的 `root` 检查会原样返回：引擎既不重启也
        // 不清空，这次没有真正执行新查询，也就没有可冻结的记录（否则同一条会被冻两遍）。
        // 「所有打开的文档」不需要目录，只搜打开的文件，没有目录也能搜。
        if matches!(
            self.search_dialog.scope,
            SearchScope::Project | SearchScope::Directory
        ) && self.editor.root().is_none()
        {
            return;
        }
        // 冻结必须赶在 `engine.start` 之前：`begin()` 第一行就 `clear()`，旧结果那时已经没了。
        self.freeze_search_record();
        self.search_dialog.rows.reset();
        let scope = self.search_dialog.scope;
        if scope == SearchScope::File {
            let doc = self
                .search_dialog
                .file_doc
                .and_then(|id| self.editor.document(id))
                .or_else(|| self.active_searchable_document());
            let Some(doc) = doc else {
                self.search_dialog.due = None;
                self.search_dialog.rerun = false;
                self.search_dialog.engine.clear();
                self.sync_search_dialog(true);
                return;
            };
            let doc_id = doc.id;
            let mut files = Vec::new();
            let mut untitled = Vec::new();
            match &doc.path {
                Some(path) => {
                    let rope = doc.is_dirty().then(|| doc.text().rope().cloned()).flatten();
                    files.push((path.clone(), rope));
                }
                None => {
                    if let Some(text) = doc.text().rope() {
                        untitled.push(winc_editor::Untitled {
                            id: doc.id,
                            name: doc.name().into_owned(),
                            text: text.clone(),
                        });
                    }
                }
            }
            let root = self.editor.root().map(std::path::Path::to_path_buf);
            let proxy = self.link.proxy.clone();
            let d = &mut self.search_dialog;
            d.file_doc = Some(doc_id);
            d.due = None;
            d.rerun = false;
            let cleared = d.query.text().is_empty();
            if cleared || (files.is_empty() && untitled.is_empty()) {
                d.engine.clear();
            } else {
                let wake = move || {
                    if let Some(proxy) = &proxy {
                        let _ = proxy.send_event(UserEvent::Searched);
                    }
                };
                let mut query = d.query_of();
                // 单文件搜索不受文件掩码过滤，避免未命名文档或指定文件被误过滤。
                query.include.clear();
                d.engine
                    .start_in_open(root.as_deref(), &query, files, untitled, wake);
            }
            // 查询被清空也就是清掉了结果，记录列表连带清掉（见 `clear_search_records`）。
            if cleared {
                self.clear_search_records();
            }
            self.sync_search_dialog(true);
            return;
        }
        if scope == SearchScope::OpenedDocs {
            // 所有可搜索的打开文档（含未命名文档与未保存的修改）走 `start_in_open`：与侧栏「仅在
            // 已打开文件中搜索」同一条路径，结果同样进记录列表。
            let (files, untitled) = self.open_search_documents();
            let root = self.editor.root().map(std::path::Path::to_path_buf);
            let proxy = self.link.proxy.clone();
            let d = &mut self.search_dialog;
            d.due = None;
            d.rerun = false;
            let cleared = d.query.text().is_empty();
            if cleared || (files.is_empty() && untitled.is_empty()) {
                d.engine.clear();
            } else {
                let wake = move || {
                    if let Some(proxy) = &proxy {
                        let _ = proxy.send_event(UserEvent::Searched);
                    }
                };
                let query = d.query_of();
                d.engine
                    .start_in_open(root.as_deref(), &query, files, untitled, wake);
            }
            if cleared {
                self.clear_search_records();
            }
            self.sync_search_dialog(true);
            return;
        }
        let Some(mut root) = self.editor.root().map(std::path::Path::to_path_buf) else {
            return;
        };
        let mut extra = self.extra_folders();
        if scope == SearchScope::Directory
            && let Some(dir) = &self.search_dialog.dir
        {
            root = dir.clone();
            extra.clear();
        }
        let dirty = self.dirty_ropes();
        let proxy = self.link.proxy.clone();
        let d = &mut self.search_dialog;
        d.due = None;
        d.rerun = false;
        let cleared = d.query.text().is_empty();
        if cleared {
            d.engine.clear();
        } else {
            let wake = move || {
                if let Some(proxy) = &proxy {
                    let _ = proxy.send_event(UserEvent::Searched);
                }
            };
            let query = d.query_of();
            d.engine.set_extra_folders(extra);
            d.engine.start(&root, &query, dirty, wake);
        }
        // 查询被清空也就是清掉了结果，记录列表连带清掉（见 `clear_search_records`）。
        if cleared {
            self.clear_search_records();
        }
        self.sync_search_dialog(true);
    }

    /// 处理延迟的搜索和后台搜索的进展；返回下一次需要唤醒的时刻。
    pub(in crate::app) fn poll_search_dialog(&mut self, now: Instant) -> Option<Instant> {
        self.refresh_pinned_bookmarks();
        // 记录模式的开关在设置里改过时，可见行按新的状态重建。
        self.refresh_dock_rows();
        let d = &self.search_dialog;
        if d.rerun && d.pinned.is_none() && self.docked_search_shown() {
            // 现场恢复的重新搜索不是「Find All」，不自动关对话框。
            self.run_search_dialog(false);
        }
        let d = &mut self.search_dialog;
        if let Some(due) = d.due {
            if now < due {
                return Some(due);
            }
            // 防抖到点：用户提交了查询的这次搜索就是「Find All」（见 `run_search_dialog`）。
            self.run_search_dialog(true);
            return None;
        }
        let running = d.engine.is_running();
        d.engine.poll();
        let sync_due = self.poll_sync_search_dialog(now);
        self.finish_auto_close();
        // 列表显示在对话框里或辅助栏中时，推算看得到的各行的高亮状态。
        let list = match self.docked_parts() {
            Some(dock) if self.search_dialog.docked => Some(dock.list.list),
            _ => self
                .search_dialog
                .open
                .then(|| self.search_dialog_parts().list.list),
        };
        if let Some(list) = list {
            self.advance_row_states(list.h);
        }
        // 常规心跳照旧；节流窗口到点比心跳还早时按到点时刻精确唤醒（HIGH-1(a)：刷新延迟不超过
        // RECORD_SYNC_INTERVAL，而不是窗口加上一个 100ms 的轮询量子）。
        let mut wake = running.then_some(now + crate::app::GLOBAL_POLL);
        if let Some(due) = sync_due {
            wake = Some(wake.map_or(due, |wake| wake.min(due)));
        }
        wake
    }

    /// 「Find All」收尾（见 [`App::run_search_dialog`]）：防抖到点执行的「Find All」搜索结束后按
    /// `auto_close` 记下的查询核对，命中>0 就关掉浮动对话框让结果进停靠「搜索」标签，0 命中保留
    /// 对话框让用户改条件，对齐 N++ 的 `display(false)`。
    ///
    /// 还在搜索、防抖没到或结果还没换上时留着下一次唤醒再看；查询已经不是这次的了就作废。记录
    /// 开关关着时 `auto_close` 一直是 `None`，这里什么都不做。
    fn finish_auto_close(&mut self) {
        let Some(query) = self.search_dialog.auto_close.clone() else {
            return;
        };
        let close = {
            let d = &self.search_dialog;
            if d.engine.is_running() || d.due.is_some() || d.stale {
                // 还在搜索（或防抖没到）：留着下一次唤醒再看。
                return;
            }
            d.open && !d.hits.is_empty() && d.engine.query().is_some_and(|q| q.text == query)
        };
        self.search_dialog.auto_close = None;
        if !close {
            return;
        }
        // 结果必须看得见：已经停靠时只关掉对话框，还没停靠时连同结果一起放进「搜索」标签（对齐
        // N++ 的 Find All → 结果窗口 + 对话框隐藏）。
        if self.docked_search_shown() {
            self.close_search_dialog();
        } else {
            self.dock_search_results();
        }
    }

    /// 流式批次的同步入口（`poll_search_dialog` 专用）。记录开关关着时与原先逐字节相同——版本
    /// 变了就 sync+rebuild；打开时按 [`stream_sync_decision`] 合并（HIGH-1）：
    ///
    /// - **(a) ≥250ms 节流**：批次先不换上，到点再按最新结果一次同步（引擎版本照常递增，界面
    ///   按自己的节奏取快照）；到点的时刻作为返回值交回事件循环精确唤醒，刷新延迟不超过
    ///   [`RECORD_SYNC_INTERVAL`] 一个窗口；
    /// - **(b) 可见性守卫**：停靠「搜索」标签不可见且浮动对话框关着时整段跳过（连 `Place` 克隆
    ///   都不做），结果重新可见时由 [`App::catch_up_search_results`] 补一次全量同步。
    ///
    /// 两条守卫都只作用于「搜索还在跑」的批次：搜索结束（Done）必须立刻同步终态；用户交互走
    /// [`App::flush_search_sync`] 立即同步，不看节流。返回值是节流窗口的到点时刻（没有待换的
    /// 批次或不节流时为 `None`），[`App::poll_search_dialog`] 按它取最早唤醒。
    fn poll_sync_search_dialog(&mut self, now: Instant) -> Option<Instant> {
        if !self.search_records_on() {
            // 关着开关：平铺路径的 sync 节奏逐字节保持现状（红线）。
            self.sync_search_dialog(false);
            return None;
        }
        let visible = self.search_dialog.open || self.docked_search_shown();
        let pending = {
            let d = &self.search_dialog;
            d.version != Some(d.engine.version())
        };
        let running = self.search_dialog.engine.is_running();
        match stream_sync_decision(running, visible, pending, self.search_dialog.synced_at, now) {
            StreamSync::Sync => {
                self.sync_search_dialog(false);
                None
            }
            StreamSync::Hidden => {
                // 结果没人看得见：整段跳过，可见的第一帧补全量同步。
                self.search_dialog.sync_skipped_hidden = true;
                None
            }
            StreamSync::Wait(at) => Some(at),
            StreamSync::Idle => None,
        }
    }

    /// 结果列表（对话框里的平铺列表或停靠的记录列表）要显示了：把流式期间因「没人看见」跳过的
    /// 同步补上，第一帧就是全量终态（HIGH-1(b) 的收口）。没有待补的什么都不做——节流窗口里攒着
    /// 的批次仍按自己的节奏换，绘制不绕过它。
    pub(crate) fn catch_up_search_results(&mut self) {
        if !self.search_records_on() || !self.search_dialog.sync_skipped_hidden {
            return;
        }
        let pending = {
            let d = &self.search_dialog;
            d.version != Some(d.engine.version())
        };
        if !pending {
            // 跳过的那些没有留下待补（其间没有新批次）：标记一并清掉，别让它一直挂着。
            self.search_dialog.sync_skipped_hidden = false;
            return;
        }
        self.sync_search_dialog(false);
    }

    /// 用户交互（选中、折叠、滚动、键盘、删除、导出）之后把节流窗口里攒着的批次立即换上：不得
    /// 让用户对着过期的列表操作、或漏掉终态（HIGH-1(a)）。记录开关关着时没有节流，直接返回，
    /// 平铺路径的 sync 节奏保持原样（红线）。
    ///
    /// 换快照放在交互**之后**：这次交互作用在用户看到的那一行上，换完再按稳定键把选中找回来
    /// （见 [`App::rebuild_dock_rows_active`] 末尾的 [`App::set_dock_cursor`]）。结果没人看得见
    /// 时与流式守卫一样跳过，可见时再补（HIGH-1(b)）。
    pub(crate) fn flush_search_sync(&mut self) {
        if !self.search_records_on() || self.search_dialog.pinned.is_some() {
            return;
        }
        let pending = {
            let d = &self.search_dialog;
            d.version != Some(d.engine.version())
        };
        if !pending {
            return;
        }
        if !(self.search_dialog.open || self.docked_search_shown()) {
            self.search_dialog.sync_skipped_hidden = true;
            return;
        }
        self.sync_search_dialog(false);
    }

    /// 结果变化后重新生成列表；`reset` 为 `true` 时回到第一条。
    fn sync_search_dialog(&mut self, reset: bool) {
        if self.search_dialog.pinned.is_some() {
            // 列出的是放进面板的条目，记录列表此时是空的。
            return self.refresh_dock_rows();
        }
        let d = &mut self.search_dialog;
        let version = d.engine.version();
        if d.version == Some(version) && !reset {
            return;
        }
        d.version = Some(version);
        // 这一版换上了：记下时刻（节流的基准），可见性守卫攒下的待补也一并清掉。
        d.synced_at = Some(Instant::now());
        d.sync_skipped_hidden = false;
        // 新的搜索还没有结果时留着上一次的结果，避免列表先变空再出现。
        let waiting = d.engine.is_running() && d.engine.results.is_empty();
        if waiting && !d.hits.is_empty() {
            d.stale = true;
            d.reset_pending |= reset;
            return self.request_redraw();
        }
        let reset = reset || std::mem::take(&mut d.reset_pending);
        d.stale = false;
        // 新结果换上了，`frozen[0]` 不再是活动记录这批结果的快照，可见行重新摊平活动记录。
        d.frozen_active = false;
        // 这批结果对应的查询：上面 waiting 分支（stale 窗口）提前返回时不会走到这里，留下的是
        // 上一批的查询，记录标题按它取（见 `record_head`）。
        d.listed_query = d.engine.query().cloned();
        // 复用上一批条目的缓冲与它内部字符串的容量（`clone_from` 沿用已有分配、`marks` 的小
        // 向量原地改写）：每批不再整表重分配，也不再为每处匹配新分配高亮向量——原先 2 万命中
        // 约 6 万次堆分配是 sync 的大头。条目仍是 owned 的 `Place`（没有改成对引擎结果的索引
        // 引用，见 deviations 的 HIGH-1(c) 说明），内容与原先逐条克隆完全一致。
        let mut items =
            (d.places.as_mut()).map_or_else(Vec::new, |places| std::mem::take(&mut places.items));
        let mut at = 0;
        d.lens.clear();
        for file in d.engine.results.iter() {
            for m in &file.matches {
                let start = m.preview[..m.highlight.start].chars().count();
                let len = m.preview[m.highlight.clone()].chars().count();
                let mark = start..start + len;
                if let Some(slot) = items.get_mut(at) {
                    slot.path.clone_from(&file.path);
                    slot.relative.clone_from(&file.relative);
                    slot.line = m.line;
                    slot.col = Some(m.cols.start);
                    slot.protocol_range = None;
                    slot.preview.clone_from(&m.preview);
                    slot.marks.clear();
                    slot.marks.push(mark);
                } else {
                    items.push(Place {
                        path: file.path.clone(),
                        relative: file.relative.clone(),
                        line: m.line,
                        col: Some(m.cols.start),
                        protocol_range: None,
                        preview: m.preview.clone(),
                        marks: std::iter::once(mark).collect(),
                    });
                }
                d.lens.push(m.cols.len());
                at += 1;
            }
        }
        items.truncate(at);
        d.hits.clear();
        d.hits.extend(0..items.len());
        let mut places = Places::search(d.query.text().to_owned(), items);
        // 流式期间沿用上一次量到的最宽标签宽度（MED-5）：条目每批都换，逐批重测每批固定多花
        // 约 3.5ms；搜索结束（引擎不再运行）的最后一次同步不沿用，按终态条目现量，静止后的
        // 宽度与原先完全一致。
        if d.engine.is_running()
            && let Some(prev) = d.places.as_ref()
        {
            places.carry_widest_from(prev);
        }
        d.places = Some(places);
        if reset {
            d.selected = 0;
            d.scroll = 0.0;
            // 换了查询：记录列表回到最上面，选中与预览一并复位（冻结的记录不动）。
            d.record_selected = None;
            d.frozen_preview = None;
            d.dock_cursor = 0;
        } else {
            d.selected = d.selected.min(d.hits.len().saturating_sub(1));
        }
        // 版本变了，可见行按新的结果重建（并按稳定键找回选中的匹配）：流式批次只重摊活动记录
        // 段，冻结段沿用缓存（HIGH-1(d)）。
        self.rebuild_dock_rows_active();
        self.request_redraw();
    }

    /// 打开选中的一处并选中匹配的文字；在对话框中时关闭对话框，在辅助栏中时结果留着。新的搜索
    /// 还没有结果时不打开。
    pub(in crate::app) fn search_dialog_accept(&mut self) {
        let d = &self.search_dialog;
        // 列出的还是上一次的结果，不打开。
        if d.stale {
            return;
        }
        let Some(place) = d.places.as_ref().and_then(|p| p.items.get(d.selected)) else {
            return;
        };
        let (path, line, col) = (place.path.clone(), place.line, place.col.unwrap_or(0));
        let len = d.lens.get(d.selected).copied().unwrap_or(0);
        if let Some(pinned) = d.pinned_bookmarks {
            return self.open_bookmark(pinned.first, &path, line);
        }
        self.open_search_place(&path, line, col, len);
    }

    /// 打开 `path` 中第 `line` 行第 `col` 个字符处、长 `len` 个字符的匹配：在对话框里时先关掉
    /// 对话框，在辅助栏中时结果留着。冻结记录的匹配也走这里（它的 Place 不在 `places` 里）。
    pub(in crate::app) fn open_search_place(
        &mut self,
        path: &Path,
        line: usize,
        col: usize,
        len: usize,
    ) {
        if self.search_dialog.open {
            self.close_search_dialog();
        }
        if let Some(id) = winc_editor::untitled_id(path) {
            if let Some(index) = self.editor.index_of(id) {
                self.activate_tab(index);
                self.jump_to(line, col, len);
            }
            return;
        }
        self.open_path_then(path, move |app| app.jump_to(line, col, len));
    }

    /// 焦点在辅助栏的「搜索」标签里：结果列表，或对话框关着时的查询。
    pub(in crate::app) fn focus_in_docked_search(&self) -> bool {
        match self.focus {
            Focus::SearchDock => true,
            Focus::SearchDialog | Focus::SearchMask => !self.search_dialog.open,
            _ => false,
        }
    }

    /// 辅助栏中的查询框有焦点（对话框关着，焦点在查询中）。
    pub(crate) fn docked_query_focused(&self) -> bool {
        self.focus == Focus::SearchDialog && !self.search_dialog.open && self.docked_search_shown()
    }

    /// 选中第 `index` 条并滚动到可见；超出范围时停在两端。
    pub(in crate::app) fn search_dialog_select(&mut self, index: usize) {
        let count = self.search_dialog.hits.len();
        if count == 0 {
            return;
        }
        let index = index.min(count - 1);
        // 记录列表里看得见的是三层行：把光标对齐到活动记录中的同一处匹配，滚动也按行算。
        if self.search_records_list() {
            let d = &mut self.search_dialog;
            d.selected = index;
            // 平铺选中与冻结记录的预览互斥：这里对齐的是活动记录里的条目，先放下冻结的预览，
            // 再按行对齐光标（目标行折叠着找不到时也不留着它）。
            d.frozen_preview = None;
            let row = (d.dock_rows.iter())
                .position(|&row| matches!(row, DockRow::Match(0, _, m) if m == index));
            if let Some(row) = row {
                self.set_dock_cursor(row);
                self.scroll_dock_row_into_view(row);
            }
            return self.request_redraw();
        }
        let list = self.shown_list();
        let records = self.search_records_on();
        let d = &mut self.search_dialog;
        d.selected = index;
        // 平铺选中与冻结记录的预览互斥：关着开关时这里选中的一定是 `places` 里的条目，放下冻结
        // 的预览；记录开关开着时冻结预览在对话框打开期间不被读取，留着（关掉对话框后光标行与
        // 预览仍指同一处，见 `frozen_preview`）。
        if !records {
            d.frozen_preview = None;
        }
        let top = index as f32 * PICKER_ROW;
        if top < d.scroll {
            d.scroll = top;
        } else if top + PICKER_ROW > d.scroll + list.list.h {
            d.scroll = top + PICKER_ROW - list.list.h;
        }
        self.request_redraw();
    }

    /// 结果列表一页的行数。
    pub(in crate::app) fn search_dialog_page(&self) -> usize {
        let list = self.shown_list().list;
        ((list.h / PICKER_ROW).floor() as usize)
            .saturating_sub(1)
            .max(1)
    }

    /// 滚动结果列表 `dy`（逻辑像素，向下为正）。
    pub(in crate::app) fn scroll_search_dialog(&mut self, dy: f32) {
        // 滚动前先把节流窗口里攒着的批次换上（HIGH-1(a)），行数与滚动上限才是最新的。
        self.flush_search_sync();
        self.refresh_dock_rows();
        let records = self.search_records_list();
        let list = self.shown_list().list;
        let d = &mut self.search_dialog;
        let rows = if records {
            d.dock_rows.len()
        } else {
            d.hits.len()
        };
        let max = (rows as f32 * PICKER_ROW - list.h).max(0.0);
        d.scroll = (d.scroll + dy).clamp(0.0, max);
        self.request_redraw();
    }

    /// 横向滚动预览区的代码 `dx`（逻辑像素，向右滚动为负），范围按上一帧绘制的预览计算，见
    /// [`Hits::search_preview`](crate::app::hits::Hits::search_preview)；返回预览是否可以
    /// 横向滚动。
    pub(in crate::app) fn scroll_search_preview(&mut self, dx: f32) -> bool {
        let Some(preview) = self.hits.search_preview.filter(|p| p.max > 0.0) else {
            return false;
        };
        self.search_dialog.preview_x = Some((preview.scroll - dx).clamp(0.0, preview.max));
        self.request_redraw();
        true
    }

    /// 拖动预览区底部的水平滚动条：按鼠标横坐标 `x` 与按下时在滑块上的偏移 `grab` 更新横向滚动位置。
    pub(in crate::app) fn drag_search_preview_scrollbar(&mut self, x: f32, grab: f32) {
        let Some(preview) = self.hits.search_preview.filter(|p| p.max > 0.0) else {
            return;
        };
        let track = preview.area;
        let Some(thumb) =
            winc_layout::hscrollbar_thumb(track, preview.scroll, track.w + preview.max)
        else {
            return;
        };
        let to = winc_layout::scroll_for_thumb(track.x, track.w, thumb.w, x, grab, preview.max);
        self.search_dialog.preview_x = Some(to.clamp(0.0, preview.max));
        self.request_redraw();
    }

    /// 切换搜索选项（区分大小写、全字匹配、正则）。
    pub(in crate::app) fn toggle_search_dialog_option(&mut self, button: PanelButton) {
        let d = &mut self.search_dialog;
        match button {
            PanelButton::Case => d.case_sensitive ^= true,
            PanelButton::Word => d.whole_word ^= true,
            PanelButton::Regex => d.regex ^= true,
            _ => return,
        }
        self.search_dialog_changed(true);
    }

    /// 返回对话框的位置：拖动或改过大小后用记下的位置，否则在窗口中居中；都限制在窗口内。
    pub(crate) fn search_dialog_rect(&self) -> Rect {
        let window = self.layout.window;
        let rect = self.search_dialog.frame.unwrap_or_else(|| {
            let (w, h) = DEFAULT_SIZE;
            let (w, h) = (w.min(window.w - 48.0), h.min(window.h - 96.0));
            let x = window.x + (window.w - w) / 2.0;
            let y = (self.layout.editor.y + 24.0).min(window.bottom() - h - 24.0);
            Rect::new(x, y, w, h)
        });
        clamp_dialog(rect, window)
    }

    /// 返回对话框各部件的位置。
    ///
    /// 左右两边对齐在 [`SIDE`]：输入框的边框、列表和预览中选中一行的底色、标题的左边和关闭按钮
    /// 里叉的右边；输入的文字、列表和预览的图标在它往里的同一列（[`TEXT_X`]）。顶边到标题行、
    /// 标题行到输入框、输入框到列表都隔 [`INSET`]。
    pub(crate) fn search_dialog_parts(&self) -> DialogParts {
        use crate::app::PICKER_PAD;
        use winc_theme::{BUTTON, BUTTON_GAP, DIALOG_GAP};
        let card = self.search_dialog_rect();
        let row = |y: f32, h: f32| Rect::new(card.x, y, card.w, h);
        // 列表、预览按快速打开面板的行排：行的底色从行内缩进 6，这里让行本身缩进 `SIDE - 6`。
        let lane = |y: f32, h: f32| {
            let inset = SIDE - ROW_INSET;
            Rect::new(card.x + inset, y, (card.w - 2.0 * inset).max(0.0), h)
        };
        let (x, w) = (card.x + SIDE, (card.w - 2.0 * SIDE).max(0.0));

        // 标题行（按住可以拖动）从卡片顶边算起，标题和按钮在离顶边 `INSET` 的一条里；右端从右
        // 往左：关闭、「在底部显示」、范围。
        let header = row(card.y, INSET + BUTTON);
        let bar = row(card.y + INSET, BUTTON);
        let button = |right: f32| Rect::new(right - BUTTON, bar.y, BUTTON, BUTTON);
        // 叉的右边对齐在 `SIDE`，按钮的悬停底色伸进边距；右端从右往左：关闭、「在底部显示」、
        // 「在编辑器中打开结果」、「复制全部匹配行」、范围。
        let close = button(card.right() - SIDE + (BUTTON - CLOSE_MARK) / 2.0);
        let dock = button(close.x - BUTTON_GAP);
        let open_in_editor = button(dock.x - BUTTON_GAP);
        let copy_all = button(open_in_editor.x - BUTTON_GAP);
        // 记录开关关着时没有「所有打开的文档」这一段，底槽跟着变窄（见 `SearchScope::segments`）。
        let segments = SearchScope::segments(self.search_records_on()) as f32;
        let track_w = SEGMENT_W * segments + 4.0;
        let track = Rect::new(
            copy_all.x - 8.0 - track_w,
            bar.y + (bar.h - FIELD_H) / 2.0,
            track_w,
            FIELD_H,
        );
        let segment = |i: f32| {
            let x = track.x + 2.0 + i * SEGMENT_W;
            Rect::new(x, track.y + 2.0, SEGMENT_W, track.h - 4.0)
        };
        // 收起来的那一段是空矩形：`contains` 恒为假，命中测试和绘制都跳过它。
        let scopes = [
            segment(0.0),
            segment(1.0),
            segment(2.0),
            if segments > 3.0 {
                segment(3.0)
            } else {
                Rect::default()
            },
        ];
        // 「停止」按钮夹在统计文字和范围之间；只有记录开关打开时才占位（红线：关开关时统计文字
        // 仍一直排到范围控件），占了位之后位置一直留着：搜索开始、结束时整行不跳动。
        let stop = if self.search_records_on() {
            button(track.x - BUTTON_GAP)
        } else {
            Rect::default()
        };

        // 查询框内靠右依次是三个开关和「过滤」，都是正方形。
        let query_row = Rect::new(x, bar.bottom() + DIALOG_GAP, w, FIELD_H);
        let side = FIELD_H - 6.0;
        let square = |right: f32| Rect::new(right - side, query_row.y + 3.0, side, side);
        let mask_toggle = square(query_row.right() - 3.0);
        let regex = square(mask_toggle.x - BUTTON_GAP);
        let word = square(regex.x - BUTTON_GAP);
        let case = square(word.x - BUTTON_GAP);
        let text_x = card.x + TEXT_X;
        let query = Rect::new(
            text_x,
            query_row.y,
            (case.x - 8.0 - text_x).max(0.0),
            FIELD_H,
        );
        let mask_h = if self.search_dialog.mask_on {
            FIELD_H
        } else {
            0.0
        };
        let mask = Rect::new(x, query_row.bottom() + DIALOG_GAP, w, mask_h);
        let fields = if mask_h > 0.0 { mask } else { query_row };

        // 输入框下面隔一条分隔线是各处匹配，再下面是预览，一直到卡片底边：预览同编辑区一样，
        // 放不下的最后一行露出一部分，底下不留成段的空白。
        let top = fields.bottom() + INSET;
        let bottom = card.bottom() - RADIUS_CARD / 2.0;
        // 列表和预览平分剩下的高度；列表放整数行，不露出半行，零头归预览。
        let rows = (((bottom - top) / 2.0 - 2.0 * PICKER_PAD) / PICKER_ROW)
            .floor()
            .max(1.0);
        let list_h = rows * PICKER_ROW + 2.0 * PICKER_PAD;
        let list = PickerParts {
            bar: lane(top, 0.0),
            actions: lane(top, 0.0),
            list: lane(top + PICKER_PAD, (list_h - 2.0 * PICKER_PAD).max(0.0)),
            footer: lane(top + list_h, 0.0),
        };
        let preview_head = lane(top + list_h, PREVIEW_HEAD);
        let preview = lane(
            preview_head.bottom(),
            (bottom - preview_head.bottom()).max(0.0),
        );
        DialogParts {
            card,
            header,
            bar,
            close,
            dock,
            open_in_editor,
            copy_all,
            track,
            scopes,
            stop,
            query_row,
            query,
            options: [case, word, regex],
            mask_toggle,
            mask,
            list,
            preview_head,
            preview,
        }
    }

    /// 对话框和辅助栏中较大的预览区放得下的行数。
    pub(crate) fn search_dialog_preview_lines(&self) -> usize {
        let dialog = self
            .search_dialog
            .open
            .then(|| self.search_dialog_parts().preview.h);
        let dock = self.docked_parts().map(|dock| dock.preview.h);
        let h = dialog.into_iter().chain(dock).fold(0.0, f32::max) - 2.0 * PREVIEW_PAD;
        // 最后一行可能只露出一部分，也要取来（见 `draw_context`）。
        (h / self.fonts.line_height).ceil().max(1.0) as usize
    }

    /// 返回 (`x`, `y`) 处的部位；不在对话框上时返回 `None`。
    pub(crate) fn search_dialog_part_at(&self, x: f32, y: f32) -> Option<DialogPart> {
        if !self.search_dialog.open {
            return None;
        }
        let parts = self.search_dialog_parts();
        let card = parts.card;
        let grow = Rect::new(
            card.x - EDGE,
            card.y - EDGE,
            card.w + 2.0 * EDGE,
            card.h + 2.0 * EDGE,
        );
        if !grow.contains(x, y) {
            return None;
        }
        let side = |at: f32, low: f32, high: f32| {
            if at < low + EDGE {
                -1
            } else if at > high - EDGE {
                1
            } else {
                0
            }
        };
        let edge = (
            side(x, card.x, card.right()),
            side(y, card.y, card.bottom()),
        );
        if edge != (0, 0) {
            return Some(DialogPart::Edge(edge.0, edge.1));
        }
        if parts.close.contains(x, y) {
            return Some(DialogPart::Close);
        }
        // 「停止」只在记录开关打开、且搜索进行中时才点得到（红线：关开关时这块留白仍是可拖动的
        // 标题行）。
        if self.search_records_on() && self.search_dialog.searching() && parts.stop.contains(x, y) {
            return Some(DialogPart::StopSearch);
        }
        if let Some(i) = parts.options.iter().position(|r| r.contains(x, y)) {
            return Some(DialogPart::Option(i));
        }
        if parts.mask_toggle.contains(x, y) {
            return Some(DialogPart::MaskToggle);
        }
        if parts.dock.contains(x, y) {
            return Some(DialogPart::Dock);
        }
        if parts.open_in_editor.contains(x, y) {
            return Some(DialogPart::OpenInEditor);
        }
        if parts.copy_all.contains(x, y) {
            return Some(DialogPart::CopyAll);
        }
        if parts.query_row.contains(x, y) {
            return Some(DialogPart::Query);
        }
        if parts.mask.contains(x, y) {
            return Some(DialogPart::Mask);
        }
        if let Some(i) = parts.scopes.iter().position(|r| r.contains(x, y)) {
            return Some(DialogPart::Scope(i));
        }
        if parts.header.contains(x, y) {
            return Some(DialogPart::Title);
        }
        let row = parts.list.row_at(y, self.search_dialog.scroll);
        if let Some(i) = row.filter(|&i| i < self.search_dialog.hits.len()) {
            return Some(DialogPart::Row(i));
        }
        Some(DialogPart::Body)
    }

    /// 显示或隐藏文件掩码：显示时焦点移进掩码框，隐藏后不再按掩码过滤。
    pub(in crate::app) fn toggle_search_mask(&mut self) {
        let d = &mut self.search_dialog;
        d.mask_on ^= true;
        let filtered = !d.mask.text().is_empty();
        let focus = if d.mask_on {
            Focus::SearchMask
        } else {
            Focus::SearchDialog
        };
        self.set_focus(focus);
        self.reset_blink();
        if filtered {
            self.search_dialog_changed(true);
        }
        self.request_redraw();
    }

    /// 处理在部位 `part` 上按下鼠标左键。
    pub(in crate::app) fn press_search_dialog(&mut self, part: DialogPart, x: f32, y: f32) {
        let rect = self.search_dialog_rect();
        match part {
            DialogPart::Dock => return self.dock_search_results(),
            DialogPart::StopSearch => return self.stop_search_dialog(),
            DialogPart::CopyAll => return self.copy_all_docked_results(),
            DialogPart::OpenInEditor => {
                if self.docked_has_results() {
                    self.close_search_dialog();
                    self.open_docked_results_in_editor();
                }
                return;
            }
            DialogPart::Close => return self.close_search_dialog(),
            DialogPart::Title => {
                self.pointer.drag = Drag::SearchDialog {
                    grab: (x - rect.x, y - rect.y),
                };
            }
            DialogPart::Edge(h, v) => {
                self.pointer.drag = Drag::SearchDialogEdge {
                    edge: (h, v),
                    from: (x, y),
                    rect,
                };
            }
            DialogPart::Option(i) => {
                let buttons = [PanelButton::Case, PanelButton::Word, PanelButton::Regex];
                self.toggle_search_dialog_option(buttons[i]);
            }
            DialogPart::Row(i) => {
                let double = self.click_count(x, y) == 2;
                self.search_dialog_select(i);
                if double {
                    self.set_focus(Focus::SearchDialog);
                    return self.search_dialog_accept();
                }
            }
            DialogPart::Query => {
                self.search_dialog.vim_normal = false;
                self.set_focus(Focus::SearchDialog);
                self.click_field(x, y);
            }
            DialogPart::Mask => {
                self.search_dialog.vim_normal = false;
                self.set_focus(Focus::SearchMask);
                self.click_field(x, y);
                return self.request_redraw();
            }
            DialogPart::MaskToggle => return self.toggle_search_mask(),
            DialogPart::Scope(i) => {
                let d = &mut self.search_dialog;
                // 第四段只有记录开关打开时才画得出来（空矩形点不到），这里照收不误。
                let scope = match i {
                    0 => SearchScope::Project,
                    1 if d.dir.is_some() => SearchScope::Directory,
                    2 if d.file_doc.is_some() => SearchScope::File,
                    3 => SearchScope::OpenedDocs,
                    _ => d.scope,
                };
                if d.scope != scope {
                    d.scope = scope;
                    self.search_dialog_changed(true);
                }
            }
            DialogPart::Body => {}
        }
        // 焦点已在查询或文件掩码中时留在原处。
        if !matches!(self.focus, Focus::SearchDialog | Focus::SearchMask) {
            self.set_focus(Focus::SearchDialog);
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 拖动标题行：左上角移到 (`x`, `y`) 减去按下处 `grab`。
    pub(in crate::app) fn move_search_dialog(&mut self, x: f32, y: f32, grab: (f32, f32)) {
        let rect = self.search_dialog_rect();
        let moved = Rect::new(x - grab.0, y - grab.1, rect.w, rect.h);
        self.search_dialog.frame = Some(clamp_dialog(moved, self.layout.window));
        self.request_redraw();
    }

    /// 拖动边缘改变大小：`edge` 是拖动的边，`start` 是按下时的位置和对话框。
    pub(in crate::app) fn resize_search_dialog(
        &mut self,
        (x, y): (f32, f32),
        edge: (i8, i8),
        (from, rect): ((f32, f32), Rect),
    ) {
        let (dx, dy) = (x - from.0, y - from.1);
        let (mut left, mut top, mut right, mut bottom) =
            (rect.x, rect.y, rect.right(), rect.bottom());
        match edge.0 {
            -1 => left = (left + dx).min(right - MIN_SIZE.0),
            1 => right = (right + dx).max(left + MIN_SIZE.0),
            _ => {}
        }
        match edge.1 {
            -1 => top = (top + dy).min(bottom - MIN_SIZE.1),
            1 => bottom = (bottom + dy).max(top + MIN_SIZE.1),
            _ => {}
        }
        let resized = Rect::new(left, top, right - left, bottom - top);
        self.search_dialog.frame = Some(clamp_dialog(resized, self.layout.window));
        self.request_redraw();
    }

    /// 返回预览的行号、原文与着色范围。
    pub(crate) fn search_dialog_context(&mut self) -> Option<SearchContext> {
        // 记录列表显示着、且选中的是冻结记录里的一处匹配时用它的 Place；其余（对话框里、记录
        // 关着、选中的是活动记录）都用平铺列表里选中的那条。
        let records = self.search_records_list();
        let d = &self.search_dialog;
        let key = match &d.frozen_preview {
            Some((place, _)) if records => (place.path.clone(), place.line),
            _ => {
                let place = d.places.as_ref()?.items.get(d.selected)?;
                (place.path.clone(), place.line)
            }
        };
        // 路径为空的书签属于排在最前的未命名文档。
        let untitled = (d.pinned_bookmarks)
            .filter(|_| key.0.as_os_str().is_empty())
            .map(|pinned| pinned.first);
        let count = self.search_dialog_preview_lines();
        let open = match untitled {
            Some(first) => Some(first.and_then(|id| self.editor.document_mut(id))?),
            None => match winc_editor::untitled_id(&key.0) {
                Some(id) => self.editor.document_mut(id),
                None => {
                    (self.editor.documents.iter_mut()).find(|doc| doc.path.as_ref() == Some(&key.0))
                }
            },
        };
        let document = open.as_ref().map(|doc| {
            (
                doc.id,
                doc.revision,
                doc.highlighter.language().id,
                doc.highlighter.syntax_revision(),
            )
        });
        if let Some(c) = self.search_dialog.context.as_mut().filter(|c| {
            c.at == key
                && c.taken >= count
                && c.document == document
                && (c.settled || c.pending.is_some())
        }) {
            if let Some(job) = &c.pending {
                match job.try_recv() {
                    Ok((lines, tokens, settled)) => {
                        c.lines = lines;
                        c.tokens = tokens;
                        c.pending = None;
                        c.settled = settled;
                        self.caches.highlight_pending |= !settled;
                    }
                    Err(mpsc::TryRecvError::Empty) => return None,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        c.pending = None;
                        c.settled = true;
                    }
                }
            }
            return (!c.lines.is_empty())
                .then(|| (c.at.1, c.first, c.lines.clone(), c.tokens.clone()));
        }
        if self
            .search_dialog
            .context
            .as_ref()
            .is_none_or(|c| c.at != key)
        {
            self.search_dialog.preview_x = None;
        }
        let first = key.1.saturating_sub(count / 2);
        let mut pending = None;
        let empty = || (Vec::new(), Vec::new(), true);
        let (lines, tokens, settled) = match open {
            Some(doc) => context_lines(doc, first, count),
            None if winc_backend::is_remote(&key.0)
                || winc_backend::fs::metadata(&key.0).is_ok_and(|m| m.len > 512 << 10) =>
            {
                let (send, receive) = mpsc::channel();
                pending = Some(receive);
                let path = key.0.clone();
                let proxy = self.link.proxy.clone();
                winc_editor::background::spawn(move || {
                    let contents = winc_editor::Document::read_search_preview(&path)
                        .map_or_else(|_| empty(), |mut doc| context_lines(&mut doc, first, count));
                    if send.send(contents).is_ok()
                        && let Some(proxy) = proxy
                    {
                        let _ = proxy.send_event(UserEvent::Searched);
                    }
                });
                empty()
            }
            None => winc_editor::Document::read_search_preview(&key.0)
                .map_or_else(|_| empty(), |mut doc| context_lines(&mut doc, first, count)),
        };
        let line = key.1;
        self.search_dialog.context = Some(Context {
            at: key,
            taken: count,
            first,
            lines: lines.clone(),
            tokens: tokens.clone(),
            document,
            settled,
            pending,
        });
        self.caches.highlight_pending |= !settled;
        (!lines.is_empty()).then_some((line, first, lines, tokens))
    }
}

/// 从文档中读取预览所需的文字与着色范围。
fn context_lines(doc: &mut winc_editor::Document, first: usize, count: usize) -> ContextLines {
    let total = doc.text().line_count();
    let last_is_empty = doc.text().line_prefix(total - 1, 1).slice().len_chars() == 0;
    let end = (first + count).min(total - usize::from(last_is_empty));
    let settled = first >= end || doc.prepare_highlight(end - 1);
    let (lines, tokens) = (first..end)
        .map(|line| {
            let source = doc
                .text()
                .line_prefix(line, winc_core::text::MAX_LINE_BYTES);
            let source = source.slice().to_string();
            let mut tokens = Vec::new();
            doc.highlight_tokens(line, &mut tokens);
            (source, tokens)
        })
        .unzip();
    (lines, tokens, settled)
}

/// 把对话框限制在窗口 `window` 之内，并保证不小于最小大小（窗口放得下时）。
fn clamp_dialog(rect: Rect, window: Rect) -> Rect {
    let w = rect.w.max(MIN_SIZE.0).min(window.w - 16.0).max(0.0);
    let h = rect.h.max(MIN_SIZE.1).min(window.h - 16.0).max(0.0);
    let x = rect.x.clamp(
        window.x + 8.0,
        (window.right() - 8.0 - w).max(window.x + 8.0),
    );
    let y = rect.y.clamp(
        window.y + 8.0,
        (window.bottom() - 8.0 - h).max(window.y + 8.0),
    );
    Rect::new(x.round(), y.round(), w.round(), h.round())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Duration;

    /// 建一个开着记录模式与对话框的界面：结果直接注入引擎，不牵动打开对话框的现场逻辑（没有
    /// 打开目录时 `open_search_dialog` 会转去侧栏面板）。
    fn records_dialog() -> App {
        let mut app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );
        app.config.search_records = Some(true);
        app.search_dialog.open = true;
        app
    }

    /// 一份注入引擎的结果：一处匹配。
    fn sample_results() -> Vec<FileResult> {
        vec![FileResult {
            path: PathBuf::from("/tmp/sample.txt"),
            relative: "sample.txt".to_owned(),
            matches: vec![LineMatch {
                line: 3,
                cols: 0..6,
                preview: "needle in a haystack".to_owned(),
                highlight: 0..6,
            }],
            lossy: false,
        }]
    }

    /// 流式批次的同步决定（HIGH-1）：终态与可见性守卫、250ms 节流窗口、精确唤醒时刻。
    #[test]
    fn stream_sync_decision_gates_streaming_batches_on_visibility_and_the_window() {
        let now = Instant::now();
        // 终态：立刻同步，哪怕没人看见（测试与「搜完就看」都靠它）。
        assert_eq!(
            stream_sync_decision(false, false, false, None, now),
            StreamSync::Sync
        );
        // 搜索中、没人看见：整段跳过并记待补（连节流都不看）。
        assert_eq!(
            stream_sync_decision(true, false, false, Some(now), now),
            StreamSync::Hidden
        );
        // 有人看、有批次、窗口没到：返回到点的精确唤醒时刻（刷新延迟钉在 250ms 内，而不是
        // 「窗口 + 下一个 100ms 心跳」的 ~300ms）。
        let at = now - Duration::from_millis(100);
        assert_eq!(
            stream_sync_decision(true, true, true, Some(at), now),
            StreamSync::Wait(at + RECORD_SYNC_INTERVAL)
        );
        // 窗口到了：立刻同步。
        let at = now - RECORD_SYNC_INTERVAL;
        assert_eq!(
            stream_sync_decision(true, true, true, Some(at), now),
            StreamSync::Sync
        );
        // 第一批还没同步过：立刻同步。
        assert_eq!(
            stream_sync_decision(true, true, true, None, now),
            StreamSync::Sync
        );
        // 没有待换的批次：什么都不做（不空转、不刷新节流基准）。
        assert_eq!(
            stream_sync_decision(true, true, false, Some(now), now),
            StreamSync::Idle
        );
    }

    /// 交互入口的 flush（HIGH-1(a)）：节流窗口里攒着的批次立即换上；关着记录开关时平铺路径
    /// 逐字节不动（红线）。
    #[test]
    fn flush_search_sync_swaps_in_pending_results_immediately() {
        let mut app = records_dialog();
        app.search_dialog.engine.results = sample_results();
        // 界面上还是旧的（有一批没换上）。
        app.search_dialog.version = None;
        app.search_dialog.hits.clear();
        assert!(app.search_dialog.hits.is_empty());

        app.flush_search_sync();
        assert!(
            !app.search_dialog.hits.is_empty(),
            "flush 立即把攒着的批次换上"
        );
        assert_eq!(
            app.search_dialog.version,
            Some(app.search_dialog.engine.version()),
            "换上后版本对齐"
        );

        // 关掉记录开关（红线）：flush 直接返回，平铺路径的同步节奏零改动。
        app.config.search_records = Some(false);
        app.search_dialog.version = None;
        app.search_dialog.hits.clear();
        app.flush_search_sync();
        assert!(
            app.search_dialog.hits.is_empty(),
            "关着开关时平铺路径零改动"
        );
        assert!(
            app.search_dialog.version.is_none(),
            "关着开关时 flush 不做同步"
        );
    }

    /// 可见性收口（HIGH-1(b)）：流式期间因「没人看见」跳过的同步，结果重新可见时补上，第一帧
    /// 就是全量；没待补时是空操作，关着记录开关时什么都不做。
    #[test]
    fn catch_up_search_results_fills_in_after_being_hidden() {
        let mut app = records_dialog();
        app.search_dialog.engine.results = sample_results();
        app.search_dialog.version = None;
        app.search_dialog.sync_skipped_hidden = true;
        app.search_dialog.hits.clear();

        app.catch_up_search_results();
        assert!(!app.search_dialog.sync_skipped_hidden, "补完清掉待补标记");
        assert!(
            !app.search_dialog.hits.is_empty(),
            "可见的第一帧就是全量结果"
        );

        // 没有待补时是空操作（节流窗口里攒着的批次仍按自己的节奏换，绘制不绕过它）。
        app.search_dialog.hits.clear();
        app.catch_up_search_results();
        assert!(app.search_dialog.hits.is_empty(), "没有待补就不动");

        // 关掉记录开关（红线）：什么都不做，待补标记也留着。
        app.config.search_records = Some(false);
        app.search_dialog.version = None;
        app.search_dialog.sync_skipped_hidden = true;
        app.catch_up_search_results();
        assert!(app.search_dialog.hits.is_empty());
        assert!(
            app.search_dialog.sync_skipped_hidden,
            "关着开关时不动待补标记"
        );
    }

    /// MED-5 的调用点：引擎不在跑时（终态同步）不沿用上一宽度、按新条目现量；现量过的按字号
    /// 缓存，同字号不再量、换字号重新量——静止后的宽度与现状完全一致。
    #[test]
    fn widest_label_is_measured_again_at_terminal() {
        let mut app = records_dialog();
        app.search_dialog.engine.results = sample_results();
        app.sync_search_dialog(false);
        let places = app.search_dialog.places.as_ref().expect("同步出条目");
        let calls = Cell::new(0);
        let first = places.widest_label((14.0, 12.0), |_| {
            calls.set(calls.get() + 1);
            60.0
        });
        assert_eq!((first, calls.get()), (60.0, 1), "终态现量一次");

        // 引擎不在跑：下一批不沿用，按新条目现量。
        app.search_dialog.version = None;
        app.sync_search_dialog(false);
        let places = app.search_dialog.places.as_ref().expect("换上新一批");
        let calls = Cell::new(0);
        places.widest_label((14.0, 12.0), |_| {
            calls.set(calls.get() + 1);
            99.0
        });
        assert_eq!(calls.get(), 1, "终态那次现量，不沿用流式中的宽度");

        // 现量过的按字号缓存：同字号命中缓存，换字号才重新量。
        let calls = Cell::new(0);
        places.widest_label((14.0, 12.0), |_| {
            calls.set(calls.get() + 1);
            1.0
        });
        places.widest_label((15.0, 12.0), |_| {
            calls.set(calls.get() + 1);
            2.0
        });
        assert_eq!(calls.get(), 1, "同字号命中缓存，换字号重新量");
    }

    /// MED-5 的调用点在流式侧：引擎还在跑时沿用上一宽度（不再现量）；搜索恰好已结束的分支按
    /// 终态现量——两个分支都断言，测试不依赖搜索跑多久。
    #[test]
    fn widest_label_is_carried_while_the_engine_streams() {
        let dir = tempfile::tempdir().unwrap();
        // 16MB 的填充文件（没有命中）把搜索拉长到几十毫秒；再放几个真正命中的小文件。
        std::fs::write(dir.path().join("filler.log"), vec![b'x'; 16 * 1024 * 1024]).unwrap();
        for i in 0..20 {
            std::fs::write(dir.path().join(format!("hit{i}.txt")), "needle one\n").unwrap();
        }
        let mut app = records_dialog();
        let query = Query {
            text: "needle".to_owned(),
            ..Query::default()
        };
        app.search_dialog
            .engine
            .start(dir.path(), &query, Vec::new(), || {});

        // 轮询到「有一批攒着没换上（节流挡着）且引擎还在跑」；搜索提前结束就走终态分支。
        let deadline = Instant::now() + Duration::from_secs(10);
        let streaming = loop {
            app.poll_search_dialog(Instant::now());
            let pending = app.search_dialog.version != Some(app.search_dialog.engine.version());
            if pending && app.search_dialog.engine.is_running() {
                break true;
            }
            if !app.search_dialog.engine.is_running() {
                break false;
            }
            assert!(Instant::now() < deadline, "搜索一直没有产出结果");
            std::thread::sleep(Duration::from_millis(1));
        };
        // 换上过的那批条目现量一次，把宽度缓存记下来（没有条目也照样量，缓存照样建立）。
        let places = app.search_dialog.places.as_ref().expect("至少同步过一次");
        let calls = Cell::new(0);
        places.widest_label((14.0, 12.0), |_| {
            calls.set(calls.get() + 1);
            60.0
        });
        assert_eq!(calls.get(), 1);

        // flush 把攒着的批次换上（HIGH-1(a)）：先把同步版本拨开（流式分支本来就有 pending，
        // 终态分支也补一个，保证 flush 一定换一批），引擎还在跑就沿用上一宽度，结束了就按终态
        // 现量。两处 `running` 之间没有 poll，读到的是同一个状态。
        app.search_dialog.version = Some(u64::MAX);
        let running = app.search_dialog.engine.is_running();
        assert_eq!(
            streaming, running,
            "分支判定与引擎状态一致（中间没有 poll）"
        );
        app.flush_search_sync();
        assert_eq!(
            app.search_dialog.version,
            Some(app.search_dialog.engine.version())
        );
        let places = app.search_dialog.places.as_ref().expect("flush 换上新一批");
        let calls = Cell::new(0);
        places.widest_label((14.0, 12.0), |_| {
            calls.set(calls.get() + 1);
            0.0
        });
        if running {
            assert_eq!(calls.get(), 0, "流式中沿用上一宽度，不再现量");
        } else {
            assert_eq!(calls.get(), 1, "引擎已结束：按终态条目现量");
        }

        // 可见性守卫的接线（HIGH-1(b)）：结果不可见时 poll 整段跳过并记待补，重新可见时
        // catch_up 补一次全量同步。搜索恰好在这拍结束时走终态同步（`!running` 优先），守卫
        // 不介入——按 poll 之后的引擎状态分支，两种时序都断言得到。
        app.search_dialog.open = false;
        app.poll_search_dialog(Instant::now());
        if app.search_dialog.engine.is_running() {
            assert!(
                app.search_dialog.sync_skipped_hidden,
                "没人看见时整段跳过并记下待补"
            );
            app.search_dialog.open = true;
            app.catch_up_search_results();
            assert!(
                !app.search_dialog.sync_skipped_hidden,
                "可见后补上并清掉标记"
            );
            assert_eq!(
                app.search_dialog.version,
                Some(app.search_dialog.engine.version()),
                "补的是全量同步"
            );
        } else {
            app.search_dialog.open = true;
        }

        app.search_dialog.engine.wait();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
