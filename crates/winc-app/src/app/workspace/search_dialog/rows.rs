//! 在后台分析未打开文件的搜索结果行。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use winc_core::Lines;
use winc_editor::Document;
use winc_syntax::Token;

use crate::app::editor::definition::Place;
use crate::app::{App, PICKER_ROW, UserEvent};

/// 后台已分析的文件及其查询代次。
type Done = (u64, PathBuf, Option<Vec<(usize, RowTokens)>>);

/// 语言还没编译好（推算返回 `None`）后重派的退避基数：首次等它，之后每次翻倍、封顶 8s（见
/// [`RowStates::received`]）。重派要整读一遍文件，所以既要离开每 100ms 一次的节奏，又不能像
/// 写死空表那样把语言就绪后的着色丢掉（MED-4 的两条要求都满足）。
const RETRY_DELAY: Duration = Duration::from_millis(500);
/// 同一个文件在一次查询里最多重派几次（连同首次共读 `MAX_ROW_STATE_RETRIES + 1` 遍文件）：
/// 到顶还取不到着色就按空表定稿，之后不再派发。
const MAX_ROW_STATE_RETRIES: u32 = 8;

/// 搜索结果所用的原文着色范围。
pub(crate) struct RowTokens {
    pub(crate) indent: usize,
    pub(crate) tokens: Vec<Token>,
}

/// 搜索结果的着色数据及其后台任务。
pub(crate) struct RowStates {
    /// 各文件已分析的着色范围。
    states: HashMap<PathBuf, HashMap<usize, RowTokens>>,
    /// 已交给后台、尚未送回的文件。
    pending: HashSet<PathBuf>,
    /// 推算返回 `None`（语言还在编译）的文件：已安排的重试次数与到点时刻，见
    /// [`RowStates::received`]；到顶定稿后从这里删掉。
    retry: HashMap<PathBuf, (u32, Instant)>,
    /// 查询的代次：换了查询后加 1，之前交给后台的结果送回时丢弃。
    generation: u64,
    sender: mpsc::Sender<Done>,
    receiver: mpsc::Receiver<Done>,
}

impl Default for RowStates {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            states: HashMap::new(),
            pending: HashSet::new(),
            retry: HashMap::new(),
            generation: 0,
            sender,
            receiver,
        }
    }
}

impl RowStates {
    /// 换了查询：丢掉推算好的状态，之后送回的旧结果不再采用。
    pub(super) fn reset(&mut self) {
        self.states.clear();
        self.pending.clear();
        self.retry.clear();
        self.generation += 1;
    }

    /// 返回 `path` 第 `line` 行的着色范围。
    pub(crate) fn tokens(&self, path: &Path, line: usize) -> Option<&RowTokens> {
        self.states.get(path)?.get(&line)
    }

    /// 收下后台送回的推算结果（代次由调用方核对，见 [`App::advance_row_states`]）。
    ///
    /// 送回 `None`（语言还在编译、高亮暂不可用）时也写一张空表：`pending` 已经移除，不写的话
    /// 下一帧判为「没推算过」又派发一次，语言就绪前每 100ms 白读一遍整文件（MED-4）。但空表
    /// 若永久占位，语言编译完成后这次查询里就再也拿不回着色（原先靠下一帧重派、语言就绪后补
    /// 上），所以空表只占到退避到点：到点重派一次，成功就换成真表，连试到顶才按空表定稿。空表
    /// 与缺项取不到着色的结果相同，绘制不变；换查询时 `reset` 一并清掉。
    fn received(&mut self, path: PathBuf, lines: Option<Vec<(usize, RowTokens)>>, now: Instant) {
        self.pending.remove(&path);
        if let Some(lines) = lines {
            self.states
                .insert(path.clone(), lines.into_iter().collect());
            self.retry.remove(&path);
            return;
        }
        self.states.insert(path.clone(), HashMap::new());
        let attempt = self.retry.get(&path).map_or(0, |&(done, _)| done + 1);
        if attempt < MAX_ROW_STATE_RETRIES {
            // 首次 500ms，之后 1s、2s、4s，再往后封顶 8s。
            let wait = RETRY_DELAY.saturating_mul(1 << attempt.min(4));
            self.retry.insert(path, (attempt, now + wait));
        } else {
            self.retry.remove(&path);
        }
    }

    /// `path` 还要不要交给后台推算：没推算过就派，正在推算或已经算好时不派；空表占位的（语言
    /// 还没就绪）只在退避到点后重派（MED-4）。
    fn wants_dispatch(&self, path: &Path, now: Instant) -> bool {
        if self.pending.contains(path) {
            return false;
        }
        if !self.states.contains_key(path) {
            return true;
        }
        self.retry.get(path).is_some_and(|&(_, due)| now >= due)
    }
}

impl App {
    /// 每帧调用：收下后台推算好的状态；列表中看得到的行属于没有打开、也还没推算过的文件时，交给
    /// 后台推算该文件中列出的各行。属于已打开的文件、文档尚未推算到时，由文档接着推算。
    pub(super) fn advance_row_states(&mut self, list_h: f32) {
        let rows = &mut self.search_dialog.rows;
        let mut received = false;
        let now = Instant::now();
        while let Ok((generation, path, lines)) = rows.receiver.try_recv() {
            if generation == rows.generation {
                rows.received(path, lines, now);
                received = true;
            }
        }
        if received {
            self.request_redraw();
        }

        // 记录模式的匹配行只画纯色的三段文本（见 `draw_record_match_row`），用不上着色数据，
        // 不派发后台任务；切回平铺列表时按下面原来的路径收集。
        if self.search_records_list() {
            return;
        }

        // 平铺列表中看得到的几条。
        let d = &self.search_dialog;
        let first = (d.scroll / PICKER_ROW).max(0.0) as usize;
        let shown = (list_h / PICKER_ROW).ceil() as usize + 1;
        // 可见条目带着它在 `places.items` 里的下标：找出一个路径的行号时从这个下标向两侧扩到
        // 路径边界（见 `path_line_jobs`），不必对每个新路径全表扫一遍。
        let mut visible: Vec<(usize, PathBuf, usize)> = Vec::new();
        let Some(places) = &d.places else {
            return;
        };
        for &index in d.hits.iter().skip(first).take(shown) {
            if let Some(place) = places.items.get(index) {
                visible.push((index, place.path.clone(), place.line));
            }
        }
        let (mut wanted, mut opened): (Vec<PathBuf>, Vec<(PathBuf, usize)>) = Default::default();
        for (_, path, line) in &visible {
            let open = (self.editor.documents.iter()).find(|doc| doc.path.as_ref() == Some(path));
            if open.is_some() {
                opened.push((path.clone(), *line));
                continue;
            }
            if d.rows.wants_dispatch(path, now) && !wanted.contains(path) {
                wanted.push(path.clone());
            }
        }
        // 收每个新路径的行号：见 `path_line_jobs`（MED-4 的邻接扩展与 pinned 整表扫都在里面）。
        let jobs = path_line_jobs(&places.items, &visible, d.pinned.is_some(), wanted);
        // 文档从推算到的位置接着推算并缓存；一次用完预算时留到下一帧，每帧的耗时有上限。
        for (path, line) in opened {
            let open =
                (self.editor.documents.iter_mut()).find(|doc| doc.path.as_ref() == Some(&path));
            if open.is_some_and(|doc| !doc.prepare_highlight(line)) {
                self.request_redraw();
                break;
            }
        }
        for (path, lines) in jobs {
            let rows = &mut self.search_dialog.rows;
            rows.pending.insert(path.clone());
            let (sender, generation) = (rows.sender.clone(), rows.generation);
            let proxy = self.link.proxy.clone();
            winc_editor::background::spawn(move || {
                let states = row_states(&path, &lines);
                if sender.send((generation, path, states)).is_ok()
                    && let Some(proxy) = proxy
                {
                    let _ = proxy.send_event(UserEvent::Searched);
                }
            });
        }
    }
}

/// 收 `wanted` 里每个路径在列出条目中的行号（排序去重），供后台按行推算着色。
///
/// 列出的查找结果按路径连续存放（`sync_search_dialog` 逐文件摊入，一个文件一段），从任一可见
/// 条目向两侧扩到路径边界即可，代价只与该路径的条数有关——原先对每个新路径扫整张表，首帧或新
/// 文件滚入时是 O(可见路径 × 全部条数)，2 万条约 11ms（MED-4）。放进面板的条目（书签、用法
/// 等）不保证按路径连续，`pinned` 时仍走整表扫。
fn path_line_jobs(
    items: &[Place],
    visible: &[(usize, PathBuf, usize)],
    pinned: bool,
    wanted: Vec<PathBuf>,
) -> Vec<(PathBuf, Vec<usize>)> {
    (wanted.into_iter())
        .filter_map(|path| {
            if pinned {
                let lines: Vec<usize> = (items.iter())
                    .filter(|place| place.path == path)
                    .map(|place| place.line)
                    .collect();
                return Some((path, lines));
            }
            // `visible` 的首分量是条目在 `items` 里的下标：从它向两侧扩到路径边界。
            let at = (visible.iter()).find(|(_, p, _)| *p == path)?.0;
            let mut start = at;
            while start > 0 && items[start - 1].path == path {
                start -= 1;
            }
            let mut end = at;
            while end + 1 < items.len() && items[end + 1].path == path {
                end += 1;
            }
            let lines: Vec<usize> = (items[start..=end].iter()).map(|p| p.line).collect();
            Some((path, lines))
        })
        .map(|(path, mut lines)| {
            lines.sort_unstable();
            lines.dedup();
            (path, lines)
        })
        .collect()
}

/// 以与编辑区相同的方式读取文件并分析指定行。
fn row_states(path: &Path, lines: &[usize]) -> Option<Vec<(usize, RowTokens)>> {
    let Ok(mut doc) = Document::read_search_preview(path) else {
        return Some(Vec::new());
    };
    let count = doc.text().line_count();
    if let Some(&line) = lines.first().filter(|&&line| line < count)
        && !doc.prepare_highlight(line)
    {
        return None;
    }
    Some(
        lines
            .iter()
            .copied()
            .filter(|&line| line < count)
            .map(|line| {
                let indent = indent(&doc, line);
                let mut tokens = Vec::new();
                doc.highlight_tokens(line, &mut tokens);
                (line, RowTokens { indent, tokens })
            })
            .collect(),
    )
}

/// 返回行首空白的字符数，最多检查着色所需的字符。
pub(crate) fn indent(doc: &Document, line: usize) -> usize {
    doc.text()
        .line_prefix(line, winc_core::text::MAX_LINE_BYTES)
        .slice()
        .chars()
        .take_while(|c| c.is_whitespace())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(path: &str, line: usize) -> Place {
        Place {
            path: path.into(),
            relative: path.into(),
            line,
            col: Some(0),
            protocol_range: None,
            preview: String::new(),
            marks: Vec::new(),
        }
    }

    /// 整表扫的参照实现：MED-4 改造前对每个新路径就是这么收行号的。
    fn full_scan(items: &[Place], path: &Path) -> Vec<usize> {
        let mut lines: Vec<usize> = (items.iter())
            .filter(|place| place.path == path)
            .map(|place| place.line)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// 列出的查找结果按路径连续：从可见条目扩出来的行号与整表扫逐条一致，同一行的重复匹配只收
    /// 一次（MED-4 的邻接扩展不改变收集结果）。
    #[test]
    fn line_jobs_match_a_full_scan_over_grouped_results() {
        let items = vec![
            place("a.txt", 3),
            place("a.txt", 7),
            place("a.txt", 7),
            place("b.txt", 1),
            place("c.txt", 0),
        ];
        let visible = vec![
            (1, PathBuf::from("a.txt"), 7),
            (4, PathBuf::from("c.txt"), 0),
        ];
        let wanted = vec![PathBuf::from("a.txt"), PathBuf::from("c.txt")];
        let jobs = path_line_jobs(&items, &visible, false, wanted);
        assert_eq!(jobs.len(), 2);
        for (path, lines) in &jobs {
            assert_eq!(*lines, full_scan(&items, path), "{path:?} 的行号");
        }
        assert_eq!(jobs[0].1, vec![3, 7], "同一行的两处匹配只收一次行号");
    }

    /// 面板里的书签/用法不保证按路径连续：整表扫，分散在两处的同路径条目都要收进来。
    #[test]
    fn line_jobs_scan_the_whole_list_for_pinned_places() {
        let items = vec![place("a.txt", 1), place("b.txt", 2), place("a.txt", 9)];
        let visible = vec![(0, PathBuf::from("a.txt"), 1)];
        let jobs = path_line_jobs(&items, &visible, true, vec![PathBuf::from("a.txt")]);
        assert_eq!(jobs[0].1, full_scan(&items, Path::new("a.txt")));
        assert_eq!(jobs[0].1, vec![1, 9]);
    }

    fn tokens_at(line: usize) -> Vec<(usize, RowTokens)> {
        vec![(
            line,
            RowTokens {
                indent: 0,
                tokens: Vec::new(),
            },
        )]
    }

    /// 语言未就绪（推算返回 `None`）：空表占位、当次不再重派，退避到点重派一次；语言就绪后换成
    /// 真表并停止重派（MED-4 的两条要求：不每 100ms 读整文件，也不丢最终着色）。
    #[test]
    fn none_results_are_cached_but_retried_with_backoff() {
        let mut rows = RowStates::default();
        let path = PathBuf::from("late.py");
        let now = Instant::now();

        rows.pending.insert(path.clone());
        rows.received(path.clone(), None, now);
        assert!(rows.states.contains_key(&path), "None 也写一张空表占位");
        assert!(
            !rows.wants_dispatch(&path, now),
            "退避窗口里不重派：语言就绪前不再每 100ms 读整文件"
        );
        assert!(
            rows.wants_dispatch(&path, now + RETRY_DELAY),
            "退避到点后重派：语言编译完成后还能补上着色"
        );

        rows.pending.insert(path.clone());
        rows.received(path.clone(), Some(tokens_at(3)), now + RETRY_DELAY);
        assert!(rows.states[&path].contains_key(&3), "成功后换成真表");
        assert!(
            !rows.wants_dispatch(&path, now + Duration::from_secs(3600)),
            "算好之后不再派发"
        );
        assert!(rows.retry.is_empty(), "成功后清掉重试安排");
    }

    /// 连续取不到着色时重试到顶就定稿：空表留着、不再派发，单次查询里的整文件读有上限。
    #[test]
    fn retries_stop_after_the_cap() {
        let mut rows = RowStates::default();
        let path = PathBuf::from("never.py");
        let now = Instant::now();
        rows.pending.insert(path.clone());
        rows.received(path.clone(), None, now);
        for _ in 0..MAX_ROW_STATE_RETRIES {
            let due = rows.retry.get(&path).expect("还排着重试").1;
            assert!(rows.wants_dispatch(&path, due), "到点就该重派");
            rows.pending.insert(path.clone());
            rows.received(path.clone(), None, due);
        }
        assert!(rows.retry.is_empty(), "到顶后不再排重试");
        assert!(
            !rows.wants_dispatch(&path, now + Duration::from_secs(60)),
            "定稿后不再派发"
        );
    }

    /// 换查询时重试安排与空表一起丢掉，新查询重新推算。
    #[test]
    fn reset_drops_the_retry_schedule() {
        let mut rows = RowStates::default();
        let path = PathBuf::from("x.py");
        rows.pending.insert(path.clone());
        rows.received(path.clone(), None, Instant::now());
        assert!(!rows.retry.is_empty());
        rows.reset();
        assert!(rows.retry.is_empty() && rows.states.is_empty());
        assert!(
            rows.wants_dispatch(&path, Instant::now()),
            "换查询后重新推算"
        );
    }
}
