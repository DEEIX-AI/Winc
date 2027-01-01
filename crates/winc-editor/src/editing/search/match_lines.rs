//! 「只显示匹配的行」使用的全文件命中行位图：按块按需分配，不受匹配窗口上限限制。

/// 每块的行数（行）：4096 行 = 64 个 `u64`，每块 512 字节。
const CHUNK_LINES: usize = 4096;
const CHUNK_WORDS: usize = CHUNK_LINES / 64;

/// 全文件命中行的紧凑位图。
///
/// `Search::matches` 只保存前 `MAX_MATCHES` 处匹配，而「只显示匹配的行」需要覆盖整篇文档；
/// 此处按行号置位，与查找同一趟扫描增量记录，内存约为已扫行数 / 8 字节。
#[derive(Debug, Clone, Default)]
pub struct MatchLines {
    /// 按块存储的位图，只在首次置位该块的行时分配。
    chunks: Vec<Option<Box<[u64; CHUNK_WORDS]>>>,
    /// 已命中的行数。
    count: usize,
    /// 每次新增命中行或清空时递增，供界面判断筛选结果是否变化。
    revision: u64,
}

impl MatchLines {
    /// 标记 `line` 行命中，返回是否是首次标记。
    pub fn set(&mut self, line: usize) -> bool {
        let chunk = line / CHUNK_LINES;
        let bit = line % CHUNK_LINES;
        if self.chunks.len() <= chunk {
            self.chunks.resize_with(chunk + 1, || None);
        }
        let words = self.chunks[chunk].get_or_insert_with(|| Box::new([0; CHUNK_WORDS]));
        let (word, offset) = (bit / 64, bit % 64);
        let mask = 1u64 << offset;
        if words[word] & mask != 0 {
            return false;
        }
        words[word] |= mask;
        self.count += 1;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// `line` 行是否命中。
    pub fn is_set(&self, line: usize) -> bool {
        let chunk = line / CHUNK_LINES;
        let bit = line % CHUNK_LINES;
        self.chunks
            .get(chunk)
            .and_then(Option::as_ref)
            .is_some_and(|words| words[bit / 64] & (1u64 << (bit % 64)) != 0)
    }

    /// 已命中的行数。
    pub fn count(&self) -> usize {
        self.count
    }

    /// 命中行的版本号。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// 清空全部命中行。
    pub fn clear(&mut self) {
        if !self.chunks.is_empty() || self.count != 0 {
            self.revision = self.revision.wrapping_add(1);
        }
        self.chunks.clear();
        self.count = 0;
    }

    /// 清除 `from` 行及之后的命中行：文档前 `from` 行未变时可以复用之前的命中行。
    pub fn clear_from(&mut self, from: usize) {
        if from == 0 {
            self.clear();
            return;
        }
        let (chunk, bit) = (from / CHUNK_LINES, from % CHUNK_LINES);
        let Some(chunks) = self.chunks.get_mut(..=chunk) else {
            return;
        };
        let (word, offset) = (bit / 64, bit % 64);
        let mut removed = 0;
        if let Some(words) = chunks[chunk].as_mut() {
            let mask = u64::MAX << offset;
            removed += (words[word] & mask).count_ones() as usize;
            words[word] &= !mask;
            for w in &mut words[word + 1..] {
                removed += w.count_ones() as usize;
                *w = 0;
            }
        }
        for words in &mut self.chunks[chunk + 1..] {
            if let Some(words) = words.as_mut() {
                removed += words.iter().map(|w| w.count_ones() as usize).sum::<usize>();
                words.fill(0);
            }
        }
        if removed != 0 {
            self.count -= removed;
            self.revision = self.revision.wrapping_add(1);
        }
        self.chunks.truncate(chunk + 1);
    }

    /// 把 `[from, end)` 内未命中的行写成连续区间追加到 `out`，并与已有末段合并。
    ///
    /// 调用方按 `from` 递增传入，使整篇筛选可以分片增量构建；只遍历 `[from, end)` 覆盖的字。
    pub fn hidden_spans(&self, from: usize, end: usize, out: &mut Vec<(usize, usize)>) {
        let mut line = from;
        while line < end {
            let chunk = line / CHUNK_LINES;
            let bit = line % CHUNK_LINES;
            let (word, shift) = (bit / 64, bit % 64);
            let bits = self
                .chunks
                .get(chunk)
                .and_then(Option::as_ref)
                .map_or(0, |words| words[word]);
            let take = (64 - shift).min(end - line);
            let hidden = (!bits) & ((u64::MAX >> (64 - take)) << shift);
            let mut offset = 0;
            while offset < take {
                let rest = hidden >> (shift + offset);
                if rest & 1 == 0 {
                    offset += 1;
                    continue;
                }
                let run = rest.trailing_ones() as usize;
                push_span(out, line + offset, line + offset + run - 1);
                offset += run;
            }
            line += take;
        }
    }
}

/// 把不显示区间 `(a, b)` 追加到 `out`，与相邻的末段合并。
fn push_span(out: &mut Vec<(usize, usize)>, a: usize, b: usize) {
    if let Some(last) = out.last_mut()
        && a <= last.1.saturating_add(1)
    {
        last.1 = last.1.max(b);
    } else {
        out.push((a, b));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_cover_all_unset_lines_across_chunks() {
        let mut mask = MatchLines::default();
        mask.set(3);
        mask.set(4096);
        mask.set(8192 + 63);
        let mut spans = Vec::new();
        for from in (0..9000).step_by(1000) {
            mask.hidden_spans(from, (from + 1000).min(9000), &mut spans);
        }
        assert_eq!(spans, &[(0, 2), (4, 4095), (4097, 8254), (8256, 8999)]);
        assert_eq!(mask.count(), 3);
        mask.clear_from(4096);
        assert_eq!(mask.count(), 1);
        assert!(mask.is_set(3) && !mask.is_set(4096));
    }
}
