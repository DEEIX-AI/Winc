//! 标题的显示编号，不改变 Markdown 原文。

use super::{Block, Inline, Item, Markdown, Run, Style, toc};

impl Markdown {
    /// 各顶层块的标题编号；不是标题或标题为空时为 `None`。
    ///
    /// 从文档中最浅的标题级别开始，子级以点分隔；跳级时缺少的父级按 1 计数。
    pub fn heading_numbers(&self) -> Vec<Option<String>> {
        let level = |block: &Block| match block {
            Block::Heading(level, inline) if !inline.is_blank() => Some(*level as usize - 1),
            _ => None,
        };
        let base = self.blocks.iter().filter_map(level).min().unwrap_or(0);
        let mut counts = [0usize; 6];
        self.blocks
            .iter()
            .map(|block| {
                let at = level(block)?;
                for count in &mut counts[base..at] {
                    *count = (*count).max(1);
                }
                counts[at] += 1;
                counts[at + 1..].fill(0);
                Some(
                    counts[base..=at]
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join("."),
                )
            })
            .collect()
    }

    /// 各顶层块带标题编号的显示版本；不需改变的块为 `None`，由调用方继续使用原块。
    ///
    /// 标题和 `[TOC]` 目录使用相同的编号。标题保留原锚点与文字的原文位置，生成的数字没有
    /// 原文位置；原文、解析结果和折叠节的标识均不改变。
    pub fn numbered_blocks(&self) -> Vec<Option<Block>> {
        let numbers = self.heading_numbers();
        let keys = self.heading_keys();
        let headings: Vec<_> = self
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Heading(level, inline) if !inline.is_blank() => {
                    Some((*level, inline.text.clone()))
                }
                _ => None,
            })
            .collect();
        let contents = self
            .has_toc
            .then(|| Block::List(None, toc::contents_items(&headings)));
        let mut numbered_contents = contents.clone();
        if let Some(Block::List(_, items)) = &mut numbered_contents {
            let mut labels = numbers
                .iter()
                .zip(&keys)
                .filter_map(|(number, key)| Some((number.as_deref()?, key.as_deref()?)));
            number_contents(items, &mut labels);
        }
        self.blocks
            .iter()
            .enumerate()
            .map(|(i, block)| {
                if let (Block::Heading(level, inline), Some(number)) = (block, &numbers[i]) {
                    let mut inline = inline.clone();
                    prepend(&mut inline, number);
                    if let Some(key) = &keys[i] {
                        inline.ids.push(key.clone());
                    }
                    Some(Block::Heading(*level, inline))
                } else if contents.as_ref() == Some(block) {
                    numbered_contents.clone()
                } else {
                    None
                }
            })
            .collect()
    }
}

/// 编号不对应原文：只平移已有的文字映射与样式段。
fn prepend(inline: &mut Inline, number: &str) {
    let prefix = format!("{number} ");
    let len = prefix.len();
    inline.text.insert_str(0, &prefix);
    for run in &mut inline.runs {
        run.end += len;
    }
    inline.runs.insert(
        0,
        Run {
            end: len,
            style: Style::default(),
        },
    );
    inline.map.0 = inline
        .map
        .0
        .iter()
        .filter_map(|anchor| {
            Some(super::Anchor {
                text: anchor.text.checked_add(len as u32)?,
                ..*anchor
            })
        })
        .collect();
}

fn number_contents<'a>(items: &mut [Item], labels: &mut impl Iterator<Item = (&'a str, &'a str)>) {
    for item in items {
        if let Some(Block::Paragraph(inline)) = item.blocks.first_mut()
            && let Some((number, key)) = labels.next()
        {
            prepend(inline, number);
            inline.links[0] = format!("#{key}");
            // 生成的编号也是这条目录链接的一部分。
            inline.runs[0].style.link = 1;
        }
        for block in &mut item.blocks {
            if let Block::List(_, children) = block {
                number_contents(children, labels);
            }
        }
    }
}
