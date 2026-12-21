//! 停靠「搜索」标签的记录列表（Notepad++ 风格）：一次发散的新查询把当前记录冻结存档，可见行
//! 摊平成记录 → 文件 → 匹配三层，选中用稳定键反查，折叠状态按记录各自保存。
//!
//! 活动记录（当前这次搜索）不复制，仍由 `places`/`hits`/`lens` 与引擎实时承载；`frozen` 里只存
//! 快照。渲染顺序是活动记录（最上）→ `frozen[0]` → `frozen[1]` …，最新在最上。

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use winit::keyboard::{Key, NamedKey};

use super::*;

/// 冻结记录的上限，超过时丢掉最旧的一条。
pub(crate) const MAX_FROZEN: usize = 50;

/// 全部冻结记录里匹配处数的总上限：每条快照都整份复制 `Place`，只按条数算时最坏是
/// `MAX_FROZEN × MAX_RESULTS` 处（上百万处、数百 MB 驻留）。超限时从最旧的一条开始丢，
/// 至少留一条（单条自己超预算时也不再继续涨）。
const MAX_FROZEN_PLACES: usize = 100_000;

/// 一条记录里按连续同路径分好的一个文件组：（完整路径，显示用的路径，组内各匹配在记录中的序号），
/// 见 [`group_by_path`]。
pub(crate) type FileGroup = (PathBuf, String, Vec<usize>);

/// 一条已冻结的搜索记录（快照，与引擎无关）。
#[derive(Debug, Default)]
pub(crate) struct SearchRecord {
    /// 查询文本。
    pub query: String,
    /// 是否按正则匹配，标题后跟「[正则表达式]」（普通搜索是「[普通]」）。
    pub regex: bool,
    /// 匹配选项的快照：标题按 `[模式: 选项]` 拼出「区分大小写」「全字匹配」标记
    /// （见 [`App::record_head`] 与 `draw_record_row`）。
    pub case_sensitive: bool,
    pub whole_word: bool,
    /// 是否是「在这些结果中查找」产出的嵌套记录：标题后跟「[仅限已找到的行]」。
    pub line_filter: bool,
    /// 该次搜索全部匹配的快照：冻结时用 `mem::take` 接管引擎的结果（O(1)，见
    /// [`App::freeze_search_record`]，MED-6），条目（`Place`）按需转换，见
    /// [`SearchRecord::places`]；删除文件/匹配时原地改这份快照。转换方式与
    /// `sync_search_dialog` 相同。
    pub results: Arc<Vec<FileResult>>,
    /// 转换好的条目与各处匹配的长度（与原先分开存时一致）：冻结后由后台线程预热（几万条的
    /// 克隆不占界面帧），没转完时由第一个访问的线程现转，转一次记下来；「在这些结果中查找」
    /// 的记录一上来就填好。
    pub places: Arc<OnceLock<(Vec<Place>, Vec<usize>)>>,
    /// 每个文件在按匹配摊平后的起始下标（与 [`SearchRecord::results`] 等长）：绘制时按摊平
    /// 下标二分到文件、只取那一处（见 [`SearchDialog::row_draw`]），删除后重算。
    pub starts: Vec<usize>,
    /// 按连续同路径分好的文件组，冻结时从快照算一次：可见行每次重建直接用它，不再遍历、克隆
    /// 全部匹配（流式期间每个批次都会重建一次，见 [`App::rebuild_dock_rows`]）。
    pub groups: Vec<FileGroup>,
    /// 有匹配的文件数（N）。
    pub files: usize,
    /// 匹配总数（M）。
    pub matches: usize,
    /// 已扫描的文件总数（K）；`None` 时未知（远端搜索）。
    pub scanned: Option<u64>,
    /// 结果不全，计数后加「+」。
    pub truncated: bool,
    /// 记录层折叠。
    pub collapsed: bool,
    /// 文件层折叠（按绝对路径，每条记录独立，记录之间互不串台）。
    pub collapsed_files: HashSet<PathBuf>,
}

impl SearchRecord {
    /// 转换好的条目（与原先直接存 `places` 等价）：后台还没转完时由这里现转，转一次记下来。
    pub fn places(&self) -> &[Place] {
        &self.entries().0
    }

    /// 各处匹配的长度，与 [`SearchRecord::places`] 一一对应。
    pub fn lens(&self) -> &[usize] {
        &self.entries().1
    }

    /// 条目与长度；没有时按快照现转（转换方式与 `sync_search_dialog` 相同）。
    fn entries(&self) -> &(Vec<Place>, Vec<usize>) {
        self.places.get_or_init(|| {
            let mut places = Vec::new();
            let mut lens = Vec::new();
            convert_results(&self.results, &mut places, &mut lens);
            (places, lens)
        })
    }

    /// 改快照前调用：条目已经转好且没有在途预热时就地改（`Some`）；否则返回 `None` 并换一把
    /// 新锁——在途的预热写的是旧锁（不会再写进来），冷着的锁之后由 [`SearchRecord::places`]
    /// 按改后的快照现转。
    fn places_mut(&mut self) -> Option<&mut (Vec<Place>, Vec<usize>)> {
        // 还有别的持有者（后台预热的线程）时不能就地改：换锁，让它的写落不到这条记录上。
        if Arc::strong_count(&self.places) > 1 {
            self.places = Arc::new(OnceLock::new());
            return None;
        }
        Arc::get_mut(&mut self.places)?.get_mut()
    }

    /// 快照里摊平下标 `m` 对应的那一处匹配：按 [`SearchRecord::starts`] 二分到文件（与
    /// [`App::row_draw`] 同一套取法），不触碰 [`SearchRecord::places`] 的锁——「同一行只显示
    /// 一条」的去重在冻结与每次重建都要按行号查一遍，走锁会等后台预热把整条记录转换完
    /// （MED-6 的冻结耗时在去重开着时就白省了）。
    fn found_at(&self, m: usize) -> Option<&LineMatch> {
        // 同 [`App::row_draw`]：`partition_point` 退一位才是摊平下标所在的文件。
        let file = (self.starts.partition_point(|&start| start <= m)).checked_sub(1)?;
        let start = *self.starts.get(file)?;
        self.results.get(file)?.matches.get(m - start)
    }

    /// 第 `m` 处摊平匹配的行号（快照直取，见 [`Self::found_at`]）。
    fn line_at(&self, m: usize) -> Option<usize> {
        self.found_at(m).map(|found| found.line)
    }

    /// 第 `m` 处摊平匹配的高亮区间（字符偏移，转换方式与 [`convert_results`] 一致）。
    fn mark_at(&self, m: usize) -> Option<std::ops::Range<usize>> {
        let found = self.found_at(m)?;
        let start = found.preview[..found.highlight.start].chars().count();
        let len = found.preview[found.highlight.clone()].chars().count();
        Some(start..start + len)
    }
}

/// 摊平后的可见行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DockRow {
    /// 记录行：0 是活动记录，`i >= 1` 是 `frozen[i - 1]`。
    Record(usize),
    /// 文件行：（记录号，该记录内的文件序号）；路径与匹配数在 [`SearchDialog::dock_files`] 里。
    File(usize, usize),
    /// 匹配行：（记录号，文件序号，记录内匹配序号）；第三个分量是该记录全部匹配里的序号，
    /// [`SearchDialog::row_place`]、[`SearchDialog::row_len`] 都按它解引用。
    Match(usize, usize, usize),
}

impl DockRow {
    /// 这一行属于哪条记录。
    pub(crate) fn record(self) -> usize {
        match self {
            Self::Record(rec) | Self::File(rec, _) | Self::Match(rec, _, _) => rec,
        }
    }
}

/// 记录里一个文件的显示信息，按 [`DockRow::File`] 的两个下标取。
#[derive(Debug, Clone)]
pub(crate) struct DockFile {
    /// 完整路径，折叠判定按它（与 `collapsed_files` 的键一致）。
    pub path: PathBuf,
    /// 列表里显示的路径：相对已打开目录的路径，没有时用完整路径。
    pub relative: String,
    /// 该文件的匹配数。
    pub matches: usize,
}

/// 记录模式下选中的匹配行的稳定键：流式重建后按它找回选中行，查不到时停在原处。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordSel {
    /// 记录号，见 [`DockRow::Record`]。
    pub rec: usize,
    /// 所在文件的绝对路径。
    pub path: PathBuf,
    /// 行号（从 0 起）。
    pub line: usize,
}

/// 记录标题行要用的信息。
pub(crate) struct RecordHead<'a> {
    /// 查询文本。
    pub query: &'a str,
    /// 是否按正则匹配。
    pub regex: bool,
    /// 是否区分大小写、是否全字匹配：标题按 `[模式: 选项]` 拼标记。
    pub case_sensitive: bool,
    pub whole_word: bool,
    /// 是否是「在这些结果中查找」产出的嵌套记录。
    pub line_filter: bool,
    /// 有匹配的文件数（N）。
    pub files: usize,
    /// 匹配总数（M）。
    pub matches: usize,
    /// 已扫描的文件总数（K）。
    pub scanned: Option<u64>,
    /// 结果不全，计数后加「+」。
    pub truncated: bool,
}

impl SearchDialog {
    /// 记录 `rec` 的标题信息；记录不在时为 `None`。
    pub(crate) fn record_head(&self, rec: usize) -> Option<RecordHead<'_>> {
        if rec == 0 {
            // 取列出的这批结果对应的查询（见 `SearchDialog::listed_query`）：防抖窗口里输入框的
            // 文字还没搜过、stale 窗口里引擎已经换成新查询而结果还是旧的，标题都按列出的取，与
            // 列出的计数对得上；模式标记（正则/区分大小写/全字匹配）也按这次真正跑过的条件取。
            let executed = (self.listed_query.as_ref()).or_else(|| self.engine.query());
            return Some(RecordHead {
                query: (executed.map(|query| query.text.as_str()))
                    .unwrap_or_else(|| self.query.text()),
                regex: executed.map_or(self.regex, |query| query.regex),
                case_sensitive: executed.map_or(self.case_sensitive, |query| query.case_sensitive),
                whole_word: executed.map_or(self.whole_word, |query| query.whole_word),
                line_filter: false,
                // 计数按列出的行算，与列表里看得见的行一致：删除一处后标题跟着减，「同一行只显
                // 示一条」开与关都只影响摊平的行、不影响这里的搜索统计（见 rebuild 的去重）。
                files: self.dock_files.first().map_or(0, |files| files.len()),
                matches: self.hits.len(),
                scanned: self.engine.scanned(),
                truncated: self.engine.is_truncated()
                    || self.engine.gave_up()
                    || self.engine.remote_failed(),
            });
        }
        let record = self.frozen.get(rec - 1)?;
        Some(RecordHead {
            query: &record.query,
            regex: record.regex,
            case_sensitive: record.case_sensitive,
            whole_word: record.whole_word,
            line_filter: record.line_filter,
            files: record.files,
            matches: record.matches,
            scanned: record.scanned,
            truncated: record.truncated,
        })
    }

    /// 匹配行 `row` 的那处匹配；不是匹配行或记录不在时为 `None`。
    pub(crate) fn row_place(&self, row: DockRow) -> Option<&Place> {
        let DockRow::Match(rec, _, m) = row else {
            return None;
        };
        if rec == 0 {
            self.places.as_ref()?.items.get(*self.hits.get(m)?)
        } else {
            self.frozen.get(rec - 1)?.places().get(m)
        }
    }

    /// 绘制匹配行用的（行号、原文、高亮区间）。冻结记录按快照现取这一处：按摊平下标二分到
    /// 文件、只克隆这一处的原文与高亮，不整条转换——绘制每帧都来，整条转换会把冻结后的第一帧
    /// 又拖回十几毫秒（MED-6）。
    pub(crate) fn row_draw(
        &self,
        row: DockRow,
    ) -> Option<(usize, String, Vec<std::ops::Range<usize>>)> {
        let DockRow::Match(rec, _, m) = row else {
            return None;
        };
        if rec == 0 {
            let place = self.places.as_ref()?.items.get(*self.hits.get(m)?)?;
            return Some((place.line, place.preview.clone(), place.marks.clone()));
        }
        let record = self.frozen.get(rec - 1)?;
        // 摊平下标二分到文件：`partition_point` 数的是「起点 ≤ m」的文件个数，退一位才是 m 所在
        // 的那一档（起点恰好等于 m 的下一文件不算它）。
        let file = (record.starts.partition_point(|&start| start <= m)).checked_sub(1)?;
        let start = *record.starts.get(file)?;
        let found = record.results.get(file)?.matches.get(m - start)?;
        let mark = found.preview[..found.highlight.start].chars().count();
        let len = found.preview[found.highlight.clone()].chars().count();
        Some((
            found.line,
            found.preview.clone(),
            std::iter::once(mark..mark + len).collect(),
        ))
    }

    /// 匹配行 `row` 的匹配长度（字符）。
    pub(crate) fn row_len(&self, row: DockRow) -> Option<usize> {
        let DockRow::Match(rec, _, m) = row else {
            return None;
        };
        if rec == 0 {
            self.lens.get(*self.hits.get(m)?).copied()
        } else {
            self.frozen.get(rec - 1)?.lens().get(m).copied()
        }
    }

    /// 记录行、文件行上要取的那处匹配：匹配行就是它自己，记录行、文件行取该层的第一处匹配。
    ///
    /// 光标停在这两层时右键菜单的路径项、「复制」都按它走（见 [`App::dock_place_at`]）。
    pub(crate) fn row_first_place(&self, row: DockRow) -> Option<&Place> {
        if let Some(place) = self.row_place(row) {
            return Some(place);
        }
        let (rec, path) = match row {
            DockRow::Record(rec) => (rec, None),
            DockRow::File(rec, index) => (rec, Some(self.dock_file(rec, index)?.path.as_path())),
            DockRow::Match(..) => return None,
        };
        if rec == 0 {
            let places = self.places.as_ref()?;
            let mut listed = (self.hits.iter()).filter_map(|&i| places.items.get(i));
            return match path {
                Some(path) => listed.find(|place| place.path == path),
                None => listed.next(),
            };
        }
        let record = self.frozen.get(rec - 1)?;
        match path {
            Some(path) => record.places().iter().find(|place| place.path == path),
            None => record.places().first(),
        }
    }

    /// 记录 `rec` 是否折叠：活动记录用 `active_collapsed`，冻结记录各用各的。
    pub(crate) fn record_collapsed(&self, rec: usize) -> bool {
        if rec == 0 {
            self.active_collapsed
        } else {
            self.frozen
                .get(rec - 1)
                .is_some_and(|record| record.collapsed)
        }
    }

    /// 文件行 `row` 所在的文件是否折叠。
    pub(crate) fn file_collapsed(&self, row: DockRow) -> bool {
        let DockRow::File(rec, index) = row else {
            return false;
        };
        let Some(file) = self.dock_file(rec, index) else {
            return false;
        };
        if rec == 0 {
            self.active_collapsed_files.contains(&file.path)
        } else {
            self.frozen
                .get(rec - 1)
                .is_some_and(|record| record.collapsed_files.contains(&file.path))
        }
    }

    /// 文件行 `row` 的文件信息（完整路径、显示用的路径与匹配数）。
    pub(crate) fn dock_file(&self, rec: usize, index: usize) -> Option<&DockFile> {
        self.dock_files_of(rec)?.get(index)
    }

    /// 记录 `rec` 的全部文件信息；活动记录在 [`SearchDialog::dock_files`]（下标 0），冻结记录在
    /// 缓存 [`SearchDialog::dock_files_frozen`]（下标 `rec - 1`，见 HIGH-1(d)）。
    pub(crate) fn dock_files_of(&self, rec: usize) -> Option<&[DockFile]> {
        if rec == 0 {
            self.dock_files.first().map(Vec::as_slice)
        } else {
            self.dock_files_frozen.get(rec - 1).map(Vec::as_slice)
        }
    }
}

impl App {
    /// 记录模式是否开启：设置里的开关打开，且列出的是查找结果（不是放进面板的书签、定义）。
    pub(crate) fn search_records_on(&self) -> bool {
        self.config.search_records == Some(true) && self.search_dialog.pinned.is_none()
    }

    /// 记录列表正在「搜索」标签里显示：记录模式开着、对话框关着、标签也在显示。
    ///
    /// 对话框里的列表仍是平铺的（只动停靠标签），滚动、虚拟化和按键都按这个判断分流。
    pub(crate) fn search_records_list(&self) -> bool {
        self.search_records_on() && !self.search_dialog.open && self.docked_search_shown()
    }

    /// 开关或列出的条目变了时重建可见行；绘制与交互的入口各调一次，平时只是一次比较。
    /// 「同一行只显示一条」在设置里改过时同样按新的状态重建（它只改摊平的行，不改引擎）。
    pub(crate) fn refresh_dock_rows(&mut self) {
        let on = self.search_records_on();
        let dedup = self.config.search_one_per_line == Some(true);
        // 冻结段的缓存与记录对不上（现场恢复、外部直接改了 `frozen`）时整体重摊，免得拼出过期
        // 的行；这是一次 O(1) 比较，平时不额外花钱。
        let drifted =
            on && self.search_dialog.dock_files_frozen.len() != self.search_dialog.frozen.len();
        if on != self.search_dialog.dock_rows_on
            || (on && dedup != self.search_dialog.dedup_on)
            || drifted
        {
            self.rebuild_dock_rows();
        }
    }

    /// 按当前的记录与折叠状态重建可见行 `dock_rows` 与文件信息 `dock_files`，并按稳定键找回选中
    /// 的匹配行：还在时反查行号并同步光标与预览，不在时停在原下标（越界收到末行）。
    ///
    /// 活动记录段与冻结记录段一起重摊，并刷新冻结段的缓存；流式批次的同步走
    /// [`App::rebuild_dock_rows_active`]，那一档只重摊活动段（HIGH-1(d)）。
    pub(crate) fn rebuild_dock_rows(&mut self) {
        self.rebuild_dock_rows_core(true);
    }

    /// 流式批次的同步只重摊活动记录段：冻结段的行、文件信息与合并高亮沿用缓存——批次之间冻结
    /// 记录不会变，任何冻结记录的变化（冻结、删除、折叠、「在这些结果中查找」）都会走
    /// [`Self::rebuild_dock_rows`] 整体重建。缓存与记录对不上（开关刚打开、去重开关刚改过、
    /// 现场恢复）时退回整体重摊，保证拼出来的行永远与全量重建一致。
    pub(crate) fn rebuild_dock_rows_active(&mut self) {
        let fresh = {
            let d = &self.search_dialog;
            let on = self.search_records_on();
            let dedup = self.config.search_one_per_line == Some(true);
            !on || (d.dock_rows_on
                && d.dedup_on == dedup
                && d.dock_files_frozen.len() == d.frozen.len())
        };
        self.rebuild_dock_rows_core(fresh);
    }

    /// 见 [`App::rebuild_dock_rows`]；`full` 为 `false` 时冻结段沿用缓存、只重摊活动段。
    fn rebuild_dock_rows_core(&mut self, full: bool) {
        // 滚动量按停靠列表的高度夹，先取出来，免得和下面的可变借用撞上。
        let list_h = self.search_records_list().then(|| self.shown_list().list.h);
        let on = self.search_records_on();
        // 「同一行只显示一条」：摊平时按 (path, line) 去重，只留每行的第一处匹配（引擎不动）。
        let dedup = self.config.search_one_per_line == Some(true);
        let d = &mut self.search_dialog;
        d.dock_rows_on = on;
        d.dedup_on = dedup;
        // 关掉开关：可见行清空，选中冻结处的预览也放下（冻结的记录本身留着，再打开恢复显示）。
        if !on {
            d.frozen_preview = None;
        }
        // 活动记录段（`rec == 0`）：结果每批都变，这一段每次重建都重摊。
        let mut rows = Vec::new();
        let mut files: Vec<DockFile> = Vec::new();
        let mut row_marks: HashMap<(usize, usize), Vec<std::ops::Range<usize>>> = HashMap::new();
        // 活动段结束的位置：`full` 时把它后面的冻结段拆出来存进缓存。
        let mut active_len = 0;
        if on {
            // 活动记录：`frozen[0]` 正是它当前这批结果的快照时（新查询刚冻结、结果还没换上）
            // 不再摊平，同一批匹配不显示两遍；新结果换入后由 `sync_search_dialog` 清掉标记重建。
            if !d.frozen_active {
                // 按连续同路径直接从列出的匹配里切组：每组只克隆一次路径与显示路径，不再逐条
                // 克隆（原先每批 O(匹配数) 次 String/PathBuf 分配是 rebuild 的大头，HIGH-1(d)）。
                let mut groups: Vec<FileGroup> = Vec::new();
                // 每处列出的匹配在 `hits` 里的下标，按组里的序号取行号与高亮（只在去重时读）。
                let mut listed: Vec<usize> = Vec::new();
                if let Some(places) = &d.places {
                    for &i in &d.hits {
                        if let Some(place) = places.items.get(i) {
                            let m = listed.len();
                            listed.push(i);
                            match groups.last_mut() {
                                Some((last, _, indexes)) if *last == place.path => indexes.push(m),
                                _ => groups.push((
                                    place.path.clone(),
                                    place.relative.clone(),
                                    vec![m],
                                )),
                            }
                        }
                    }
                }
                // 一次搜索已经跑过（引擎记着条件）就摊出活动记录的标题行，0 匹配时也留痕（标题
                // 0/0/K）；查询被清空、或条件有误没有真正搜索时引擎没有条件，这里不占行。
                if d.engine.query().is_some() && d.engine.error().is_none() {
                    if dedup {
                        // 行号与高亮都按组里的下标回查列出的匹配，不再预先整批克隆一遍。
                        let place_at = |m: usize| {
                            (listed.get(m))
                                .and_then(|&i| (d.places.as_ref()).and_then(|p| p.items.get(i)))
                        };
                        let (deduped, merged) =
                            dedup_groups(&groups, &|m| place_at(m).map(|place| place.line), &|m| {
                                (place_at(m))
                                    .map(|place| place.marks.clone())
                                    .unwrap_or_default()
                            });
                        groups = deduped;
                        row_marks.extend(merged.into_iter().map(|(m, marks)| ((0, m), marks)));
                    }
                    push_record(
                        &mut rows,
                        &mut files,
                        0,
                        &groups,
                        d.active_collapsed,
                        &d.active_collapsed_files,
                    );
                }
            }
            active_len = rows.len();
            if full {
                // 冻结记录段：分组在冻结时算好（见 `SearchRecord::groups`），这里只按折叠状态铺行；
                // 「同一行只显示一条」开时同样在这一层去重（行号从记录的快照里取），同行其余命
                // 中的高亮并进保留的那处。摊完原样存进缓存，流式重建直接拼（HIGH-1(d)）。
                let mut frozen_files: Vec<Vec<DockFile>> = Vec::new();
                for (i, record) in d.frozen.iter().enumerate() {
                    let rec = i + 1;
                    let mut slot = Vec::new();
                    let owned;
                    let groups: &[FileGroup] = if dedup {
                        // 行号与高亮直接按快照取单处（`line_at`/`mark_at`），不去碰 `places` 的
                        // 锁：冻结刚把整条转换交给后台预热线程，这里等它会把冻结/重建的耗时又
                        // 拖回改动前的量级（MED-6）。
                        let (deduped, merged) =
                            dedup_groups(&record.groups, &|m| record.line_at(m), &|m| {
                                record.mark_at(m).map(|mark| vec![mark]).unwrap_or_default()
                            });
                        owned = deduped;
                        row_marks.extend(merged.into_iter().map(|(m, marks)| ((rec, m), marks)));
                        &owned
                    } else {
                        &record.groups
                    };
                    push_record(
                        &mut rows,
                        &mut slot,
                        rec,
                        groups,
                        record.collapsed,
                        &record.collapsed_files,
                    );
                    frozen_files.push(slot);
                }
                d.dock_files_frozen = frozen_files;
            }
            // 拼成完整的可见行：活动段在前，冻结段在后（流式重建时这一段来自缓存）。
            if !full {
                rows.extend_from_slice(&d.dock_rows_frozen);
            }
        } else {
            // 关掉开关：三样缓存一起清掉，再打开时按当前状态整体重摊。
            d.dock_rows_frozen.clear();
            d.dock_files_frozen.clear();
            d.dock_row_marks_frozen.clear();
        }
        // 活动段结束的位置（上面已经记下）：`full` 时把它后面的冻结段拆出来存进缓存。
        d.dock_rows = rows;
        d.dock_files = if on { vec![files] } else { Vec::new() };
        // 每行要画的高亮（与 `dock_rows` 等长）：只有「同一行只显示一条」开着时才有内容，关着
        // 时留空，绘制退回 `Place` 自己的 `marks`（见 `draw_record_match_row`）。
        if on && dedup {
            let mut marks: Vec<Vec<std::ops::Range<usize>>> =
                align_row_marks(&d.dock_rows[..active_len], &row_marks);
            if full {
                marks.extend(align_row_marks(&d.dock_rows[active_len..], &row_marks));
            } else {
                marks.extend_from_slice(&d.dock_row_marks_frozen);
            }
            d.dock_row_marks = marks;
        } else {
            d.dock_row_marks = Vec::new();
            d.dock_row_marks_frozen.clear();
        }
        // 冻结段存进缓存（`full` 时）：从完整列表里复制尾巴，`dock_rows` 本身保持完整，
        // 下一次流式重建直接把缓存拼在活动段后面。
        if on && full {
            d.dock_rows_frozen = d.dock_rows[active_len..].to_vec();
            if dedup {
                d.dock_row_marks_frozen = d.dock_row_marks[active_len..].to_vec();
            }
        }
        // 找回选中的匹配行：还在时按稳定键反查，不在时停在原下标。
        let sel = d.record_selected.clone();
        let found = sel.as_ref().and_then(|sel| find_selected_row(d, sel));
        let index = match found {
            Some(index) => index,
            None => {
                d.record_selected = None;
                d.dock_cursor.min(d.dock_rows.len().saturating_sub(1))
            }
        };
        d.dock_cursor = index;
        // 行数变少时把滚动量夹回新的范围：折叠、清掉结果之后列表不会整片空白。
        if let Some(h) = list_h {
            let max = (d.dock_rows.len() as f32 * PICKER_ROW - h).max(0.0);
            d.scroll = d.scroll.clamp(0.0, max);
        }
        // 光标行的平铺选中与冻结预览按这一行重新取（匹配行才会更新这两项）：流式重建后行号变了，
        // `selected` 停在旧值上会让预览与回车打开的不是高亮的那一处。
        self.set_dock_cursor(index);
    }

    /// 冻结当前记录：必须在 `engine.start` 之前调用，`begin()` 一上来就清空旧结果。
    ///
    /// 上一次已执行的查询与本次是前缀关系或相同时不冻结（活动记录原地更新）；0 匹配的记录也冻结，
    /// 只是 `places` 为空、列表里只剩一条标题行（对齐 N++）。冻结时旧记录全部折叠、最新的活动
    /// 记录保持展开（对齐 N++ 开始新搜索前折起旧记录）。关着开关时什么都不做。
    pub(crate) fn freeze_search_record(&mut self) {
        if !self.search_records_on() {
            return;
        }
        let new = self.search_dialog.query.text().to_owned();
        // 上一次已经执行过的查询：引擎清空之后为 `None`，此时没有可冻结的记录。
        let old = self.search_dialog.engine.query().cloned();
        let Some(old) = old else {
            return;
        };
        if old.text == new || new.starts_with(&old.text) || old.text.starts_with(&new) {
            return;
        }
        // 冻结时接管引擎的结果（`mem::take`，O(1)，MED-6）：引擎随即在同一次调用里被
        // `clear()`/`start()` 清空（见 `run_search_dialog`），旧结果无人再读；主帧只算起始表与
        // 分组、摊可见行，几万条 Place 的克隆（原先约 16ms）挪到后台线程预热转换，期间访问到就
        // 由访问的线程现转（见 [`SearchRecord::places`]）。转换方式与 `sync_search_dialog` 相同，
        // 不读可能滞后一个 poll 的 `d.places`。
        let snapshot = Arc::new(std::mem::take(&mut self.search_dialog.engine.results));
        let files = snapshot.len();
        let d = &self.search_dialog;
        // 摊平下标 → 文件的起始表（O(文件数)），绘制按它二分取单处（MED-6）。
        let starts = recount_starts(&snapshot);
        // 0 命中也冻结（对齐 N++：搜不到同样留一条 `0/0/K` 的记录，用户能确认「搜过了、共扫了
        // 多少文件」），只是条目为空、只有标题行。
        // 分组在这里从快照算一次，之后每次重建可见行直接用（见 `SearchRecord::groups`）。
        let groups = group_from_results(&snapshot);
        let places = Arc::new(OnceLock::new());
        // 后台预热条目与长度：线程池的任务，界面线程只提交一次。
        winc_editor::background::spawn({
            let (places, snapshot) = (Arc::clone(&places), Arc::clone(&snapshot));
            move || {
                let mut converted = Vec::new();
                let mut lens = Vec::new();
                convert_results(&snapshot, &mut converted, &mut lens);
                let _ = places.set((converted, lens));
            }
        });
        let record = SearchRecord {
            query: old.text,
            regex: old.regex,
            case_sensitive: old.case_sensitive,
            whole_word: old.whole_word,
            line_filter: false,
            results: snapshot,
            places,
            starts,
            groups,
            files,
            matches: d.engine.total(),
            scanned: d.engine.scanned(),
            // 发散切换发生在流式搜索途中时，快照只有已到达的部分结果：一并标成不全，标题加「+」。
            truncated: d.engine.is_truncated()
                || d.engine.gave_up()
                || d.engine.remote_failed()
                || d.engine.is_running(),
            collapsed: false,
            collapsed_files: HashSet::new(),
        };
        let d = &mut self.search_dialog;
        push_frozen(d, record);
        // 新搜索前把旧记录全部折叠成一行（对齐 N++：开始新搜索时把旧的搜索记录折起来），最新的
        // 活动记录保持展开；文件层的折叠状态留着，展开后还是原来的样子。
        for record in &mut d.frozen {
            record.collapsed = true;
        }
        // `frozen[0]` 就是活动记录当前这批结果的快照：新结果换入前不再摊平活动记录。
        d.frozen_active = true;
        // 新记录排在最上面：折叠、选中与滚动都回到初始状态。
        d.active_collapsed = false;
        d.active_collapsed_files.clear();
        d.record_selected = None;
        d.frozen_preview = None;
        d.dock_cursor = 0;
        d.scroll = 0.0;
        self.rebuild_dock_rows();
    }

    /// 清掉记录列表：这个标签上唯一能清结果的路径是查询被清空（`engine.clear()`），记录模式下
    /// 连带丢掉冻结的记录，折叠、选中与滚动一并复位。关着开关时什么都不做——记录按设计留在内存
    /// 里，再打开恢复显示；换现场的清理走不带门控的 [`Self::reset_search_records`]。
    pub(crate) fn clear_search_records(&mut self) {
        if !self.search_records_on() {
            return;
        }
        self.reset_search_records();
    }

    /// 复位记录列表的内存状态，**不判开关**：换现场、换目录时用——上一个现场攒下的记录跨目录
    /// 泄漏（旧目录里已不存在的路径与新结果并列）比开关状态更重，见 `restore_result_tabs`。
    pub(crate) fn reset_search_records(&mut self) {
        let d = &mut self.search_dialog;
        d.frozen.clear();
        d.frozen_active = false;
        d.active_collapsed = false;
        d.active_collapsed_files.clear();
        d.record_selected = None;
        d.frozen_preview = None;
        d.dock_cursor = 0;
        d.scroll = 0.0;
        self.rebuild_dock_rows();
    }

    /// 右键菜单的「全部折叠」（`fold` 为 `true`）与「全部展开」：活动记录和全部冻结记录一起改折叠
    /// 状态后重建可见行。展开时把各条记录里的文件折叠一并清掉，才算真的全部展开；折叠时文件层的
    /// 状态留着，展开后还是原来的样子。关着开关时什么都不做。
    pub(crate) fn fold_all_records(&mut self, fold: bool) {
        if !self.search_records_on() {
            return;
        }
        let d = &mut self.search_dialog;
        d.active_collapsed = fold;
        if !fold {
            d.active_collapsed_files.clear();
        }
        for record in &mut d.frozen {
            record.collapsed = fold;
            if !fold {
                record.collapsed_files.clear();
            }
        }
        self.rebuild_dock_rows();
        self.request_redraw();
    }

    /// `Delete` 按层级删除光标所在的行（对齐 N++ 结果窗口的 `VK_DELETE`）：记录行删整条记录
    /// （活动记录清其内容，等价查询清空时的清除），文件行删整个文件分组，匹配行删这一处；删完
    /// 重建可见行，选中与滚动跟着复位。关着开关时什么都不做。
    pub(in crate::app) fn delete_dock_row(&mut self) {
        if !self.search_records_on() {
            return;
        }
        let Some(row) = self.current_dock_row() else {
            return;
        };
        match row {
            // 活动记录：引擎的条件与结果一起清掉（还在等的防抖搜索一并取消），标题行随之消失；
            // 冻结的记录不动，`sync` 复位选中与滚动并重建可见行。
            DockRow::Record(0) => {
                let d = &mut self.search_dialog;
                d.due = None;
                d.engine.clear();
                self.sync_search_dialog(true);
            }
            DockRow::Record(rec) => {
                let d = &mut self.search_dialog;
                if d.frozen.get(rec - 1).is_none() {
                    return;
                }
                // 预览若来自被删的这条记录就放下（预览按 Place 记，选中可能已经挪走）。
                let preview = d.frozen_preview.as_ref().map(|(preview, _)| preview);
                let from_deleted = preview.is_some_and(|preview| {
                    (d.frozen[rec - 1].results.iter()).any(|file| {
                        file.path == preview.path
                            && file.matches.iter().any(|found| found.line == preview.line)
                    })
                });
                // 选中停在这条记录上时一并放下，停在更后面的记录上时下标跟着前移。
                match d.record_selected.as_ref().map(|sel| sel.rec) {
                    Some(sel_rec) if sel_rec == rec => d.record_selected = None,
                    Some(sel_rec) if sel_rec > rec => {
                        if let Some(sel) = d.record_selected.as_mut() {
                            sel.rec -= 1;
                        }
                    }
                    _ => {}
                }
                if from_deleted {
                    d.frozen_preview = None;
                }
                d.frozen.remove(rec - 1);
                // 光标停过的那条记录没了：回到列表顶上，滚动一并复位。
                d.dock_cursor = 0;
                d.scroll = 0.0;
                self.rebuild_dock_rows();
            }
            // 冻结记录的文件行：整个文件分组删掉，快照与分组一起改（`lens` 与 `places` 一一对应）。
            DockRow::File(rec, index) if rec > 0 => {
                let Some(file) = self.search_dialog.dock_file(rec, index) else {
                    return;
                };
                let path = file.path.clone();
                let d = &mut self.search_dialog;
                let Some(record) = d.frozen.get_mut(rec - 1) else {
                    return;
                };
                // 先删快照：按摊平顺序找到该文件的区间。
                let removed = {
                    let results = Arc::make_mut(&mut record.results);
                    let mut at = 0;
                    let mut span = None;
                    for (i, file) in results.iter().enumerate() {
                        if file.path == path {
                            span = Some((i, at, file.matches.len()));
                            break;
                        }
                        at += file.matches.len();
                    }
                    if let Some((i, start, len)) = span {
                        results.remove(i);
                        Some((start, len))
                    } else {
                        None
                    }
                };
                if let Some((start, len)) = removed {
                    // 条目与长度：已经转好就地摘；冷着或预热在途时换锁，之后按改后的快照现转。
                    if let Some((places, lens)) = record.places_mut() {
                        places.retain(|place| place.path != path);
                        if start + len <= lens.len() {
                            lens.drain(start..start + len);
                        }
                    }
                    record.starts = recount_starts(&record.results);
                    record.groups = group_from_results(&record.results);
                    record.files = record.groups.len();
                    record.matches -= len;
                }
                self.rebuild_dock_rows();
            }
            // 冻结记录的匹配行：只删这一处，分组按剩下的重算（下标跟着前移）。
            DockRow::Match(rec, _, m) if rec > 0 => {
                let d = &mut self.search_dialog;
                let Some(record) = d.frozen.get_mut(rec - 1) else {
                    return;
                };
                if m >= record.matches {
                    return;
                }
                // 按摊平下标在快照里找到那一处删掉；文件没有匹配时一并删文件。
                let removed = {
                    let results = Arc::make_mut(&mut record.results);
                    let mut at = 0;
                    let mut span = None;
                    for (i, file) in results.iter().enumerate() {
                        let n = file.matches.len();
                        if m < at + n {
                            span = Some((i, m - at));
                            break;
                        }
                        at += n;
                    }
                    if let Some((i, j)) = span {
                        results[i].matches.remove(j);
                        if results[i].matches.is_empty() {
                            results.remove(i);
                        }
                        true
                    } else {
                        false
                    }
                };
                if removed {
                    if let Some((places, lens)) = record.places_mut() {
                        if m < places.len() {
                            places.remove(m);
                        }
                        if m < lens.len() {
                            lens.remove(m);
                        }
                    }
                    record.starts = recount_starts(&record.results);
                    record.groups = group_from_results(&record.results);
                    record.files = record.groups.len();
                    record.matches -= 1;
                }
                self.rebuild_dock_rows();
            }
            // 活动记录的文件行：整个文件分组从引擎里删掉（`remove_file` 递增版本，随后按引擎
            // 重建列出的行，下一批结果到达时删掉的行不再复活）；列出的还是上一批结果时（stale）
            // 引擎里是新查询的条件，只改列出的行，新结果换上后自然按引擎重建（标题计数按列出的
            // 行算，见 `record_head`）。走到这里时 `rec` 必为 0（前面的分支已按 `rec > 0` 分走
            // 冻结记录）。
            DockRow::File(_, index) => {
                let Some(file) = self.search_dialog.dock_file(0, index) else {
                    return;
                };
                let path = file.path.clone();
                if self.search_dialog.stale {
                    let d = &mut self.search_dialog;
                    let mut positions = Vec::new();
                    if let Some(places) = &d.places {
                        for (i, &hit) in d.hits.iter().enumerate() {
                            if places
                                .items
                                .get(hit)
                                .is_some_and(|place| place.path == path)
                            {
                                positions.push(i);
                            }
                        }
                    }
                    remove_active_hits(d, positions);
                    self.rebuild_dock_rows();
                } else {
                    self.search_dialog.engine.remove_file(&path);
                    self.sync_search_dialog(false);
                }
            }
            // 活动记录的匹配行：只删这一处（`m` 是 `hits` 里的下标，见 `DockRow::Match`），按
            // （行号，起始列）在引擎结果里找到同一处交给 `remove_match`；stale 窗口同文件行只改
            // 列出的行。走到这里时 `rec` 必为 0。
            DockRow::Match(_, _, m) => {
                let Some(place) = self.search_dialog.row_place(row).cloned() else {
                    return;
                };
                if self.search_dialog.stale {
                    let d = &mut self.search_dialog;
                    remove_active_hits(d, vec![m]);
                    self.rebuild_dock_rows();
                } else if let Some(index) = engine_match_index(&self.search_dialog.engine, &place) {
                    self.search_dialog.engine.remove_match(&place.path, index);
                    self.sync_search_dialog(false);
                }
            }
        }
        self.request_redraw();
    }

    /// 「在这些结果中查找」是否可用：记录开关打开、有冻结记录提供 (path, line) 集合、当前查询
    /// 已经跑过且有结果（过滤的来源），且不在「列出的还是上一批结果」的窗口里——「刚冻结、新
    /// 结果还没换上」（`frozen_active`）与「前缀续写、引擎已是新查询」（`stale`）都不行，那时
    /// 过滤来源与要过滤的匹配对不上，会产出标题张冠李戴的嵌套记录。
    pub(crate) fn find_in_results_available(&self) -> bool {
        let d = &self.search_dialog;
        self.search_records_on()
            && !d.frozen.is_empty()
            && !d.frozen_active
            && !d.stale
            && d.engine.query().is_some()
            && !d.hits.is_empty()
    }

    /// 记录模式右键「在这些结果中查找」（N++ 的 Find in search results）：以光标所在的冻结记录
    /// （没停在冻结记录上时是全部冻结记录）的 (path, line) 集合做过滤，把当前查询的结果里落在
    /// 这些行上的匹配存成一条新记录排在最上面，标题带「[仅限已找到的行]」。引擎不动，是摊平层的
    /// 本地过滤；新记录与活动记录并列显示，互不影响。
    pub(in crate::app) fn find_in_search_results(&mut self) {
        if !self.find_in_results_available() {
            return;
        }
        // 过滤集合与命中的匹配都在只读借用里算完，下面存新记录时再放开。
        let rec = self.current_dock_row().map_or(0, |row| row.record());
        let query = self
            .search_dialog
            .engine
            .query()
            .cloned()
            .expect("find_in_results_available 已确认查询存在");
        let kept: Vec<(Place, usize)> = {
            let d = &self.search_dialog;
            // 光标停在某条冻结记录上时取它的行，否则取全部冻结记录的行；活动记录的行不算——
            // 过滤的来源正是它自己。
            let sources: Vec<&SearchRecord> = if rec > 0 {
                d.frozen.get(rec - 1).into_iter().collect()
            } else {
                d.frozen.iter().collect()
            };
            let mut filter: HashMap<&Path, HashSet<usize>> = HashMap::new();
            for record in sources {
                for file in record.results.iter() {
                    let lines = filter.entry(file.path.as_path()).or_default();
                    for found in &file.matches {
                        lines.insert(found.line);
                    }
                }
            }
            let mut kept = Vec::new();
            if let Some(places) = &d.places {
                for &i in &d.hits {
                    if let Some(place) = places.items.get(i)
                        && filter
                            .get(place.path.as_path())
                            .is_some_and(|lines| lines.contains(&place.line))
                    {
                        kept.push((place.clone(), d.lens.get(i).copied().unwrap_or(0)));
                    }
                }
            }
            kept
        };
        // 快照字段按保留的条目折回引擎结果的形状（行号、列的起止按长度还原，预览与高亮都在
        // 条目里）：条目本身直接沿用上面克隆好的，不再转一遍。
        let mut results: Vec<FileResult> = Vec::new();
        for (place, len) in &kept {
            let col = place.col.unwrap_or(0);
            let found = LineMatch {
                line: place.line,
                cols: col..col + len,
                preview: place.preview.clone(),
                highlight: place.marks.first().cloned().unwrap_or(0..0),
            };
            match results.last_mut() {
                Some(file) if file.path == place.path => file.matches.push(found),
                _ => results.push(FileResult {
                    path: place.path.clone(),
                    relative: place.relative.clone(),
                    matches: vec![found],
                    lossy: false,
                }),
            }
        }
        let (places, lens): (Vec<Place>, Vec<usize>) = kept.into_iter().unzip();
        let starts = recount_starts(&results);
        let groups = group_by_path(&places);
        let files = groups.len();
        let record = SearchRecord {
            query: query.text,
            regex: query.regex,
            case_sensitive: query.case_sensitive,
            whole_word: query.whole_word,
            line_filter: true,
            matches: places.len(),
            results: Arc::new(results),
            places: Arc::new(OnceLock::from((places, lens))),
            starts,
            groups,
            files,
            scanned: self.search_dialog.engine.scanned(),
            truncated: self.search_dialog.engine.is_truncated()
                || self.search_dialog.engine.gave_up()
                || self.search_dialog.engine.remote_failed(),
            collapsed: false,
            collapsed_files: HashSet::new(),
        };
        let d = &mut self.search_dialog;
        push_frozen(d, record);
        // 新记录排在最上面：选中、预览与滚动回到初始状态；活动记录不动，两批结果并列显示。
        d.record_selected = None;
        d.frozen_preview = None;
        d.dock_cursor = 0;
        d.scroll = 0.0;
        self.rebuild_dock_rows();
        self.request_redraw();
    }

    /// 点击记录列表中的第 `row` 行：记录行折叠记录，文件行折叠文件，匹配行选中；双击匹配行打开，
    /// 双击文件行打开该文件的第一处匹配，双击记录行与单击相同。
    pub(in crate::app) fn press_dock_record_row(&mut self, row: usize, double: bool) {
        let Some(dock_row) = self.search_dialog.dock_rows.get(row).copied() else {
            return;
        };
        match dock_row {
            DockRow::Record(rec) => {
                self.set_dock_cursor(row);
                // 双击的第二次按下不再折一次，免得一开一合抵消。
                if !double {
                    self.set_dock_fold(dock_row, !self.search_dialog.record_collapsed(rec));
                }
            }
            // 文件行：单击折叠，双击打开该文件的第一处匹配（折叠着时先展开，好让那一行出现）。
            DockRow::File(..) if double => {
                self.set_dock_cursor(row);
                if self.search_dialog.file_collapsed(dock_row) {
                    self.set_dock_fold(dock_row, false);
                }
                self.accept_dock_row();
            }
            DockRow::File(..) => {
                self.set_dock_cursor(row);
                let collapsed = self.search_dialog.file_collapsed(dock_row);
                self.set_dock_fold(dock_row, !collapsed);
            }
            DockRow::Match(..) => {
                self.set_dock_cursor(row);
                if double {
                    self.accept_dock_row();
                }
            }
        }
        self.request_redraw();
    }

    /// 记录列表中的按键：`↑` `↓` `PageUp` `PageDown` `Home` `End` 在可见行上移动，`←` `→` 折叠、
    /// 展开并进出下一层，回车打开，`Delete` 按层级删除（见 [`App::delete_dock_row`]）。
    pub(in crate::app) fn search_records_key(&mut self, key: &Key) {
        self.refresh_dock_rows();
        let rows = self.search_dialog.dock_rows.len();
        if rows == 0 {
            return;
        }
        let cursor = self.search_dialog.dock_cursor.min(rows - 1);
        let target = match key {
            Key::Named(NamedKey::Enter) => {
                self.accept_dock_row();
                return self.request_redraw();
            }
            Key::Named(NamedKey::Delete) => {
                return self.delete_dock_row();
            }
            Key::Named(NamedKey::ArrowDown) => (cursor + 1).min(rows - 1),
            Key::Named(NamedKey::ArrowUp) => cursor.saturating_sub(1),
            Key::Named(NamedKey::PageDown) => (cursor + self.search_dialog_page()).min(rows - 1),
            Key::Named(NamedKey::PageUp) => cursor.saturating_sub(self.search_dialog_page()),
            Key::Named(NamedKey::Home) => 0,
            Key::Named(NamedKey::End) => rows - 1,
            Key::Named(NamedKey::ArrowLeft) => {
                return match self.current_dock_row() {
                    Some(row) => self.fold_dock_left(row),
                    None => self.request_redraw(),
                };
            }
            Key::Named(NamedKey::ArrowRight) => {
                return match self.current_dock_row() {
                    Some(row) => self.fold_dock_right(row),
                    None => self.request_redraw(),
                };
            }
            _ => return,
        };
        self.set_dock_cursor(target);
        self.scroll_dock_row_into_view(target);
        self.request_redraw();
    }

    /// 把光标移到 `dock_rows` 的第 `index` 行：落在匹配行上时更新稳定键与预览，落在记录、文件行
    /// 上时只移动光标（预览留着上一处匹配）。
    pub(crate) fn set_dock_cursor(&mut self, index: usize) {
        let Some(&row) = self.search_dialog.dock_rows.get(index) else {
            return;
        };
        self.search_dialog.dock_cursor = index;
        let DockRow::Match(rec, _, m) = row else {
            // 记录行、文件行：重建后不按匹配找回光标。
            self.search_dialog.record_selected = None;
            return;
        };
        let Some(place) = self.search_dialog.row_place(row).cloned() else {
            return;
        };
        let len = self.search_dialog.row_len(row).unwrap_or(0);
        self.search_dialog.record_selected = Some(RecordSel {
            rec,
            path: place.path.clone(),
            line: place.line,
        });
        if rec == 0 {
            // 活动记录的匹配走原来的平铺预览机制。
            self.search_dialog.frozen_preview = None;
            self.search_dialog.selected = m;
        } else {
            // 冻结记录的 Place 以 clone 的方式传给预览，不动 `places`（那组字段与 pins 共用）。
            self.search_dialog.frozen_preview = Some((place, len));
        }
    }

    /// 打开光标所在的行：匹配行打开它；记录行、文件行折叠着时先展开，展开着时打开它下面的第一处
    /// 匹配（没有时不动）。
    pub(in crate::app) fn accept_dock_row(&mut self) {
        // 最多三步：展开一层，进到下一层，再打开匹配行。
        for _ in 0..3 {
            let Some(row) = self.current_dock_row() else {
                return;
            };
            match row {
                DockRow::Match(..) => return self.open_dock_match(row),
                _ if self.search_dialog.record_or_file_collapsed(row) => {
                    self.set_dock_fold(row, false);
                }
                _ => {
                    // 记录展开着但它的文件层全部折叠时先展开文件层再试（否则回车是死键，见
                    // `expand_record_files`）。
                    let Some(next) = self.dock_first_match(row) else {
                        if !self.expand_record_files(row) {
                            return self.request_redraw();
                        }
                        continue;
                    };
                    self.set_dock_cursor(next);
                }
            }
        }
        self.request_redraw();
    }

    /// 记录展开着、而它的文件层全部折叠时把文件折叠清掉（清了返回 `true`），让回车、`→` 能继续
    /// 进到匹配行；没有可清的（0 匹配的记录、文件行、匹配行）返回 `false`。
    fn expand_record_files(&mut self, row: DockRow) -> bool {
        let DockRow::Record(rec) = row else {
            return false;
        };
        let d = &mut self.search_dialog;
        if rec == 0 {
            if d.active_collapsed_files.is_empty() {
                return false;
            }
            d.active_collapsed_files.clear();
        } else {
            let Some(record) = d.frozen.get_mut(rec - 1) else {
                return false;
            };
            if record.collapsed_files.is_empty() {
                return false;
            }
            record.collapsed_files.clear();
        }
        self.rebuild_dock_rows();
        true
    }

    /// 滚动列表，让第 `index` 行进入可见范围。
    pub(crate) fn scroll_dock_row_into_view(&mut self, index: usize) {
        if !self.search_records_list() {
            return;
        }
        let list = self.shown_list().list;
        let d = &mut self.search_dialog;
        let max = (d.dock_rows.len() as f32 * PICKER_ROW - list.h).max(0.0);
        let top = index as f32 * PICKER_ROW;
        if top < d.scroll {
            d.scroll = top;
        } else if top + PICKER_ROW > d.scroll + list.h {
            d.scroll = top + PICKER_ROW - list.h;
        }
        d.scroll = d.scroll.clamp(0.0, max);
    }

    /// 光标所在的那一行。
    fn current_dock_row(&self) -> Option<DockRow> {
        (self
            .search_dialog
            .dock_rows
            .get(self.search_dialog.dock_cursor))
        .copied()
    }

    /// 打开匹配行 `row` 里的那处匹配：按行取它自己的 Place 与长度，冻结记录、活动记录走同一套，
    /// 不再转调按 `d.selected` 打开的 [`App::search_dialog_accept`]（光标行与 `selected` 可能分叉）。
    ///
    /// `F4` / `⇧F4` 在记录列表里跳转时也走这里（见 [`App::records_next_result`]）。
    pub(in crate::app) fn open_dock_match(&mut self, row: DockRow) {
        let DockRow::Match(rec, ..) = row else {
            return;
        };
        // 活动记录列出的还是上一次的结果时不打开，与 `search_dialog_accept` 相同；冻结记录是
        // 快照，不受淡显影响。
        if rec == 0 && self.search_dialog.stale {
            return;
        }
        let Some(place) = self.search_dialog.row_place(row).cloned() else {
            return;
        };
        let len = self.search_dialog.row_len(row).unwrap_or(0);
        let (path, line, col) = (place.path, place.line, place.col.unwrap_or(0));
        self.open_search_place(&path, line, col, len);
    }

    /// `←`：展开着的记录、文件先折叠，已经折叠（或是匹配行）时把光标移到它所在的文件、上一级记录。
    fn fold_dock_left(&mut self, row: DockRow) {
        if !matches!(row, DockRow::Match(..)) && !self.search_dialog.record_or_file_collapsed(row) {
            return self.set_dock_fold(row, true);
        }
        let parent = match row {
            DockRow::Match(rec, index, _) => DockRow::File(rec, index),
            DockRow::File(rec, ..) => DockRow::Record(rec),
            DockRow::Record(_) => return self.request_redraw(),
        };
        if let Some(index) = self.dock_row_index(parent) {
            self.set_dock_cursor(index);
        }
        self.request_redraw();
    }

    /// `→`：折叠着的记录、文件先展开，展开着时把光标进到它的第一处匹配（没有时不动）。
    fn fold_dock_right(&mut self, row: DockRow) {
        if !matches!(row, DockRow::Match(..)) && self.search_dialog.record_or_file_collapsed(row) {
            self.set_dock_fold(row, false);
        } else if let Some(index) = self.dock_first_match(row) {
            self.set_dock_cursor(index);
        } else {
            // 记录展开着但文件层全折叠时先展开再进（同 `accept_dock_row`，免得 `→` 是死键）。
            self.expand_record_files(row);
        }
        self.request_redraw();
    }

    /// 把 `row` 对应的记录或文件设为折叠（`collapsed` 为 `false` 时展开）并重建可见行。
    fn set_dock_fold(&mut self, row: DockRow, collapsed: bool) {
        match row {
            DockRow::Record(rec) => {
                let d = &mut self.search_dialog;
                if rec == 0 {
                    d.active_collapsed = collapsed;
                } else if let Some(record) = d.frozen.get_mut(rec - 1) {
                    record.collapsed = collapsed;
                } else {
                    return;
                }
            }
            DockRow::File(rec, index) => {
                let Some(file) = self.search_dialog.dock_file(rec, index) else {
                    return;
                };
                let path = file.path.clone();
                let d = &mut self.search_dialog;
                if rec == 0 {
                    if collapsed {
                        d.active_collapsed_files.insert(path);
                    } else {
                        d.active_collapsed_files.remove(&path);
                    }
                } else if let Some(record) = d.frozen.get_mut(rec - 1) {
                    if collapsed {
                        record.collapsed_files.insert(path);
                    } else {
                        record.collapsed_files.remove(&path);
                    }
                }
            }
            DockRow::Match(..) => return,
        }
        // 折叠只删掉被折叠的那层下面的行，光标所在行的下标不变。
        self.rebuild_dock_rows();
        self.request_redraw();
    }

    /// 返回 `row` 在 `dock_rows` 中的序号。
    fn dock_row_index(&self, row: DockRow) -> Option<usize> {
        (self.search_dialog.dock_rows.iter()).position(|&other| other == row)
    }

    /// 返回 `row` 下面第一处匹配所在行的序号；折叠着或没有匹配时为 `None`。
    fn dock_first_match(&self, row: DockRow) -> Option<usize> {
        let (rec, file) = match row {
            DockRow::Record(rec) => (rec, None),
            DockRow::File(rec, index) => (rec, Some(index)),
            DockRow::Match(..) => return None,
        };
        let rows = &self.search_dialog.dock_rows;
        let start = rows.iter().position(|&other| other == row)? + 1;
        (rows.iter().enumerate().skip(start))
            .find(|(_, other)| match other {
                DockRow::Match(mrec, mfile, _) => {
                    *mrec == rec && file.is_none_or(|index| *mfile == index)
                }
                _ => false,
            })
            .map(|(index, _)| index)
    }
}

impl SearchDialog {
    /// 记录行或文件行是否折叠（匹配行总不算折叠）。
    pub(crate) fn record_or_file_collapsed(&self, row: DockRow) -> bool {
        match row {
            DockRow::Record(rec) => self.record_collapsed(rec),
            DockRow::File(..) => self.file_collapsed(row),
            DockRow::Match(..) => false,
        }
    }
}

/// 按稳定键在可见行里找回选中的匹配行（[`SearchDialog::record_selected`]）。
///
/// 先按记录号定位到那一条记录的行段，只在段内比对；比对时先比行号（整数比较，几乎全部在这里
/// 就否掉了）再比路径——原先逐行比路径，选中停在两万行的活动记录里时要两万次路径比较
/// （HIGH-1(d)）。语义与原先的全表线扫完全一致：取第一条 `rec`、路径与行号都对得上的匹配行。
fn find_selected_row(d: &SearchDialog, sel: &RecordSel) -> Option<usize> {
    let rows = &d.dock_rows;
    let start =
        (rows.iter()).position(|&row| matches!(row, DockRow::Record(rec) if rec == sel.rec))?;
    for (index, &row) in rows.iter().enumerate().skip(start + 1) {
        match row {
            // 走出了这条记录（或走到末尾）：这一处不在可见行里。
            DockRow::Record(rec) => {
                if rec != sel.rec {
                    return None;
                }
            }
            DockRow::Match(rec, ..) if rec == sel.rec => {
                if let Some(place) = d.row_place(row)
                    && place.line == sel.line
                    && place.path == sel.path
                {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// 把一段里各匹配行的合并高亮摊成与行对齐的一串（没有合并的行是空 vec，见
/// [`SearchDialog::dock_row_marks`]）。
fn align_row_marks(
    rows: &[DockRow],
    marks: &HashMap<(usize, usize), Vec<std::ops::Range<usize>>>,
) -> Vec<Vec<std::ops::Range<usize>>> {
    (rows.iter())
        .map(|&row| match row {
            DockRow::Match(rec, _, m) => marks.get(&(rec, m)).cloned().unwrap_or_default(),
            _ => Vec::new(),
        })
        .collect()
}

/// 把引擎的一段结果转成冻结记录的条目与各处匹配的长度，转换方式与 `sync_search_dialog` 相同。
///
/// 冻结时不在界面线程调它：快照共享出去后由后台线程预热转换，冷着的锁由
/// [`SearchRecord::places`] 现转（MED-6）。
fn convert_results(results: &[FileResult], places: &mut Vec<Place>, lens: &mut Vec<usize>) {
    for file in results {
        for found in &file.matches {
            let start = found.preview[..found.highlight.start].chars().count();
            let len = found.preview[found.highlight.clone()].chars().count();
            places.push(Place {
                path: file.path.clone(),
                relative: file.relative.clone(),
                line: found.line,
                col: Some(found.cols.start),
                protocol_range: None,
                preview: found.preview.clone(),
                marks: std::iter::once(start..start + len).collect(),
            });
            lens.push(found.cols.len());
        }
    }
}

/// 每个文件在按匹配摊平后的起始下标（与 `results` 等长）；绘制按摊平下标二分到文件
/// （见 [`SearchDialog::row_draw`]）。
fn recount_starts(results: &[FileResult]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(results.len());
    let mut at = 0;
    for file in results {
        starts.push(at);
        at += file.matches.len();
    }
    starts
}

/// 按连续同路径把引擎结果的文件分组：下标是按匹配摊平后的序号，与 [`convert_results`] 的
/// 摊平顺序一致（每个文件一段；相邻同路径的文件合进同一组）。路径与显示路径每个文件只克隆
/// 一次（MED-6）。
fn group_from_results(results: &[FileResult]) -> Vec<FileGroup> {
    let mut groups: Vec<FileGroup> = Vec::with_capacity(results.len());
    let mut at = 0;
    for file in results {
        let next = at + file.matches.len();
        match groups.last_mut() {
            Some((last, _, indexes)) if *last == file.path => indexes.extend(at..next),
            _ => groups.push((
                file.path.clone(),
                file.relative.clone(),
                (at..next).collect(),
            )),
        }
        at = next;
    }
    groups
}

/// 按连续同路径分组，返回（完整路径，显示用的路径，各匹配在记录中的序号）。吃借用，路径与
/// 显示路径只在每组第一处克隆一次，不再为每处匹配先复制一份（MED-6）。
fn group_by_path(places: &[Place]) -> Vec<FileGroup> {
    let mut groups: Vec<FileGroup> = Vec::new();
    for (i, place) in places.iter().enumerate() {
        match groups.last_mut() {
            Some((last, _, indexes)) if *last == place.path => indexes.push(i),
            _ => groups.push((place.path.clone(), place.relative.clone(), vec![i])),
        }
    }
    groups
}

/// 「同一行只显示一条」的摊平层去重：每个文件组里按 (path, line) 只留每行的第一处匹配（下标
/// 不变，行号由 `line_at` 按下标给出，取不到时该处不参与去重），并把同行其余命中的高亮区间并进
/// 保留的那处——返回（去重后的组，保留的下标 → 合并后的高亮）；没有同行重复的下标不出现在表
/// 里，绘制退回 `Place` 自己的 `marks`（N++ 是把后续命中的区间 push 进前一条 marking，
/// FindReplaceDlg.cpp:6046-6074）。引擎与快照都不动，开关关着时这里不会被调用。
fn dedup_groups(
    groups: &[FileGroup],
    line_at: &dyn Fn(usize) -> Option<usize>,
    marks_at: &dyn Fn(usize) -> Vec<std::ops::Range<usize>>,
) -> (Vec<FileGroup>, HashMap<usize, Vec<std::ops::Range<usize>>>) {
    let mut out = Vec::with_capacity(groups.len());
    let mut merged: HashMap<usize, Vec<std::ops::Range<usize>>> = HashMap::new();
    for (path, relative, indexes) in groups {
        // 行号 → 这一行保留的下标；同行第二处起并进它。
        let mut kept_at: HashMap<usize, usize> = HashMap::new();
        let mut kept = Vec::new();
        for &m in indexes {
            match line_at(m) {
                Some(line) if kept_at.contains_key(&line) => {
                    let first = kept_at[&line];
                    (merged.entry(first))
                        .or_insert_with(|| marks_at(first))
                        .extend(marks_at(m));
                }
                Some(line) => {
                    kept_at.insert(line, m);
                    kept.push(m);
                }
                // 行号取不到：不参与去重，原样留着。
                None => kept.push(m),
            }
        }
        out.push((path.clone(), relative.clone(), kept));
    }
    (out, merged)
}

/// 活动记录里与 `place` 同一处匹配在引擎结果中的下标（按路径找文件、按行号与起始列对齐，三者
/// 与 `sync_search_dialog` 的转换一一对应）；不在时为 `None`。
fn engine_match_index(engine: &ProjectSearch, place: &Place) -> Option<usize> {
    let file = (engine.results.iter()).find(|file| file.path == place.path)?;
    let col = place.col?;
    (file.matches.iter()).position(|found| found.line == place.line && found.cols.start == col)
}

/// 把一条记录插到 `frozen` 的最前面并执行上限：条数超过 [`MAX_FROZEN`] 丢最旧的一条，匹配
/// 总数超过 [`MAX_FROZEN_PLACES`] 时同样从最旧的开始丢（内存有上界）。
///
/// 预算在插入前算好（MED-6）：先按「已有的 + 新的一条」把最旧的丢到限额内（至少留一条，单条
/// 自己超预算时旧的全丢、只留它），再插到最前面——与插入后再回头摘的顺序、结果一致。
fn push_frozen(d: &mut SearchDialog, record: SearchRecord) {
    let mut total: usize = (d.frozen.iter())
        .map(|record| record.matches)
        .sum::<usize>()
        + record.matches;
    if d.frozen.len() + 1 > MAX_FROZEN {
        d.frozen.pop();
    }
    while !d.frozen.is_empty() && total > MAX_FROZEN_PLACES {
        total -= d.frozen.last().map_or(0, |record| record.matches);
        d.frozen.pop();
    }
    d.frozen.insert(0, record);
}

/// 把一条记录的行追加到 `rows`：先记录行，折叠时到此为止，否则是它的文件行与匹配行。
///
/// 文件信息 `files` 是这一条记录自己的那一份（活动记录的在 [`SearchDialog::dock_files`] 下标 0，
/// 冻结记录的存进 [`SearchDialog::dock_files_frozen`]），不管折叠与否都填上：记录标题行的文件数
/// 按它算（见 [`SearchDialog::record_head`]），折叠时只是没有文件行引用它们。
fn push_record(
    rows: &mut Vec<DockRow>,
    files: &mut Vec<DockFile>,
    rec: usize,
    groups: &[FileGroup],
    collapsed: bool,
    collapsed_files: &HashSet<PathBuf>,
) {
    for (path, relative, matches) in groups.iter() {
        files.push(DockFile {
            path: path.clone(),
            relative: relative.clone(),
            matches: matches.len(),
        });
    }
    rows.push(DockRow::Record(rec));
    if collapsed {
        return;
    }
    for (index, (path, _, matches)) in groups.iter().enumerate() {
        rows.push(DockRow::File(rec, index));
        if collapsed_files.contains(path) {
            continue;
        }
        rows.extend(matches.iter().map(|&m| DockRow::Match(rec, index, m)));
    }
}

/// 从活动记录里删掉 `positions`（`hits` 中的下标，升序传入、从后往前删）：`places`、`lens` 与
/// `hits` 同步删，平铺选中跟着挪到还存在的条目上。`hits` 记录 `places` 的下标、两者一一对应
/// （见 `sync_search_dialog`），删完下标关系保持不变。只在 stale 窗口里用（列出的还是上一批
/// 结果、引擎里是新查询，删不动引擎，见 [`App::delete_dock_row`]）。
fn remove_active_hits(d: &mut SearchDialog, mut positions: Vec<usize>) {
    positions.sort_unstable();
    for &i in positions.iter().rev() {
        let Some(old) = d.hits.get(i).copied() else {
            continue;
        };
        d.hits.remove(i);
        if let Some(places) = d.places.as_mut()
            && old < places.items.len()
        {
            places.items.remove(old);
        }
        if old < d.lens.len() {
            d.lens.remove(old);
        }
        for hit in &mut d.hits {
            if *hit > old {
                *hit -= 1;
            }
        }
        if d.selected > old {
            d.selected -= 1;
        }
    }
    // 删掉的正是选中的那条时停到挪上来的那一条上，越界（删的是末尾）时夹回最后一条。
    let last = d
        .places
        .as_ref()
        .map_or(0, |places| places.items.len().saturating_sub(1));
    d.selected = d.selected.min(last);
}
