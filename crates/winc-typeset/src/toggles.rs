//! 折叠块和高图的开合状态在重新解析之后的延续。
//!
//! 开合标识由内容得出（见 [`toggle_key`]），内容一改就是另一个标识。这里按排版的先后列出改动前后的
//! 标识，把原来的状态记到新的标识上。

use std::collections::{HashMap, HashSet};

use winc_preview::markdown::Block;

use crate::{details_id, diagram::tall_id, toggle_key};

/// 一份解析结果中各顶层块的内容哈希，以及其中各个开合标识和是否点过。
pub type Toggles = Vec<(u64, Vec<(u64, bool)>)>;

/// 按排版的先后列出 `blocks` 中的开合标识，`hashes` 是各顶层块的内容哈希。`flipped` 依次收到顶层块
/// 的序号、块中的第几个标识和标识，返回是否点过，收起的折叠块中的不再列出。
fn list(
    blocks: &[Block],
    hashes: &[u64],
    mut flipped: impl FnMut(usize, usize, u64) -> bool,
) -> Toggles {
    let mut seen = HashMap::new();
    let mut listed = Vec::with_capacity(blocks.len());
    for (i, (block, &hash)) in blocks.iter().zip(hashes).enumerate() {
        let count: &mut u32 = seen.entry(hash).or_default();
        let (repeat, mut counts, mut ids) = (*count, HashMap::new(), Vec::new());
        *count += 1;
        visit(block, &mut |base| {
            let id = toggle_key(base, repeat, &mut counts);
            let flip = flipped(i, ids.len(), id);
            ids.push((id, flip));
            flip
        });
        listed.push((hash, ids));
    }
    listed
}

/// 依次对 `block` 中排出的折叠块和图调用 `each`，参数是内容哈希，返回值为是否点过。
fn visit(block: &Block, each: &mut impl FnMut(u64) -> bool) {
    match block {
        Block::Quote(_, blocks) | Block::Footnote(_, blocks) => {
            blocks.iter().for_each(|block| visit(block, each));
        }
        Block::List(_, items) => {
            (items.iter().flat_map(|item| &item.blocks)).for_each(|block| visit(block, each));
        }
        Block::Details { open, blocks, .. } => {
            if *open != each(details_id(block)) {
                blocks.iter().for_each(|block| visit(block, each));
            }
        }
        Block::Code { lang, text, .. } if lang == "mermaid" => {
            each(tall_id(text));
        }
        _ => {}
    }
}

/// 列出 `blocks` 中的开合标识及其在 `toggled` 中的状态，供 [`carry_toggles`] 使用。
pub fn list_toggles(blocks: &[Block], hashes: &[u64], toggled: &HashSet<u64>) -> Toggles {
    list(blocks, hashes, |_, _, id| toggled.contains(&id))
}

/// 内容改为 `blocks` 之后，把改动前的状态 `old` 换到新的标识上。
///
/// 首尾内容相同的顶层块一一对应，其间的块依次对应，块中的标识也依次对应。没有对应的标识保持原样。
pub fn carry_toggles(old: &Toggles, blocks: &[Block], hashes: &[u64], toggled: &mut HashSet<u64>) {
    let same = |(was, now): &(&(u64, Vec<_>), &u64)| was.0 == **now;
    let head = old.iter().zip(hashes).take_while(same).count();
    let most = old.len().min(hashes.len()) - head;
    let tail = (old.iter().rev().zip(hashes.iter().rev()).take(most))
        .take_while(same)
        .count();
    let previous = |i: usize| {
        let at = if i >= hashes.len() - tail {
            i + old.len() - hashes.len()
        } else if i < old.len() - tail {
            i
        } else {
            return None;
        };
        old.get(at)
    };
    let mut left = Vec::new();
    let new = list(blocks, hashes, |i, nth, id| {
        match previous(i).and_then(|(_, ids)| ids.get(nth)) {
            Some(&(was, flip)) => {
                left.push(was);
                flip
            }
            None => toggled.contains(&id),
        }
    });
    for id in left {
        toggled.remove(&id);
    }
    let flipped = (new.into_iter().flat_map(|(_, ids)| ids)).filter(|&(_, flip)| flip);
    toggled.extend(flipped.map(|(id, _)| id));
}
