//! 十六进制视图：按需从磁盘读文件的字节，每行 [`ROW`] 个；选中一段字节，复制成十六进制或文字，
//! 也可就地改写字节并把改动写回原文件。
//!
//! 文件不读进内存：绘制时只取看得见的几行，按块读取并缓存最近用过的几块，文件多大都能滚动。
//! 未保存的改动记在字节偏移表里，撤销重做只记改动的旧值与新值。保存时只把改动的连续区间按偏移
//! 写回，不改变文件大小。文件被其他程序修改后按新的文件信息作废缓存（[`HexView::refresh`]），
//! 下次读取时重新打开文件。
//!
//! 远端的文件按块在后台取回（见 `fetch`），缺的块先空着，取回后重绘；选中的字节在后台读取后
//! 复制（[`HexView::fetch_bytes`]）。

mod fetch;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use winc_backend::fs::{Handle, Metadata, Stamp};
use winc_i18n::t;

/// 每行的字节数。
pub const ROW: u64 = 16;
/// 一次从磁盘读的字节数（64 KiB）。
const BLOCK: u64 = 64 << 10;
/// 缓存的块数，合计 4 MiB。
const KEPT: usize = 64;
/// 一次最多复制的字节数（16 MiB），与按文本打开的大文件的界限相同。
pub const COPY_LIMIT: u64 = crate::LARGE_FILE;
/// 一次最多清零的字节数（256 KiB）：未保存的改动按字节记录，过大时内存和界面都受不了。
pub const CLEAR_LIMIT: u64 = 256 << 10;
/// 远端一次按偏移写入的最大长度：比单次读取上限留出路径和帧头的余量。
const WRITE_CHUNK: usize = (1 << 20) - 4096;

/// 光标所在的栏，决定键入字符时按十六进制还是 ASCII 解释。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HexColumn {
    /// 十六进制一栏。
    #[default]
    Hex,
    /// ASCII 一栏。
    Ascii,
}

/// 十六进制栏中光标落在字节的哪一半。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Nibble {
    /// 高 4 位（左边的十六进制数字）。
    #[default]
    High,
    /// 低 4 位（右边的十六进制数字）。
    Low,
}

/// 一次编辑的差值：（偏移，旧值，新值）。
type Change = (u64, u8, u8);

/// 打开新窗口时随待读取的十六进制视图带过去的编辑与光标状态。
#[derive(Debug, Clone)]
pub(crate) struct HexState {
    edits: Vec<(u64, u8)>,
    undo: Vec<Vec<Change>>,
    redo: Vec<Vec<Change>>,
    anchor: u64,
    head: u64,
    column: HexColumn,
    nibble: Nibble,
}

/// 一个文件的十六进制视图：文件的大小、读过的块、未保存的改动和选中的字节。
pub struct HexView {
    path: PathBuf,
    /// 打开的本机文件；文件变化后清掉，下次读取时重新打开。
    file: RefCell<Option<Handle>>,
    /// 远端的文件：按块在后台取回，不用 `file`。本机的文件为 `None`。
    remote: Option<fetch::Fetcher>,
    size: u64,
    mtime: Option<Stamp>,
    /// 文件本身是否只读（含打开失败）。
    readonly: bool,
    /// 读过的块：（块号，内容），最近用过的在后。
    blocks: RefCell<Vec<(u64, Vec<u8>)>>,
    /// 尚未写回磁盘的覆写：字节偏移到新值。
    edits: BTreeMap<u64, u8>,
    /// 可撤销的编辑批次，每批记录旧值与新值。
    undo: Vec<Vec<Change>>,
    /// 可重做的编辑批次，顺序与 `undo` 相反。
    redo: Vec<Vec<Change>>,
    /// 选区开始的字节；与 `head` 相同时只选中这一个字节。
    pub anchor: u64,
    /// 光标所在的字节。
    pub head: u64,
    /// 光标所在的栏。
    pub column: HexColumn,
    /// 十六进制栏中光标落在字节的高半还是低半。
    pub nibble: Nibble,
    /// 打开文件失败的原因。
    pub error: Option<String>,
}

impl std::fmt::Debug for HexView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HexView")
            .field("size", &self.size)
            .field("anchor", &self.anchor)
            .field("head", &self.head)
            .finish_non_exhaustive()
    }
}

impl HexView {
    /// 打开文件 `path`（会访问磁盘，在后台线程上调用）；失败时视图为空，原因记在 `error` 里。
    pub fn open(path: &Path) -> HexView {
        let mut view = HexView {
            path: path.to_path_buf(),
            file: RefCell::default(),
            remote: None,
            size: 0,
            mtime: None,
            readonly: true,
            blocks: RefCell::default(),
            edits: BTreeMap::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            anchor: 0,
            head: 0,
            column: HexColumn::Hex,
            nibble: Nibble::High,
            error: None,
        };
        match winc_backend::fs::open(path, 0) {
            Ok(opened) => {
                (view.size, view.mtime) = (opened.metadata.len, opened.metadata.modified);
                view.readonly = opened.metadata.readonly;
                let handle = opened.into_handle();
                match winc_backend::is_remote(path) {
                    true => {
                        view.remote =
                            Some(fetch::Fetcher::new(handle, view.size, path.to_path_buf()))
                    }
                    false => *view.file.get_mut() = Some(handle),
                }
            }
            Err(e) => view.error = Some(e.to_string()),
        }
        view
    }

    /// 文件变成了 `metadata` 所示的样子：清空读过的块，下次读取时重新打开文件（远端的文件重新
    /// 在后台取回）；未保存的改动和选区收到新的大小以内。不访问磁盘。
    pub fn refresh(&mut self, metadata: &Metadata) {
        self.blocks.get_mut().clear();
        *self.file.get_mut() = None;
        if let Some(remote) = &self.remote {
            remote.reset(metadata.len);
        }
        (self.size, self.mtime) = (metadata.len, metadata.modified);
        self.readonly = metadata.readonly;
        self.error = None;
        self.edits.retain(|at, _| *at < metadata.len);
        self.undo.clear();
        self.redo.clear();
        let last = self.size.saturating_sub(1);
        (self.anchor, self.head) = (self.anchor.min(last), self.head.min(last));
        self.nibble = Nibble::High;
    }

    /// 文件信息 `metadata` 是否与打开时的不同：大小或修改时间变了。
    pub fn outdated(&self, metadata: &Metadata) -> bool {
        metadata.len != self.size || metadata.modified != self.mtime
    }

    /// 文件的大小（字节）。
    pub fn size(&self) -> u64 {
        self.size
    }

    /// 文件是否只读（含打开失败）。
    pub fn is_readonly(&self) -> bool {
        self.readonly
    }

    /// 打开或最近一次保存、刷新时文件的修改时间。
    pub fn mtime(&self) -> Option<Stamp> {
        self.mtime
    }

    /// 改为对应路径 `path`（文档被改名或移动后调用）：清掉打开的文件句柄与块缓存，下次读取时
    /// 按新路径重新打开；未保存的改动保留。
    pub fn set_path(&mut self, path: PathBuf) {
        if path != self.path {
            self.path = path.clone();
            *self.file.get_mut() = None;
            self.blocks.get_mut().clear();
            if let Some(remote) = &self.remote {
                remote.retarget(path);
            }
        }
    }

    /// 行数：每行 [`ROW`] 个字节，空文件也有一行。
    pub fn rows(&self) -> usize {
        usize::try_from(self.size.div_ceil(ROW))
            .unwrap_or(usize::MAX)
            .max(1)
    }

    /// 块取回后调用 `wake`（在后台线程上），界面线程据此重绘；只用于远端的文件。
    pub fn set_wake(&self, wake: impl Fn() + Send + 'static) {
        if let Some(remote) = &self.remote {
            remote.set_wake(Box::new(wake));
        }
    }

    /// 从 `start` 起最多 `len` 个字节，到文件末尾为止；读取失败时只有已读到的部分。
    ///
    /// 远端的文件只给出已取回的部分，缺的块交给后台读取，取回后调用 [`HexView::set_wake`] 设置
    /// 的回调。
    pub fn bytes(&self, start: u64, len: u64) -> Vec<u8> {
        let mut out = self.raw_bytes(start, len);
        for (offset, value) in self
            .edits
            .range(start..start.saturating_add(out.len() as u64))
        {
            out[(offset - start) as usize] = *value;
        }
        out
    }

    /// 从 `start` 起读取磁盘上的原始字节（不含未保存的改动）。
    fn raw_bytes(&self, start: u64, len: u64) -> Vec<u8> {
        if let Some(remote) = &self.remote {
            for (index, data) in remote.take_arrived() {
                self.keep(index, data);
            }
        }
        let end = start.saturating_add(len).min(self.size);
        let mut out = Vec::with_capacity(end.saturating_sub(start) as usize);
        let mut at = start;
        while at < end {
            let index = at / BLOCK;
            let took = self.with_block(index, |block| {
                let from = (at - index * BLOCK) as usize;
                let to = ((end - index * BLOCK) as usize).min(block.len());
                out.extend_from_slice(block.get(from..to).unwrap_or_default());
                to.saturating_sub(from)
            });
            match took {
                Some(n) if n > 0 => at += n as u64,
                _ => break,
            }
        }
        out
    }

    /// `range` 的字节是否都已在缓存里可读；远端缺块时会排进后台读取，本次返回 `false`。
    pub fn has_range(&self, range: Range<u64>) -> bool {
        let len = range.end.saturating_sub(range.start);
        self.raw_bytes(range.start, len).len() as u64 >= len
    }

    /// 远端文件中 `range` 的字节，在后台线程上读取后叠上未保存的改动：返回读取的任务。本机的
    /// 文件为 `None`，直接用 [`HexView::bytes`]。
    pub fn fetch_bytes(
        &self,
        range: Range<u64>,
    ) -> Option<impl FnOnce() -> io::Result<Vec<u8>> + Send + 'static> {
        let path = self.remote.as_ref()?.path();
        let patches: Vec<(u64, u8)> = self
            .edits
            .range(range.start..range.end)
            .map(|(&at, &value)| (at, value))
            .collect();
        Some(move || {
            let handle = winc_backend::fs::open(&path, 0)?.into_handle();
            let mut data = vec![0; range.end.saturating_sub(range.start) as usize];
            let n = handle.read_full(range.start, &mut data)?;
            data.truncate(n);
            overlay_patches(&mut data, range.start, &patches);
            Ok(data)
        })
    }

    /// 用第 `index` 块的内容运行 `f`：缓存里没有时从磁盘读入；读不到时返回 `None`。
    fn with_block<T>(&self, index: u64, f: impl FnOnce(&[u8]) -> T) -> Option<T> {
        let mut blocks = self.blocks.borrow_mut();
        let at = blocks.iter().position(|(i, _)| *i == index);
        if let Some(at) = at {
            let entry = blocks.remove(at);
            blocks.push(entry);
        }
        drop(blocks);
        if at.is_none() {
            let data = self.read_block(index)?;
            self.keep(index, data);
        }
        self.blocks.borrow().last().map(|(_, data)| f(data))
    }

    /// 把第 `index` 块的内容 `data` 放进缓存，作为最近用过的；缓存满时去掉最久没用的一块。
    fn keep(&self, index: u64, data: Vec<u8>) {
        let mut blocks = self.blocks.borrow_mut();
        blocks.retain(|(i, _)| *i != index);
        if blocks.len() >= KEPT {
            blocks.remove(0);
        }
        blocks.push((index, data));
    }

    /// 从磁盘读第 `index` 块；文件还没有打开时先打开。远端的文件交给后台读取，这次读不到。
    fn read_block(&self, index: u64) -> Option<Vec<u8>> {
        if let Some(remote) = &self.remote {
            remote.want(index);
            return None;
        }
        let mut file = self.file.borrow_mut();
        if file.is_none() {
            *file = Some(winc_backend::fs::open(&self.path, 0).ok()?.into_handle());
        }
        let file = file.as_ref()?;
        let start = index * BLOCK;
        let mut data = vec![0; BLOCK.min(self.size.saturating_sub(start)) as usize];
        let mut filled = 0;
        while filled < data.len() {
            match file.read_at(start + filled as u64, &mut data[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        data.truncate(filled);
        Some(data)
    }

    /// 选中的字节：从选区较小的一端到较大的一端（含）；空文件为空。
    pub fn selection(&self) -> Range<u64> {
        if self.size == 0 {
            return 0..0;
        }
        let (start, end) = (self.anchor.min(self.head), self.anchor.max(self.head));
        start..(end + 1).min(self.size)
    }

    /// 把光标移到字节 `at`（限制在文件以内）；`extend` 时保留选区的另一端，否则只选中它。
    pub fn move_to(&mut self, at: u64, extend: bool) {
        self.head = at.min(self.size.saturating_sub(1));
        self.nibble = Nibble::High;
        if !extend {
            self.anchor = self.head;
        }
    }

    /// 在十六进制栏中按半字节移动一格；`extend` 时保留选区的另一端。
    pub fn step_nibble(&mut self, forward: bool, extend: bool) {
        if self.size == 0 {
            return;
        }
        let last = self.size - 1;
        if forward {
            if self.nibble == Nibble::High {
                self.nibble = Nibble::Low;
            } else if self.head < last {
                self.head += 1;
                self.nibble = Nibble::High;
            }
        } else if self.nibble == Nibble::Low {
            self.nibble = Nibble::High;
        } else if self.head > 0 {
            self.head -= 1;
            self.nibble = Nibble::Low;
        }
        if !extend {
            self.anchor = self.head;
        }
    }

    /// 选中整个文件。
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.head = self.size.saturating_sub(1);
    }

    /// 是否有未保存的改动。
    pub fn is_dirty(&self) -> bool {
        !self.edits.is_empty()
    }

    /// 字节 `at` 此刻的值（含未保存的改动）；远端块还没取回或越界时为 `None`。
    pub fn byte_at(&self, at: u64) -> Option<u8> {
        if at >= self.size {
            return None;
        }
        if let Some(value) = self.edits.get(&at) {
            return Some(*value);
        }
        self.bytes(at, 1).first().copied()
    }

    /// 从 `at` 起按 `next` 给出的字节覆写，返回实际能读到的字节数；远端还没取回的块不计入，
    /// 改回磁盘原值的字节会从改动表中移除。
    fn apply(&mut self, at: u64, mut next: impl FnMut(u64) -> Option<u8>) -> u64 {
        let mut changes = Vec::new();
        let mut done = 0;
        let mut cursor = at;
        loop {
            let disk = self.raw_bytes(cursor, BLOCK);
            if disk.is_empty() {
                break;
            }
            let mut displayed = disk.clone();
            let end = cursor + disk.len() as u64;
            for (offset, value) in self.edits.range(cursor..end) {
                displayed[(offset - cursor) as usize] = *value;
            }
            let before = done;
            let mut exhausted = false;
            for (i, old) in displayed.iter().enumerate() {
                let offset = cursor + i as u64;
                let Some(new) = next(offset) else {
                    exhausted = true;
                    break;
                };
                done += 1;
                if new == disk[i] {
                    self.edits.remove(&offset);
                } else {
                    self.edits.insert(offset, new);
                }
                if *old != new {
                    changes.push((offset, *old, new));
                }
            }
            if exhausted || done == before || (disk.len() as u64) < BLOCK {
                break;
            }
            cursor += BLOCK;
        }
        if !changes.is_empty() {
            self.redo.clear();
            self.undo.push(changes);
        }
        done
    }

    /// 从 `at` 起覆写 `bytes` 中的字节，返回实际覆写的字节数（值未变的也算）。
    pub fn overwrite(&mut self, at: u64, bytes: &[u8]) -> u64 {
        let mut values = bytes.iter().copied();
        self.apply(at, |_| values.next())
    }

    /// 改写单个字节，记为一次撤销单元；改回磁盘原值时从改动表中移除。
    pub fn replace_byte(&mut self, at: u64, new: u8) -> bool {
        let Some(old) = self.bytes(at, 1).first().copied() else {
            return false;
        };
        let Some(disk) = self.original(at) else {
            return false;
        };
        if new == disk {
            self.edits.remove(&at);
        } else {
            self.edits.insert(at, new);
        }
        if old == new {
            return false;
        }
        self.redo.clear();
        self.undo.push(vec![(at, old, new)]);
        true
    }

    /// 磁盘上字节 `at` 的值（不含未保存的改动）；块不在缓存里时按块读取，远端还没取回时为 `None`。
    fn original(&self, at: u64) -> Option<u8> {
        let cached = self.blocks.borrow().iter().rev().find_map(|(index, data)| {
            let start = *index * BLOCK;
            (at >= start && at < start + data.len() as u64)
                .then(|| data.get((at - start) as usize).copied())
                .flatten()
        });
        if cached.is_some() {
            return cached;
        }
        let index = at / BLOCK;
        let data = self.read_block(index)?;
        data.get((at - index * BLOCK) as usize).copied()
    }

    /// 只替换 `at` 处字节的指定半字节为 `digit`（0..=15），记为一次撤销单元。
    pub fn replace_nibble(&mut self, at: u64, nibble: Nibble, digit: u8) -> bool {
        self.replace_nibbles(at, nibble, &[digit]) == 1
    }

    /// 从 `at`、`nibble` 起依次写入 `digits`，合为一次撤销单元；返回实际写入的位数。
    /// 远端还没取回的字节不改写，也不前进。
    pub fn replace_nibbles(&mut self, at: u64, nibble: Nibble, digits: &[u8]) -> u64 {
        let mut changes = Vec::new();
        let mut done = 0;
        let mut cursor = at;
        let mut half = nibble;
        for &digit in digits {
            let Some(old) = self.bytes(cursor, 1).first().copied() else {
                break;
            };
            let Some(disk) = self.original(cursor) else {
                break;
            };
            let new = match half {
                Nibble::High => (old & 0x0F) | ((digit & 0x0F) << 4),
                Nibble::Low => (old & 0xF0) | (digit & 0x0F),
            };
            if new == disk {
                self.edits.remove(&cursor);
            } else {
                self.edits.insert(cursor, new);
            }
            if old != new {
                changes.push((cursor, old, new));
            }
            done += 1;
            match half {
                Nibble::High => half = Nibble::Low,
                Nibble::Low => {
                    if cursor >= self.size.saturating_sub(1) {
                        break;
                    }
                    cursor += 1;
                    half = Nibble::High;
                }
            }
        }
        if !changes.is_empty() {
            self.redo.clear();
            self.undo.push(changes);
        }
        done
    }

    /// 只把 `at` 处字节的指定半字节清零，记为一次撤销单元。
    pub fn clear_nibble(&mut self, at: u64, nibble: Nibble) -> bool {
        let Some(old) = self.bytes(at, 1).first().copied() else {
            return false;
        };
        let new = match nibble {
            Nibble::High => old & 0x0F,
            Nibble::Low => old & 0xF0,
        };
        self.replace_byte(at, new)
    }

    /// 从选区起点起依次覆写 `bytes`，最多不超过选区长度；之后把光标放到最后覆写的下一字节。
    pub fn overwrite_selection(&mut self, bytes: &[u8]) -> u64 {
        let range = self.selection();
        let max = (range.end - range.start).min(bytes.len() as u64) as usize;
        let done = self.overwrite(range.start, &bytes[..max]);
        if done > 0 {
            self.move_to(range.start + done, false);
        }
        done
    }

    /// 把选中的字节全部清零，之后把光标放到选区起点。
    pub fn clear_selection(&mut self) -> u64 {
        let range = self.selection();
        let done = self.apply(range.start, |at| (at < range.end).then_some(0));
        if done > 0 {
            self.move_to(range.start, false);
        }
        done
    }

    /// 撤销上一次编辑。
    pub fn undo(&mut self) -> bool {
        let Some(changes) = self.undo.pop() else {
            return false;
        };
        for (at, old, _) in changes.iter().rev() {
            if *at >= self.size {
                continue;
            }
            if self.original(*at) == Some(*old) {
                self.edits.remove(at);
            } else {
                self.edits.insert(*at, *old);
            }
        }
        self.redo.push(changes);
        true
    }

    /// 重做上一次撤销的编辑。
    pub fn redo(&mut self) -> bool {
        let Some(changes) = self.redo.pop() else {
            return false;
        };
        for (at, _, new) in &changes {
            if *at >= self.size {
                continue;
            }
            if self.original(*at) == Some(*new) {
                self.edits.remove(at);
            } else {
                self.edits.insert(*at, *new);
            }
        }
        self.undo.push(changes);
        true
    }

    /// 新窗口打开同一文件时带过去的编辑与光标状态，不访问磁盘。
    pub(crate) fn snapshot_state(&self) -> HexState {
        HexState {
            edits: self.patches(),
            undo: self.undo.clone(),
            redo: self.redo.clone(),
            anchor: self.anchor,
            head: self.head,
            column: self.column,
            nibble: self.nibble,
        }
    }

    /// 换上 [`HexView::snapshot_state`] 保存的状态，收到当前文件大小以内。
    pub(crate) fn restore_state(&mut self, state: HexState) {
        self.edits = state
            .edits
            .into_iter()
            .filter(|(at, _)| *at < self.size)
            .collect();
        let trim = |batches: Vec<Vec<Change>>| -> Vec<Vec<Change>> {
            batches
                .into_iter()
                .map(|batch| {
                    batch
                        .into_iter()
                        .filter(|(at, _, _)| *at < self.size)
                        .collect()
                })
                .filter(|batch: &Vec<Change>| !batch.is_empty())
                .collect()
        };
        self.undo = trim(state.undo);
        self.redo = trim(state.redo);
        let last = self.size.saturating_sub(1);
        self.anchor = state.anchor.min(last);
        self.head = state.head.min(last);
        self.column = state.column;
        self.nibble = state.nibble;
    }

    /// 放弃全部未保存的改动（磁盘冲突时选择重新载入）。
    pub fn discard_edits(&mut self) {
        self.edits.clear();
        self.undo.clear();
        self.redo.clear();
    }

    /// 未保存的改动：（偏移，新值），按偏移升序。
    pub fn patches(&self) -> Vec<(u64, u8)> {
        self.edits.iter().map(|(&at, &value)| (at, value)).collect()
    }

    /// 后台保存完成后登记已写回的改动：`written` 是写后的文件信息；`unchanged` 为保存期间没有
    /// 新编辑时清空撤销栈。
    pub fn mark_saved_patches(
        &mut self,
        patches: &[(u64, u8)],
        written: Metadata,
        unchanged: bool,
    ) {
        if unchanged {
            for (at, value) in patches {
                if self.edits.get(at) == Some(value) {
                    self.edits.remove(at);
                }
            }
        } else {
            // 保存期间用户的最后一次显示值才是期望的结果：即使它恰好等于保存前的磁盘原值，
            // 也要作为补丁保留下来，抵消这次写回的旧快照。
            let mut latest: BTreeMap<u64, u8> = BTreeMap::new();
            for batch in self.undo.iter().rev() {
                for (at, _, new) in batch.iter().rev() {
                    if patches
                        .binary_search_by_key(at, |(offset, _)| *offset)
                        .is_ok()
                    {
                        latest.entry(*at).or_insert(*new);
                    }
                }
            }
            for (at, saved) in patches {
                match latest.get(at) {
                    Some(displayed) if *displayed != *saved => {
                        self.edits.insert(*at, *displayed);
                    }
                    Some(_) => {
                        self.edits.remove(at);
                    }
                    None if self.edits.get(at) == Some(saved) => {
                        self.edits.remove(at);
                    }
                    None => {}
                }
            }
        }
        self.sync_cache(&change_runs(patches.iter().copied()));
        (self.size, self.mtime, self.readonly) = (written.len, written.modified, written.readonly);
        if unchanged {
            self.undo.clear();
            self.redo.clear();
        }
    }

    /// 把未保存的改动按偏移写回原文件，返回写后的文件信息；不改变文件大小。
    ///
    /// # Errors
    ///
    /// 文件不可写、读取文件信息或按偏移写入失败时返回 `std::io::Error`。
    pub fn save(&mut self) -> io::Result<Metadata> {
        let patches = self.patches();
        write_patches(patches.iter().copied(), &self.path)?;
        let metadata = winc_backend::fs::metadata(&self.path)?;
        (self.size, self.mtime, self.readonly, self.error) =
            (metadata.len, metadata.modified, metadata.readonly, None);
        self.sync_cache(&change_runs(patches.iter().copied()));
        self.mark_saved();
        Ok(metadata)
    }

    fn mark_saved(&mut self) {
        self.edits.clear();
        self.undo.clear();
        self.redo.clear();
    }

    /// 把已经写回的字节同步到读过的块缓存，保存后不必重新读磁盘。
    fn sync_cache(&self, runs: &[(u64, Vec<u8>)]) {
        let mut blocks = self.blocks.borrow_mut();
        for (index, data) in blocks.iter_mut() {
            let start = *index * BLOCK;
            let end = start + data.len() as u64;
            for (offset, bytes) in runs {
                let offset = *offset;
                if offset >= end || offset + bytes.len() as u64 <= start {
                    continue;
                }
                let from = offset.max(start);
                let to = (offset + bytes.len() as u64).min(end);
                let dst = (from - start) as usize..(to - start) as usize;
                let src = (from - offset) as usize..(to - offset) as usize;
                data[dst].copy_from_slice(&bytes[src]);
            }
        }
    }
}

/// 把 `range.start` 起的读取结果 `data` 叠上这段范围内的未保存改动。
fn overlay_patches(data: &mut [u8], start: u64, patches: &[(u64, u8)]) {
    for (at, value) in patches {
        let index = (at - start) as usize;
        if index < data.len() {
            data[index] = *value;
        }
    }
}

/// 把改动按偏移写回 `path`，文件在写入期间变短时按「原文件已被修改」报错。
pub(crate) fn write_patches(
    patches: impl IntoIterator<Item = (u64, u8)>,
    path: &Path,
) -> io::Result<()> {
    write_at_runs(patches, path).map_err(|e| match e.kind() {
        io::ErrorKind::InvalidData => io::Error::other(t!("editor-original-changed")),
        _ => e,
    })
}

/// 把按偏移升序的改动合并成连续的写入区间，逐段按 [`WRITE_CHUNK`] 分块写出。
pub(crate) fn write_at_runs(
    patches: impl IntoIterator<Item = (u64, u8)>,
    path: &Path,
) -> io::Result<()> {
    for (offset, data) in change_runs(patches) {
        let mut at = offset;
        for chunk in data.chunks(WRITE_CHUNK) {
            winc_backend::fs::write_at(path, at, chunk)?;
            at += chunk.len() as u64;
        }
    }
    Ok(())
}

/// 把按偏移升序的改动合并成连续的写入区间。
pub(crate) fn change_runs(patches: impl IntoIterator<Item = (u64, u8)>) -> Vec<(u64, Vec<u8>)> {
    let mut runs: Vec<(u64, Vec<u8>)> = Vec::new();
    for (at, value) in patches {
        match runs.last_mut() {
            Some((start, data)) if at == *start + data.len() as u64 => data.push(value),
            _ => runs.push((at, vec![value])),
        }
    }
    runs
}

/// 把 `bytes` 写成十六进制：每个字节两位大写，用空格隔开（`4D 5A 90`）。
pub fn hex_text(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{b:02X}");
    }
    out
}

/// 字节 `b` 在 ASCII 一栏里的样子：可显示的 ASCII 字符照原样，其余为 `None`。
pub fn ascii(b: u8) -> Option<char> {
    (b.is_ascii_graphic() || b == b' ').then_some(char::from(b))
}

#[cfg(test)]
mod tests;
