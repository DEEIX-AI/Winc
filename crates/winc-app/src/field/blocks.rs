//! 文字中的块：内容仍是普通文字，移动光标、选择和删除时作为一个整体。

use std::ops::Range;
use std::sync::Arc;

use super::TextField;

/// 输入框中作为整体编辑的一段文字。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Block {
    /// 块的文字，在输入框中每次出现都是一个块。
    pub text: String,
    /// 悬停提示，没有时为 `None`。
    pub tip: Option<Arc<str>>,
}

/// 各个块和它们在当前文字中出现的位置。
#[derive(Debug, Clone, Default)]
pub(super) struct Blocks {
    list: Arc<[Block]>,
    /// 各处出现的字节范围和块的下标，按位置排列，互不重叠。
    found: Vec<(Range<usize>, usize)>,
}

impl Blocks {
    /// 在 `text` 中重新查找各个块。同一位置有多个块符合时取最长的。
    pub(super) fn find(&mut self, text: &str) {
        self.found.clear();
        for (i, block) in self.list.iter().enumerate() {
            let places = text.match_indices(&block.text);
            (self.found).extend(places.map(|(at, name)| (at..at + name.len(), i)));
        }
        (self.found).sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
        let mut end = 0;
        self.found.retain(|(range, _)| {
            let kept = range.start >= end;
            if kept {
                end = range.end;
            }
            kept
        });
    }

    /// 起点不晚于 `pos`、终点在其后的块。
    fn at(&self, pos: usize) -> Option<&(Range<usize>, usize)> {
        let next = self.found.partition_point(|(range, _)| range.end <= pos);
        self.found.get(next).filter(|(range, _)| range.start <= pos)
    }
}

impl TextField {
    /// 换成另一组块，光标不留在块的内部。
    pub(crate) fn set_blocks(&mut self, list: &Arc<[Block]>) {
        for a in &mut self.alternatives {
            a.field.set_blocks(list);
        }
        self.blocks.list = Arc::clone(list);
        self.blocks.find(&self.text);
        self.leave_blocks();
    }

    /// 包含 `pos` 处字符的块的字节范围和提示。
    pub(crate) fn block_at(&self, pos: usize) -> Option<(Range<usize>, Option<&Arc<str>>)> {
        let (range, i) = self.blocks.at(pos)?;
        Some((range.clone(), self.blocks.list[*i].tip.as_ref()))
    }

    /// 与字节范围 `shown` 相交的各个块的范围。
    pub(crate) fn blocks_in(&self, shown: Range<usize>) -> impl Iterator<Item = Range<usize>> {
        let found = &self.blocks.found;
        let first = found.partition_point(|(range, _)| range.end <= shown.start);
        (found[first..].iter())
            .map(|(range, _)| range.clone())
            .take_while(move |range| range.start < shown.end)
    }

    /// `pos` 在块的内部时返回块的一端：`forward` 指定方向，没有方向时取较近的一端。
    pub(super) fn outside_block(&self, pos: usize, forward: Option<bool>) -> usize {
        match self.blocks.at(pos) {
            Some((range, _)) if range.start < pos => {
                let forward = forward.unwrap_or(range.end - pos < pos - range.start);
                if forward { range.end } else { range.start }
            }
            _ => pos,
        }
    }

    /// 把留在块内部的光标和选区另一端移到较近的一端。
    pub(super) fn leave_blocks(&mut self) {
        self.caret = self.outside_block(self.caret, None);
        self.anchor = self.outside_block(self.anchor, None);
    }
}
