//! 运行清单解析并把每个问题定位到清单文字中的键或值。

use std::ops::Range;

use crate::plugin::Plugin;
use crate::plugin::issue::{Spot, Step};

use super::tree::{self, Node};
use super::{Lines, Problem};

/// 检查清单文字，返回按位置排序的问题。
///
/// 每个解析问题对应一项，位于问题所指的键或值。路径中途缺少的部分无法定位时，问题位于已找到的
/// 最深一层的开头。
pub fn check(text: &str, winc_version: &str) -> Vec<Problem> {
    let lines = Lines::new(text);
    let found = match Plugin::parse_located(text, winc_version) {
        Ok((_, found)) => found,
        Err(found) => vec![found],
    };
    let tree = tree::parse(text);
    let mut problems: Vec<Problem> = found
        .into_iter()
        .map(|found| {
            let span = locate(text, tree.as_ref(), &found.spot);
            lines.problem(span, found.error, found.message)
        })
        .collect();
    problems.sort_by_key(|problem| (problem.start, problem.end));
    problems
}

/// 返回位置在清单文字中的字节范围。
fn locate(text: &str, tree: Option<&Node>, spot: &Spot) -> Range<usize> {
    if let Some(offset) = spot.offset {
        return tree
            .and_then(|tree| key_at(tree, offset))
            .unwrap_or(offset..offset);
    }
    let Some(mut node) = tree else {
        return 0..0;
    };
    for (index, step) in spot.steps.iter().enumerate() {
        let last = index + 1 == spot.steps.len();
        node = match step {
            Step::Key(key) => {
                let Some(member) = node.member(key) else {
                    break;
                };
                match &member.value {
                    Some(value) if !(last && spot.key) => value,
                    _ => return member.key_start..member.key_end,
                }
            }
            Step::Index(at) => match node.items().and_then(|items| items.get(*at)) {
                Some(item) => item,
                None => break,
            },
        };
        if last
            && let Some(needle) = &spot.needle
            && let Some(at) = text
                .get(node.start..node.end)
                .and_then(|raw| raw.find(needle))
        {
            let start = node.start + at;
            return start..start + needle.len();
        }
    }
    node.start..node.end
}

/// 返回从字节位置 `offset` 开始的键的范围。
fn key_at(node: &Node, offset: usize) -> Option<Range<usize>> {
    if let Some(members) = node.members() {
        return members.iter().find_map(|member| {
            if member.key_start == offset {
                return Some(member.key_start..member.key_end);
            }
            key_at(member.value.as_ref()?, offset)
        });
    }
    node.items()?.iter().find_map(|item| key_at(item, offset))
}
