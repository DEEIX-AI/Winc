//! `markdown` 解析的测试：块与行内样式、表格与行内文字、HTML、脚注、数学与 mermaid 代码块。

use super::*;

fn paragraph(block: &Block) -> &Inline {
    match block {
        Block::Paragraph(inline) => inline,
        other => panic!("不是段落：{other:?}"),
    }
}

/// 各样式段的文字和样式标志。
fn spans(inline: &Inline) -> Vec<(&str, u16)> {
    inline
        .runs()
        .map(|(range, style)| (&inline.text[range], style.flags))
        .collect()
}

#[test]
fn blocks_come_out_in_order() {
    let doc = parse("# 标题\n\n第一段\n第二行\n\n---\n\n```rust title\nfn main() {}\n```\n");
    assert_eq!(doc.blocks.len(), 4);
    assert_eq!(doc.hashes.len(), 4);
    assert!(matches!(&doc.blocks[0], Block::Heading(1, h) if h.text == "标题"));
    // 段落里的软换行照原文换行。
    assert_eq!(paragraph(&doc.blocks[1]).text, "第一段\n第二行");
    assert_eq!(doc.blocks[2], Block::Rule(Some(0)));
    assert!(matches!(
        &doc.blocks[3],
        Block::Code { lang, text, .. } if lang == "rust" && text == "fn main() {}"
    ));
    // 标题里的软换行：中文之间不加空格，西文之间、中西文之间是空格。
    let doc = parse("一\n二\n===\n\none\ntwo\n中文\nthree\n---\n");
    assert!(matches!(&doc.blocks[0], Block::Heading(1, h) if h.text == "一二"));
    assert!(matches!(&doc.blocks[1], Block::Heading(2, h) if h.text == "one two 中文 three"));
}

#[test]
fn inline_styles_and_links_are_runs() {
    let doc = parse("a **b *c*** ~~d~~ `e` [f](https://x.dev)  \ng");
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(
        spans(inline),
        vec![
            ("a ", 0),
            ("b ", Style::STRONG),
            ("c", Style::STRONG | Style::EMPHASIS),
            (" ", 0),
            ("d", Style::STRIKE),
            (" ", 0),
            ("e", Style::CODE),
            (" ", 0),
            ("f", 0),
            ("\ng", 0),
        ]
    );
    assert_eq!(inline.links, ["https://x.dev"]);
    let link = inline
        .runs()
        .find(|(r, _)| &inline.text[r.clone()] == "f")
        .unwrap();
    assert_eq!(link.1.link, 1);
}

#[test]
fn cjk_punctuation_next_to_emphasis() {
    let doc = parse("这是**“引号加粗”**");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        [("这是", 0), ("“引号加粗”", Style::STRONG)]
    );
}

#[test]
fn cjk_emphasis_repairs_pairs_around_brackets() {
    let doc = parse("选择**「确定」**或**「取消」**按钮");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        [
            ("选择", 0),
            ("「确定」", Style::STRONG),
            ("或", 0),
            ("「取消」", Style::STRONG),
            ("按钮", 0),
        ]
    );
}

#[test]
fn cjk_emphasis_repairs_pairs_across_a_hard_break() {
    let doc = parse("是**“x”**后  \n下一行是**“y”**后");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        [
            ("是", 0),
            ("“x”", Style::STRONG),
            ("后\n下一行是", 0),
            ("“y”", Style::STRONG),
            ("后", 0),
        ]
    );
}

#[test]
fn cjk_emphasis_repairs_strikethrough_pairs() {
    let doc = parse("他说~~“好”~~我说~~“不”~~。");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        [
            ("他说", 0),
            ("“好”", Style::STRIKE),
            ("我说", 0),
            ("“不”", Style::STRIKE),
            ("。", 0),
        ]
    );
}

#[test]
fn cjk_emphasis_rejects_changes_to_underscore_pairs() {
    let doc = parse("_前文_甲**“好”**后 尾_\n\n前**“引号”**后");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        [("前文_甲**“好”**后 尾", Style::EMPHASIS)]
    );
    assert_eq!(
        spans(paragraph(&doc.blocks[1])),
        [("前", 0), ("“引号”", Style::STRONG), ("后", 0)]
    );
}

/// 被替换的字符另一侧紧挨着别的定界符串时，替换不能让那一串失去原有的方向。
#[test]
fn cjk_emphasis_keeps_the_pair_on_the_other_side_of_the_replaced_character() {
    let doc = parse("（**粗**文）");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        [("（", 0), ("粗", Style::STRONG), ("文）", 0)]
    );
    let doc = parse("“**粗**”");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        [("“", 0), ("粗", Style::STRONG), ("”", 0)]
    );
}

#[test]
fn cjk_emphasis_keeps_original_text_and_byte_offsets() {
    let text = "𠀀**«&amp;引号»**后";
    let doc = parse(text);
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(
        spans(inline),
        [("𠀀", 0), ("«&引号»", Style::STRONG), ("后", 0)]
    );
    for (at, c) in inline.text.char_indices() {
        let source = inline.char_source_of(at).unwrap() + doc.ranges[0].start;
        assert_eq!(source, text.find(c).unwrap(), "{c}");
        assert!(text[source..].starts_with(c), "{c}");
    }
}

#[test]
fn cjk_emphasis_preserves_literal_and_standard_cases() {
    for (text, expected) in [
        (r#"前\*\*“a”\*\*后"#, vec![("前**“a”**后", 0)]),
        (r"\*\*“a”\*\*", vec![("**“a”**", 0)]),
        ("`前**“a”**后`", vec![("前**“a”**后", Style::CODE)]),
        ("`**“a”**`", vec![("**“a”**", Style::CODE)]),
        ("前_“a”_后", vec![("前_“a”_后", 0)]),
        (r#"foo**"bar"**baz"#, vec![(r#"foo**"bar"**baz"#, 0)]),
        (
            r#"a **"quoted"** b"#,
            vec![("a ", 0), (r#""quoted""#, Style::STRONG), (" b", 0)],
        ),
        (
            r#"前**"quoted"**后"#,
            vec![("前", 0), (r#""quoted""#, Style::STRONG), ("后", 0)],
        ),
        ("这是**加粗**", vec![("这是", 0), ("加粗", Style::STRONG)]),
        (
            "前*“a”*后",
            vec![("前", 0), ("“a”", Style::EMPHASIS), ("后", 0)],
        ),
        ("前~“a”~后", vec![("前~“a”~后", 0)]),
        ("$前**“a”**后$", vec![("前**“a”**后", Style::MATH)]),
        (r"\(前**“a”**后\)", vec![("前**“a”**后", Style::MATH)]),
    ] {
        assert_eq!(spans(paragraph(&parse(text).blocks[0])), expected, "{text}");
    }
}

#[test]
fn cjk_emphasis_leaves_link_targets_html_and_code_blocks_intact() {
    let text = "[前**“标签”**后](https://example.com/前**“地址”**后) \
                <a href=\"https://example.com/前**“属性”**后\">网页</a>\n\n\
                ```text\n前**“代码”**后\n```";
    let doc = parse(text);
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(
        spans(inline),
        [
            ("前", 0),
            ("“标签”", Style::STRONG),
            ("后", 0),
            (" ", 0),
            ("网页", 0)
        ]
    );
    assert_eq!(
        inline.links,
        [
            "https://example.com/前**“地址”**后",
            "https://example.com/前**“属性”**后"
        ]
    );
    assert!(matches!(&doc.blocks[1], Block::Code { text, .. } if text == "前**“代码”**后"));
}

#[test]
fn cjk_emphasis_repairs_an_existing_pair_when_the_new_flank_competes() {
    let doc = parse("**one”**后 two**\n\n前**“引号”**后");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        [("one”", Style::STRONG), ("后 two**", 0)]
    );
    assert_eq!(
        spans(paragraph(&doc.blocks[1])),
        [("前", 0), ("“引号”", Style::STRONG), ("后", 0)]
    );
}

#[test]
fn cjk_emphasis_events_contain_the_original_quotes() {
    let input = emphasis::Input::new("前**“引号”**后");
    let events = input.events().map(|(event, _)| event).collect::<Vec<_>>();
    assert_eq!(
        events,
        [
            Event::Start(Tag::Paragraph),
            Event::Text("前".into()),
            Event::Start(Tag::Strong),
            Event::Text("“引号”".into()),
            Event::End(TagEnd::Strong),
            Event::Text("后".into()),
            Event::End(TagEnd::Paragraph),
        ]
    );
}

#[test]
fn resizing_an_image_uses_the_original_cjk_alt_text() {
    let text = "![前**“图”**后](example.png) 尾";
    let (range, replacement) = resize::resize(text, Some(resize::Width::Px(20)), true).unwrap();
    assert_eq!(&text[range], "![前**“图”**后](example.png)");
    assert_eq!(
        replacement,
        r#"<img src="example.png" alt="前“图”后" width="20">"#
    );
}

#[test]
fn lists_tasks_quotes_and_alerts_nest() {
    let doc = parse("- [x] 完成\n- 待办\n  1. 子项\n\n> [!NOTE]\n> 注意\n");
    let Block::List(None, items) = &doc.blocks[0] else {
        panic!("{:?}", doc.blocks[0]);
    };
    assert_eq!(items[0].task, Some(true));
    assert_eq!(paragraph(&items[0].blocks[0]).text, "完成");
    assert_eq!(items[1].task, None);
    assert!(matches!(&items[1].blocks[1], Block::List(Some(1), sub) if sub.len() == 1));
    let Block::Quote(Some(Alert::Note), inner) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks[1]);
    };
    assert_eq!(paragraph(&inner[0]).text, "注意");

    // 勾选框在原文中的位置相对顶层块的开头，嵌套列表中的勾选框同样如此。
    let text = "段落\n\n- [ ] 甲\n  - [x] 乙\n";
    let doc = parse(text);
    let Block::List(None, items) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks[1]);
    };
    let start = doc.ranges[1].start;
    assert_eq!(&text[start + items[0].task_source..][..3], "[ ]");
    let Block::List(None, sub) = &items[0].blocks[1] else {
        panic!("{:?}", items[0].blocks);
    };
    assert_eq!(&text[start + sub[0].task_source..][..3], "[x]");
}

#[test]
fn empty_table_cells_know_where_they_are() {
    // 引用中的表格：位置相对顶层块（引用）的起点。
    let text = "前\n\n> | a |  |\n> |---|---|\n> |  | b |\n";
    let doc = parse(text);
    let Block::Quote(_, blocks) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks[1]);
    };
    let Block::Table(_, rows, _) = &blocks[0] else {
        panic!("{:?}", blocks[0]);
    };
    let start = doc.ranges[1].start;
    // 空单元格位于左侧 `|` 之后一个空格处（规则同 `cells::cells`）。
    let at = |cell: &Inline| &text[start + cell.source - 2..start + cell.source];
    assert_eq!(at(&rows[0][1]), "| ");
    assert_eq!(at(&rows[1][0]), "| ");
    assert_eq!(text[start + rows[1][1].source..].chars().next(), Some('b'));
}

/// 表格里行内公式中的 `|` 不分隔单元格，Tab 跳过公式到下一格；与 GFM 相同，`\|` 仍是转义的
/// `|`。代码块中的示例、表格以外的公式不受影响。
#[test]
fn pipes_in_table_formulas_stay_in_the_cell() {
    let text = "| $|x|$ | Note |\n|---|---|\n| $2^{|W|}$ | end |\n| $\\|v\\|$ | x |\n";
    let doc = parse(text);
    let Block::Table(_, rows, _) = &doc.blocks[0] else {
        panic!("expected a table");
    };
    let expected = [("|x|", "Note"), ("2^{|W|}", "end"), ("|v|", "x")];
    assert_eq!(rows.len(), expected.len());
    for (row, (formula, neighbor)) in rows.iter().zip(expected) {
        assert_eq!(row.len(), 2);
        assert_eq!(row[0].text, formula);
        assert_ne!(row[0].runs[0].style.flags & Style::MATH, 0);
        assert_eq!(row[1].text, neighbor);
    }
    let target = cells::step(text, text.find('W').unwrap(), cells::Step::Next).unwrap();
    assert_eq!(&text[target.select], "end");

    let text = "```\n| $|x|$ |\n```\n\n$|y|$\n\n| h | note |\n|---|---|\n| $|z|$ | end |\n";
    let (masked, _) = table_math::mask(text);
    assert_eq!(masked.unwrap(), text.replace("|z|", ":z:"));
    assert!(table_math::formulas(r"| `$|x|$` | \$ | unmatched $ |").is_empty());
}

/// 没有地址的 `<a id>`、`<a name>` 是锚点：写在段落、标题中时记在其上，单独成块或所在段落
/// 没有文字时记到下一个段落或标题上；`<a id="…"/>` 不影响后面文字的样式。
#[test]
fn html_anchors_land_on_the_next_paragraph_or_heading() {
    let doc = parse(
        "<a name=\"Top\"></a>\n\n# 标题\n\n正文 <a id=\"mid\"/>**粗**\n\n<a id=\"x\"></a>\n\n| a |\n|---|\n| <a id=\"cell\"></a>b |\n\n尾\n",
    );
    assert!(matches!(&doc.blocks[0], Block::Heading(1, h) if h.ids == ["top"]));
    let body = paragraph(&doc.blocks[1]);
    assert_eq!(body.ids, ["mid"]);
    assert_eq!(spans(body), vec![("正文 ", 0), ("粗", Style::STRONG)]);
    // 表格前单独成块的锚点和单元格里的锚点都落到表格之后的段落上。
    assert_eq!(paragraph(&doc.blocks[3]).ids, ["x", "cell"]);
}

#[test]
fn footnotes_are_numbered_and_moved_to_the_end() {
    let doc = parse("甲[^b] 乙[^a]\n\n[^a]: A\n\n[^b]: B\n\n尾\n");
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(inline.text, "甲[1] 乙[2]");
    let n = doc.blocks.len();
    assert_eq!(paragraph(&doc.blocks[1]).text, "尾");
    assert_eq!(doc.blocks[n - 3], Block::Rule(None));
    assert!(
        matches!(&doc.blocks[n - 2], Block::Footnote(l, b) if l == "1" && paragraph(&b[0]).text == "B ↩")
    );
    assert!(matches!(&doc.blocks[n - 1], Block::Footnote(l, _) if l == "2"));
}

#[test]
fn unchanged_blocks_keep_their_hash() {
    let before = parse("# A\n\npara one\n\npara two\n");
    let after = parse("# A\n\npara one!\n\npara two\n");
    assert_eq!(before.hashes[0], after.hashes[0]);
    assert_ne!(before.hashes[1], after.hashes[1]);
    assert_eq!(before.hashes[2], after.hashes[2]);
}

/// 回归：自动链接对每个候选都从头扫到这一段文字的末尾，去末尾的 `)` 时每去一个都重数括号，
/// `(www.(www.…` 和一长串 `)` 都是平方级，数十 KB 的一段文字能让预览长时间无响应。
#[test]
fn autolinking_long_runs_stays_linear() {
    let nested = format!("{}x.com\n", "(www.".repeat(20_000));
    let doc = parse(&nested);
    assert_eq!(paragraph(&doc.blocks[0]).links, ["http://www.x.com"]);
    let closes = format!("www.a.com{}\n", ")".repeat(50_000));
    let doc = parse(&closes);
    assert_eq!(paragraph(&doc.blocks[0]).links, ["http://www.a.com"]);
}

#[test]
fn blocks_remember_their_source_lines() {
    let doc = parse("# A\n\npara\nmore\n\n- x\n- y\n\n脚注[^1]\n\n[^1]: 注\n\n尾\n");
    // 依次是标题、段落、列表、段落、尾，末尾是挪过去的分隔线和两条脚注。
    assert_eq!(doc.lines, [0, 2, 5, 8, 12, 13, 13]);
}

#[test]
fn sup_sub_and_picture_come_from_html() {
    let doc = parse("H<sub>2</sub>O 和 x<sup>2</sup>\n");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        vec![
            ("H", 0),
            ("2", Style::SUB),
            ("O 和 x", 0),
            ("2", Style::SUP)
        ]
    );
    let doc = parse(
        "<picture>\n  <source media=\"(prefers-color-scheme: dark)\" srcset=\"dark.png\">\n  \
         <source media=\"(prefers-color-scheme: light)\" srcset=\"light.png 1x, light@2x.png 2x\">\n  \
         <img alt=\"logo\" src=\"fallback.png\">\n</picture>\n",
    );
    let image = &paragraph(&doc.blocks[0]).images[0];
    assert_eq!(image.url, "light.png");
    assert_eq!(image.dark.as_deref(), Some("dark.png"));
}

#[test]
fn details_collapse_their_markdown() {
    let doc = parse(
        "<details open>\n<summary>点开看 <b>更多</b></summary>\n\n- 一\n- 二\n\n</details>\n\n<details><summary>x</summary>\n\n正文\n</details>\n\n尾\n",
    );
    let Block::Details {
        open,
        summary,
        blocks,
    } = &doc.blocks[0]
    else {
        panic!("{:?}", doc.blocks[0]);
    };
    assert!(*open);
    assert_eq!(summary.text, "点开看 更多");
    assert!(matches!(&blocks[0], Block::List(None, items) if items.len() == 2));
    assert!(matches!(&doc.blocks[1], Block::Details { open: false, .. }));
    assert_eq!(paragraph(&doc.blocks[2]).text, "尾");
    assert_eq!(doc.lines.len(), 3);
}

#[test]
fn footnotes_link_both_ways() {
    let doc = parse("正文[^a]。\n\n[^a]: 说明\n");
    let body = paragraph(&doc.blocks[0]);
    assert_eq!(body.text, "正文[1]。");
    assert_eq!(body.links, ["#fn-1"]);
    let Block::Footnote(number, blocks) = &doc.blocks[2] else {
        panic!("{:?}", doc.blocks);
    };
    assert_eq!(number, "1");
    let note = paragraph(&blocks[0]);
    assert_eq!(note.text, "说明 ↩");
    assert_eq!(note.links, ["#fnref-1"]);
    // 悬停在编号上时提示的文字：不带跳回正文的 ↩。
    assert_eq!(doc.footnote_text("1").as_deref(), Some("说明"));
    assert_eq!(doc.footnote_text("2"), None);
}

#[test]
fn html_tables_lists_and_pre_become_blocks() {
    let doc = parse(
        "<table>\n<tr><th>名字</th><th align=\"right\">数量</th></tr>\n<tr><td>苹果</td><td>3</td></tr>\n<tr><td>梨\n<td><b>5</b></td>\n</table>\n\n<ul>\n<li>一</li>\n<li>二\n<ol start=\"3\"><li>三</li></ol>\n</li>\n</ul>\n\n<blockquote>引用</blockquote>\n<hr>\n<pre lang=\"x\"><code class=\"language-rust\">fn a() {\n    1 &lt; 2\n}\n</code></pre>\n\n尾\n",
    );
    let Block::Table(aligns, rows, true) = &doc.blocks[0] else {
        panic!("{:?}", doc.blocks[0]);
    };
    assert_eq!(aligns, &[Align::None, Align::Right]);
    let texts: Vec<Vec<&str>> = rows
        .iter()
        .map(|r| r.iter().map(|c| c.text.as_str()).collect())
        .collect();
    assert_eq!(texts, [["名字", "数量"], ["苹果", "3"], ["梨", "5"]]);
    let Block::List(None, items) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks[1]);
    };
    assert_eq!(items.len(), 2);
    assert_eq!(paragraph(&items[1].blocks[0]).text, "二");
    assert!(matches!(&items[1].blocks[1], Block::List(Some(3), inner) if inner.len() == 1));
    assert!(matches!(&doc.blocks[2], Block::Quote(None, b) if paragraph(&b[0]).text == "引用"));
    assert_eq!(doc.blocks[3], Block::Rule(None));
    assert!(matches!(
        &doc.blocks[4],
        Block::Code { lang, text, .. } if lang == "rust" && text == "fn a() {\n    1 < 2\n}"
    ));
    assert_eq!(paragraph(&doc.blocks[5]).text, "尾");
    // 没有 `<th>` 的表格没有表头；单元格里空一行写的 Markdown 接在单元格里。
    let doc = parse("<table><tr><td>\n\n**粗**\n\n</td><td>b</td></tr></table>\n");
    let Block::Table(_, rows, false) = &doc.blocks[0] else {
        panic!("{:?}", doc.blocks);
    };
    assert_eq!(rows[0][0].text, "粗");
    assert_eq!(doc.blocks.len(), 1);
}

#[test]
fn html_images_keep_percent_widths() {
    let doc = parse(
        "<p align=\"center\">\n  <img src=\"a.png\" width=\"49.45%\" />\n  <img src=\"b.png\" width=\"120px\" />\n  <img src=\"c.png\" width=\"x\" />\n</p>\n\n<u>下</u> <mark>亮</mark> <small>小</small>\n",
    );
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(inline.align, Align::Center);
    let widths: Vec<_> = inline.images.iter().map(|i| i.width).collect();
    assert_eq!(
        widths,
        [Some(Length::Percent(4945)), Some(Length::Px(120)), None]
    );
    let styles = spans(paragraph(&doc.blocks[1]));
    assert!(styles.contains(&("下", Style::UNDERLINE)));
    assert!(styles.contains(&("亮", Style::MARK)));
    assert!(styles.contains(&("小", Style::SMALL)));
}

/// HTML 标签在属性值的引号之外的 `>` 处结束：引号里的 `>` 属于属性值，不加引号的属性值中的引号
/// 是普通字符；代码块中 `<` 后不是标签名时保留为文字。
#[test]
fn html_tags_end_outside_quoted_attribute_values() {
    let doc = parse(concat!(
        "Before <img src=inline.png alt=\"a > b's\"> after.\n\n",
        "<div>\n<img alt='中 > \"文\"' src=block.png /> ",
        "<img alt=it's src=bare.png> Tail.\n</div>\n\n",
        "<pre title='x > y'><code class=\"language-c\" title='a > b'>if (a < b && c > d) {}\n",
        "puts(\"don't\");\n</code></pre>\n",
    ));
    assert_eq!(doc.blocks.len(), 3);
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(inline.text, format!("Before {IMAGE_MARK} after."));
    assert_eq!(inline.images.len(), 1);
    assert_eq!(inline.images[0].alt, "a > b's");
    assert_eq!(inline.images[0].url, "inline.png");

    let block = paragraph(&doc.blocks[1]);
    assert_eq!(
        block.text.trim(),
        format!("{IMAGE_MARK} {IMAGE_MARK} Tail.")
    );
    let images: Vec<_> = (block.images.iter())
        .map(|image| (image.alt.as_str(), image.url.as_str()))
        .collect();
    assert_eq!(images, [("中 > \"文\"", "block.png"), ("it's", "bare.png")]);

    assert!(matches!(
        &doc.blocks[2],
        Block::Code { lang, text, .. }
            if lang == "c" && text == "if (a < b && c > d) {}\nputs(\"don't\");"
    ));
}

/// 第 `block` 个顶层块的行内文字 `inline` 中，`shown` 第一次出现处在原文中的字节偏移。
fn source_of(doc: &Markdown, block: usize, inline: &Inline, shown: &str) -> usize {
    let at = inline.text.find(shown).expect("文字中没有");
    doc.ranges[block].start + inline.source_of(at).expect("没有对照")
}

#[test]
fn inline_text_maps_back_to_the_source() {
    let cases = [
        // 跳过样式标记、链接地址和转义；中文之间的软换行不生成空格，其后的文字仍能对应到原文。
        ("# 标题\n\n第一段 **粗体** 文字", 1, "文字"),
        ("第一段\n第二行", 0, "第二行"),
        ("> 引用\n> 第二行", 0, "第二行"),
        ("[链接](https://example.com/a) 之后", 0, "之后"),
        ("a\\*b* 星号之后", 0, "星号之后"),
        ("前 :tada: 后", 0, "后"),
        ("`code` 与 $x^2$ 之后", 0, "之后"),
        ("前面\n\n- 一\n- 二\n  续行", 1, "续行"),
    ];
    for (text, block, shown) in cases {
        let doc = parse(text);
        let inline = match &doc.blocks[block] {
            Block::Paragraph(inline) | Block::Heading(_, inline) => inline,
            Block::Quote(_, blocks) => paragraph(&blocks[0]),
            Block::List(_, items) => paragraph(items.last().unwrap().blocks.last().unwrap()),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            source_of(&doc, block, inline, shown),
            text.find(shown).unwrap(),
            "{text}"
        );
    }
}

#[test]
fn code_lines_map_back_to_the_source() {
    let text = "段落\n\n> ```rust\n> let a = 1;\n> let b = 2;\n> ```\n";
    let doc = parse(text);
    let Block::Quote(_, blocks) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks);
    };
    let Block::Code {
        text: code, map, ..
    } = &blocks[0]
    else {
        panic!("{blocks:?}");
    };
    let at = code.find("let b").unwrap();
    let source = doc.ranges[1].start + map.source(at).unwrap();
    assert_eq!(source, text.find("let b").unwrap());
}

#[test]
fn unchanged_list_items_keep_their_hash_when_an_earlier_item_grows() {
    // 排版缓存按行内文字的哈希取用：前面一项变长后，后面一项的哈希不变，只是原文位置挪了。
    let item = |doc: &Markdown, i: usize| match &doc.blocks[0] {
        Block::List(_, items) => paragraph(&items[i].blocks[0]).clone(),
        other => panic!("{other:?}"),
    };
    let hash = |inline: &Inline| {
        let mut hasher = DefaultHasher::new();
        inline.hash(&mut hasher);
        hasher.finish()
    };
    let (a, b) = (parse("- 一\n- 二\n"), parse("- 一一一\n- 二\n"));
    assert_eq!(hash(&item(&a, 1)), hash(&item(&b, 1)));
    assert_eq!(item(&b, 1).source, item(&a, 1).source + "一一".len());
    // 只改了列表记号：内容不变，块的哈希仍然要变，原文位置才跟得上。
    assert_ne!(parse("- 一\n").hashes, parse("*  一\n").hashes);
}

#[test]
fn block_ranges_cover_their_own_source() {
    let text = "> 引用\n\n---\n\n段落[^1]\n\n[^1]: 脚注\n";
    let doc = parse(text);
    let shown: Vec<&str> = doc
        .ranges
        .iter()
        .map(|r| text[r.clone()].trim_end())
        .collect();
    // 引用、分隔线、段落、脚注前自动加的分隔线（原文末尾的空范围）、脚注。
    assert_eq!(shown, ["> 引用", "---", "段落[^1]", "", "[^1]: 脚注"]);
}

#[test]
fn leaves_cover_each_editable_block() {
    let text = "# 标题\n\n段落一\n续行\n\n- 一\n- 二\n  - 三\n\n```\ncode\n```\n\n| a |\n|---|\n| b |\n\n---\n\n<div>\nhtml\n</div>\n";
    let doc = parse(text);
    let shown: Vec<&str> = doc
        .leaves
        .iter()
        .map(|l| text[l.range.clone()].trim_end())
        .collect();
    assert_eq!(
        shown,
        [
            "# 标题",
            "段落一\n续行",
            "一",
            "二",
            "三",
            "```\ncode\n```",
            "| a |\n|---|\n| b |",
            "---",
            "<div>\nhtml\n</div>",
        ]
    );
    assert_eq!(doc.len, text.len());
}

#[test]
fn deep_containers_are_flattened() {
    fn depth(blocks: &[Block]) -> usize {
        let inner = |b: &Block| match b {
            Block::Quote(_, blocks)
            | Block::Footnote(_, blocks)
            | Block::Details { blocks, .. } => 1 + depth(blocks),
            Block::List(_, items) => 1 + items.iter().map(|i| depth(&i.blocks)).max().unwrap_or(0),
            _ => 0,
        };
        blocks.iter().map(inner).max().unwrap_or(0)
    }
    // 回归：两万层 `>`、数百层缩进的列表、两万层 HTML 的 `<blockquote>`，在收缩容量、
    // 调整原文位置、比较和释放时使后台线程（2 MB）栈溢出。超过上限的部分不再嵌套，文字仍然保留。
    let lists: String = (0..300)
        .map(|i| format!("{}- x{i}\n", "  ".repeat(i)))
        .collect();
    for text in [
        format!("{} deep\n", ">".repeat(20_000)),
        lists,
        format!("{}\n\ndeep\n", "<blockquote>".repeat(20_000)),
    ] {
        let (depth, same) = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || {
                let doc = parse(&text);
                (depth(&doc.blocks), doc.blocks.clone() == doc.blocks)
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(depth <= MAX_NESTING && same, "{depth}");
    }
    let doc = parse(&format!("{} deep\n", ">".repeat(200)));
    let mut blocks = &doc.blocks;
    while let [Block::Quote(_, inner)] = blocks.as_slice() {
        blocks = inner;
    }
    assert_eq!(paragraph(&blocks[0]).text, "deep");
}

#[test]
fn toc_marker_becomes_a_nested_list_of_heading_links() {
    let md = parse("# 概述\n\n[TOC]\n\n## 安装 winc\n\n### 下载\n\n## 使用\n\n正文\n");
    let Block::List(None, items) = &md.blocks[1] else {
        panic!("[TOC] 没有换成目录：{:?}", md.blocks[1]);
    };
    // 「概述」一项，其下是「安装 winc」（含「下载」）和「使用」。
    assert_eq!(items.len(), 1);
    let link = |item: &Item| paragraph(&item.blocks[0]).links.clone();
    assert_eq!(link(&items[0]), ["#概述"]);
    let Block::List(None, children) = &items[0].blocks[1] else {
        panic!("没有子项");
    };
    assert_eq!(children.len(), 2);
    assert_eq!(link(&children[0]), ["#安装-winc"]);
    assert_eq!(link(&children[1]), ["#使用"]);
    let Block::List(None, grand) = &children[0].blocks[1] else {
        panic!("没有第三级");
    };
    assert_eq!(link(&grand[0]), ["#下载"]);

    // 没有标题时保留原文，不分大小写的 `[[toc]]` 同样识别。
    let none = parse("[TOC]\n\n正文\n");
    assert_eq!(paragraph(&none.blocks[0]).text, "[TOC]");
    let wiki = parse("# 标题\n\n[[toc]]\n");
    assert!(matches!(&wiki.blocks[1], Block::List(None, _)));
}

#[test]
fn heading_numbers_follow_the_document_hierarchy() {
    let md = parse("# 概述\n\n## 安装\n\n正文\n\n## 使用\n\n### 示例\n\n# 附录\n");
    let numbers: Vec<_> = md.heading_numbers().into_iter().flatten().collect();
    assert_eq!(numbers, ["1", "1.1", "1.2", "1.2.1", "2"]);
}

#[test]
fn numbered_headings_and_contents_keep_the_original_targets_and_source() {
    let source = "[TOC]\n\n# **概述**\n\n## 使用\n\n## 使用\n";
    let md = parse(source);
    let numbered = md.numbered_blocks();
    let Block::Heading(_, title) = numbered[1].as_ref().unwrap() else {
        panic!("没有标题")
    };
    assert_eq!(title.text, "1 概述");
    assert!(title.ids.contains(&"概述".to_owned()));
    assert_eq!(title.char_source_of(0), None);
    assert_eq!(
        title.char_source_of(2),
        Some("[TOC]\n\n# **".len() - md.ranges[1].start)
    );
    assert!(title.runs().any(|(_, style)| style.has(Style::STRONG)));

    let Block::List(None, items) = numbered[0].as_ref().unwrap() else {
        panic!("没有目录")
    };
    assert_eq!(paragraph(&items[0].blocks[0]).text, "1 概述");
    let Block::List(None, children) = &items[0].blocks[1] else {
        panic!("没有子目录")
    };
    let titles: Vec<_> = children
        .iter()
        .map(|item| {
            let inline = paragraph(&item.blocks[0]);
            (inline.text.as_str(), inline.links[0].as_str())
        })
        .collect();
    assert_eq!(titles, [("1.1 使用", "#使用"), ("1.2 使用", "#使用-1")]);
    assert_eq!(md.blocks, parse(source).blocks);
}

/// 只有记号的列表项里有一个空段落，位于记号之后，是一个叶子块：可编辑的预览中光标停在这里。
#[test]
fn empty_list_items_hold_an_empty_paragraph() {
    let source = "1. 一\n2. \n3. 三\n";
    let doc = parse(source);
    let Block::List(Some(1), items) = &doc.blocks[0] else {
        panic!("{:?}", doc.blocks[0]);
    };
    let empty = paragraph(&items[1].blocks[0]);
    assert!(empty.text.is_empty());
    let at = source.find("2. ").unwrap() + 3;
    assert_eq!(empty.source_of(0), Some(at));
    assert!(doc.leaves.iter().any(|l| l.range == (at..at) && l.prose));
    // 分隔线记下在原文中的起点。
    let doc = parse("段落\n\n1. 甲\n2. ---\n");
    let Block::List(Some(1), items) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks[1]);
    };
    assert_eq!(items[1].blocks[0], Block::Rule(Some("1. 甲\n2. ".len())));
}

/// 空列表项的记号之后输入的空格属于这一项的内容：叶子块从空格开始，静态预览仍是空白行，
/// 可编辑的预览中光标随空格前进。
#[test]
fn spaces_after_an_empty_item_marker_are_leaf_text() {
    // 有序、无序、任务列表：记号后的第一个空白算记号，其余空白是内容。
    for (source, marker, width) in [
        ("1. aa\n2. bb\n3.  \n4. cc\n", "3.  ", "3. ".len()),
        ("- aa\n-  \n- bb\n", "-  ", "- ".len()),
        ("- [ ]  \n", "- [ ]  ", "- [ ] ".len()),
    ] {
        let doc = parse(source);
        let at = source.find(marker).unwrap() + width;
        let leaf = (doc.leaves.iter())
            .find(|leaf| leaf.range.start == at)
            .unwrap_or_else(|| panic!("{source:?} 中没有空项里的叶子块：{:?}", doc.leaves));
        assert_eq!(&source[leaf.range.clone()], " ", "{source:?}");
        assert!(leaf.prose, "{source:?}");
    }
}

#[test]
fn block_markers_need_a_space_to_take_effect() {
    // 只有记号、后面没有空格：按文字显示，不成为列表项、标题、引用。
    for text in ["-", "1.", "#", "##", ">"] {
        let doc = parse(text);
        let block = match &doc.blocks[0] {
            Block::List(_, items) => {
                assert!(items[0].bare, "{text}");
                &items[0].blocks[0]
            }
            block => block,
        };
        assert_eq!(paragraph(block).text, text);
        assert_eq!(doc.leaves[0].range, 0..text.len(), "{text}");
    }
    // 输入空格之后生效。
    assert!(matches!(&parse("- ").blocks[0], Block::List(None, items) if !items[0].bare));
    assert!(matches!(&parse("# ").blocks[0], Block::Heading(1, _)));
    assert!(matches!(&parse("> ").blocks[0], Block::Quote(..)));
    // 有内容的项不受影响。
    assert!(matches!(&parse("- 甲\n- 乙").blocks[0], Block::List(None, items) if !items[1].bare));
}

#[test]
fn a_task_box_without_text_is_already_a_task_item() {
    for (text, checked) in [("- [ ]", false), ("- [ ] ", false), ("1. [x]", true)] {
        let doc = parse(text);
        let Block::List(_, items) = &doc.blocks[0] else {
            panic!("{text}");
        };
        assert_eq!(items[0].task, Some(checked), "{text}");
        assert_eq!(items[0].task_source, text.find('[').unwrap(), "{text}");
        assert!(paragraph(&items[0].blocks[0]).text.is_empty(), "{text}");
    }
}

#[test]
fn double_equals_highlight_text() {
    let text = "前面 ==高亮== 后面";
    let doc = parse(text);
    let inline = paragraph(&doc.blocks[0]);
    // 两个 `==` 不显示，中间的文字有底色。
    assert_eq!(inline.text, "前面 高亮 后面");
    assert_eq!(
        spans(inline),
        vec![("前面 ", 0), ("高亮", Style::MARK), (" 后面", 0)]
    );
    // 去掉标记之后，文字仍对应回原文。
    assert_eq!(
        source_of(&doc, 0, inline, "后面"),
        text.find("后面").unwrap()
    );
    assert_eq!(
        source_of(&doc, 0, inline, "高亮"),
        text.find("高亮").unwrap()
    );
}

#[test]
fn highlight_needs_a_well_formed_pair() {
    // 只有一个标记、中间是空白、或者标记连成三个 `=` 时都是普通文字。
    for text in ["a ==b", "a == b ==", "a == == b", "a === b"] {
        let doc = parse(text);
        let inline = paragraph(&doc.blocks[0]);
        assert!(inline.text.contains("=="), "{text}");
        assert!(
            inline.runs().all(|(_, style)| !style.has(Style::MARK)),
            "{text}"
        );
    }
    // 相邻的两段各算一段。
    let doc = parse("==一== 和 ==二==");
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(
        spans(inline),
        vec![("一", Style::MARK), (" 和 ", 0), ("二", Style::MARK)]
    );
    // 高亮可以跨行。
    let doc = parse("==跨\n行==");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        vec![("跨\n行", Style::MARK)]
    );
    let doc = parse("==跨  \n行==");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        vec![("跨\n行", Style::MARK)]
    );
    // 标记里面可以再套别的样式。
    let doc = parse("==**粗**文==");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        vec![("粗", Style::MARK | Style::STRONG), ("文", Style::MARK)]
    );
}

#[test]
fn highlight_skips_code_and_escaped_marks() {
    // 行内代码里的 `==` 是文字。
    let doc = parse("`==x==`");
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(inline.text, "==x==");
    assert_eq!(spans(inline), vec![("==x==", Style::CODE)]);
    // 转义的 `\==` 是文字，不成对。
    let doc = parse("a \\==b\\==");
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(inline.text, "a ==b==");
    assert!(inline.runs().all(|(_, style)| !style.has(Style::MARK)));
    // 转义的标记不参与配对：其前后的标记仍然成对。
    let doc = parse("==a\\==b==");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        vec![("a==b", Style::MARK)]
    );
    // 两个反斜杠是转义的反斜杠，其后的 `==` 仍是标记。
    let doc = parse("\\\\==a==");
    assert_eq!(
        spans(paragraph(&doc.blocks[0])),
        vec![("\\", 0), ("a", Style::MARK)]
    );
}

#[test]
fn highlight_leaves_addresses_shown_as_link_text_alone() {
    // 自动识别的网址和尖括号中的网址：显示的文字就是地址，其中的 `==` 不是标记。
    for text in ["https://e.com/?q==x==y", "<https://e.com/?q==x==y>"] {
        let doc = parse(text);
        let inline = paragraph(&doc.blocks[0]);
        assert_eq!(inline.text, "https://e.com/?q==x==y", "{text}");
        assert_eq!(inline.links, ["https://e.com/?q==x==y"], "{text}");
        assert!(
            inline.runs().all(|(_, style)| !style.has(Style::MARK)),
            "{text}"
        );
    }
    // 链接文字不是地址时仍然高亮，网址之外的文字不受影响。
    let doc = parse("[==a==](https://e.com) 与 ==b== https://e.com/?q==x==y");
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(inline.text, "a 与 b https://e.com/?q==x==y");
    let marked: Vec<&str> = (inline.runs())
        .filter(|(_, style)| style.has(Style::MARK))
        .map(|(range, _)| &inline.text[range])
        .collect();
    assert_eq!(marked, ["a", "b"]);
}

#[test]
fn html_blocks_holding_only_a_line_break_are_dropped() {
    let doc = parse(
        "<details open>\n<summary>桌面</summary>\n<br>\n<p align=\"center\">\n  <img src=\"a.png\" alt=\"A\">\n</p>\n</details>\n",
    );
    let Block::Details { blocks, .. } = &doc.blocks[0] else {
        panic!("{:?}", doc.blocks[0]);
    };
    assert_eq!(blocks.len(), 1);
    assert_eq!(paragraph(&blocks[0]).images.len(), 1);
    assert!(parse("<p>\n<br>\n</p>\n").blocks.is_empty());
    assert!(parse("<div>  <br>  </div>\n").blocks.is_empty());
}

#[test]
fn headings_fold_down_to_the_next_heading_of_their_level() {
    let doc = parse("# 甲\n\n一\n\n## 乙\n\n二\n\n## 乙\n\n# 丙\n\n三[^a]\n\n[^a]: 注\n");
    let sections = doc.sections();
    let ends: Vec<_> = (sections.iter())
        .map(|s| s.as_ref().map(|s| (s.key.as_str(), s.end)))
        .collect();
    // 第二个「乙」下面没有内容；「丙」一节到脚注之前为止。
    assert_eq!(
        ends,
        [
            Some(("甲", 5)),
            None,
            Some(("乙", 4)),
            None,
            None,
            Some(("丙", 7)),
            None,
            None,
            None
        ]
    );
}

/// 维基链接是地址以 [`syntax::WIKI`] 开头的链接，显示 `|` 之后的文字，没有时显示名字。
#[test]
fn wikilinks_are_links_to_a_name() {
    let parsed = parse("见 [[winc]] 和 [[notes/a.csv#表|数据]]。`[[代码]]`\n");
    let inline = paragraph(&parsed.blocks[0]);
    assert_eq!(inline.text, "见 winc 和 数据。[[代码]]");
    let wiki = |name: &str| format!("{}{name}", syntax::WIKI);
    assert_eq!(inline.links, [wiki("winc"), wiki("notes/a.csv#表")]);
}

#[test]
fn extra_blank_lines_become_empty_paragraphs() {
    let text = "\n\n甲\n\n乙\n\n\n\n丙\n";
    let md = parse(text).with_blank_lines(text);
    let empty: Vec<usize> = (md.blocks.iter().zip(&md.lines))
        .filter(|(b, _)| matches!(b, Block::Paragraph(i) if i.text.is_empty()))
        .map(|(_, &l)| l)
        .collect();
    // 文首的两个空行，「乙」之后第一个空行以外的两个；文末的换行不算。
    assert_eq!(empty, [0, 1, 6, 7]);
    assert!(md.lines.is_sorted());
    assert!(md.leaves.is_sorted_by_key(|l| l.range.start));
    let slot = &md.ranges[md.lines.iter().position(|&l| l == 6).unwrap()];
    assert!(slot.is_empty() && text[slot.start..].starts_with("\n\n丙"));
    // 列表之后的空行同样计算，块之间只有一个空行时不变。
    let text = "- 甲\n\n\n乙\n\n丙\n\n";
    let md = parse(text).with_blank_lines(text);
    assert_eq!(md.blocks.len(), 5);
}

/// 列表中多出的空行：单个空行只是松散列表的分隔。顶层两项之间多出的空行各成一个顶层空段落，
/// 列表在那里分段，有序列表下面一段的序号接着上一段（按 `CommonMark` 仍是一个列表）；项里面
/// 多出的空行归在那一项里。代码块里的空行属于代码。
#[test]
fn extra_blank_lines_inside_lists_become_empty_paragraphs() {
    let loose = "- 甲\n\n- 乙\n";
    let md = parse(loose).with_blank_lines(loose);
    assert_eq!((md.blocks.len(), md.leaves.len()), (1, 2));

    let text = "- 追踪\n- 监控\n\n\n\n- 调试\n- 评估\n";
    let md = parse(text).with_blank_lines(text);
    let empty = |b: &Block| matches!(b, Block::Paragraph(i) if i.text.is_empty());
    let [Block::List(None, upper), a, b, Block::List(None, lower)] = md.blocks.as_slice() else {
        panic!("{:?}", md.blocks);
    };
    assert_eq!((upper.len(), lower.len()), (2, 2));
    assert!(empty(a) && empty(b));
    let first = text.find("\n\n\n\n").unwrap() + 2;
    let blanks: Vec<usize> = (md.leaves.iter())
        .filter(|l| l.range.is_empty())
        .map(|l| l.range.start)
        .collect();
    assert_eq!(blanks, [first, first + 1]);
    assert!(md.leaves.is_sorted_by_key(|l| l.range.start));

    // 下面一段的序号接着上一段，不按原文写的 `1.` 重新开始。
    let ordered = "1. aa\n2. ff\n\n\n1. dd\n2. ff\n";
    let md = parse(ordered).with_blank_lines(ordered);
    let [
        Block::List(Some(1), upper),
        blank,
        Block::List(Some(3), lower),
    ] = md.blocks.as_slice()
    else {
        panic!("{:?}", md.blocks);
    };
    assert_eq!((upper.len(), lower.len()), (2, 2));
    assert!(empty(blank));

    let fenced = "- 甲\n\n  ```rust\n  fn a() {}\n\n\n  fn b() {}\n  ```\n\n- 乙\n";
    let md = parse(fenced).with_blank_lines(fenced);
    assert_eq!(md.blocks.len(), 1);
    assert!(md.leaves.iter().all(|l| !l.range.is_empty()));

    // 记号的写法各异时也找得到分段处：空的围栏代码块、0 到 3 个空格的缩进、空记号下的子列表。
    for (text, parts) in [
        ("- ```\n  ```\n\n\n- 乙\n", (1, 1)),
        ("- 甲\n\n\n- ```\n  ```\n- 乙\n", (1, 2)),
        ("1. a\n\n\n 1. b\n", (1, 1)),
        ("- a\n\n\n-\n\n  - sub\n", (1, 2)),
    ] {
        let md = parse(text).with_blank_lines(text);
        let [Block::List(_, upper), blank, Block::List(_, lower)] = md.blocks.as_slice() else {
            panic!("{text:?}: {:?}", md.blocks);
        };
        assert_eq!((upper.len(), lower.len()), parts, "{text:?}");
        assert!(empty(blank), "{text:?}");
    }

    // 嵌套列表中多出的空行插在内层的项里，不分开外层的列表。
    let nested = "- 外一\n  - 内一\n\n\n  - 内二\n- 外二\n";
    let md = parse(nested).with_blank_lines(nested);
    let [Block::List(None, outer)] = md.blocks.as_slice() else {
        panic!("{:?}", md.blocks);
    };
    let Block::List(None, inner) = &outer[0].blocks[1] else {
        panic!("{:?}", outer[0].blocks);
    };
    assert_eq!(inner[0].blocks.len(), 2);
    assert!(empty(&inner[0].blocks[1]));
}

/// 松散任务列表中一项的正文从任务框之后开始，与紧凑的任务列表一致，不含 `[ ] `。
#[test]
fn loose_task_items_start_after_the_task_box() {
    for text in ["- [ ] dd\n- [ ] hh\n", "- [ ] dd\n\n- [ ] hh\n"] {
        let md = parse(text);
        assert_eq!(&text[md.leaves[0].range.clone()], "dd", "{text:?}");
    }
}

/// 标题的锚点按 GitHub 的规则生成：小写，空格换成 `-`，去掉标点，保留下划线、连字符和中文。
#[test]
fn headings_get_github_anchors() {
    assert_eq!(slug("Getting Started!"), "getting-started");
    assert_eq!(slug("安装 winc"), "安装-winc");
    assert_eq!(slug("a_b-c"), "a_b-c");
}

/// 严格换行（#1228）：段落和列表项中的单个换行按空格连接，中日韩文字之间不加空格；行尾两个
/// 空格、反斜杠仍是换行。默认保留换行；局部重解析沿用解析时的方式。
#[test]
fn strict_soft_breaks_join_lines() {
    let text = "first\nsecond  \nthird\\\nfourth\n中文\n接着\n\n- one\n  two\n";
    let shown = |doc: &Markdown| {
        let Block::List(_, items) = &doc.blocks[1] else {
            panic!("expected a list");
        };
        (
            paragraph(&doc.blocks[0]).text.clone(),
            paragraph(&items[0].blocks[0]).text.clone(),
        )
    };
    let joined = parse_with(text, SoftBreaks::Joined);
    assert_eq!(
        shown(&joined),
        (
            "first second\nthird\nfourth 中文接着".into(),
            "one two".into()
        )
    );
    assert_eq!(
        shown(&parse(text)),
        (
            "first\nsecond\nthird\nfourth\n中文\n接着".into(),
            "one\ntwo".into()
        )
    );

    let mut local = joined;
    let next = text.replacen("first", "1st", 1);
    let edited = (0..5, 0..3);
    let line_of = |b: usize| next[..b].matches('\n').count();
    assert!(
        local.reparse_local(edited, (next.len(), usize::MAX), line_of, |r| next[r]
            .to_owned())
    );
    assert_eq!(local, parse_with(&next, SoftBreaks::Joined));
}
