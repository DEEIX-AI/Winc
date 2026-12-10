//! 排版的测试：折行、标题、表格、任务列表、代码块和链接排出的项。

use super::*;
use cpui_render::{FontSet, FontSpec, Renderer};

/// 正文颜色。
const TEXT: Color = Color::hex(0x202020);
/// 语法标记的颜色：与正文不同，用于确认代码已着色。
const TOKEN: Color = Color::hex(0x0000ff);

/// 以宽 `width`（逻辑像素）、正文字号 16 排版 `markdown`，返回各顶层块排出的内容和高度。
fn lay(markdown: &str, width: f32) -> Vec<(Out, f32)> {
    lay_with(markdown, width, &HashMap::new())
}

/// 同 [`lay`]，图片按网址在 `images` 中查找。
fn lay_with(markdown: &str, width: f32, images: &HashMap<PathBuf, ImageSlot>) -> Vec<(Out, f32)> {
    let mut renderer = Renderer::offscreen(800.0, 600.0, 1.0, Color::hex(0xffffff)).unwrap();
    lay_in(&mut renderer, markdown, width, images, (0.0, 0.0))
}

/// 同 [`lay_with`]，用 `renderer` 的字体排版。
fn lay_in(
    renderer: &mut Renderer,
    markdown: &str,
    width: f32,
    images: &HashMap<PathBuf, ImageSlot>,
    bleed: (f32, f32),
) -> Vec<(Out, f32)> {
    let parsed = winc_preview::markdown::parse(markdown);
    let toggled = HashSet::new();
    let mut memo = Memo::default();
    let mut laid = Vec::new();
    renderer.draw(|frame| {
        let accent = Color::hex(0x3574f0);
        let mut cx = Cx {
            frame,
            base: 16.0,
            prose: FontKind::Ui,
            token: &|_| TOKEN,
            surface: Color::hex(0xffffff),
            accent,
            colors: Colors::new(TEXT, Color::hex(0x808080), accent, false),
            dark: false,
            images,
            image_path: &|url| (!images.is_empty()).then(|| PathBuf::from(url)),
            wanted: Vec::new(),
            memo: &mut memo,
            toggled: &toggled,
            text: String::new(),
            chars: 0,
            raw: None,
            cell: None,
            preedit: false,
            line_numbers: false,
            tall: f32::INFINITY,
            repeat: 0,
            toggles: HashMap::new(),
            bleed,
            heading_number: None,
        };
        let env = Env {
            color: TEXT,
            depth: 0,
        };
        for block in &parsed.blocks {
            let mut out = Out::default();
            let flow = cx.block(block, 0.0, 0.0, width, env, &mut out);
            laid.push((out, flow.height));
        }
    });
    laid
}

/// 返回 `out` 中文字项的（基线，字号，颜色，文字）。
fn texts(out: &Out) -> Vec<(f32, f32, Color, String)> {
    out.items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                baseline,
                font,
                color,
                text,
                ..
            } => Some((*baseline, font.size, *color, text.to_string())),
            _ => None,
        })
        .collect()
}

/// 返回不同基线的个数，即文字的行数。
fn lines(out: &Out) -> usize {
    let mut baselines: Vec<i32> = texts(out).iter().map(|t| t.0.round() as i32).collect();
    baselines.sort_unstable();
    baselines.dedup();
    baselines.len()
}

/// 伸缩箭头的箭身随上下标注中较宽的一个伸长。
#[test]
fn extensible_arrows_stretch_to_the_wider_label() {
    let shaft = |src| {
        let laid = lay(src, 800.0);
        (laid[0].0.items.iter())
            .find_map(|item| match item {
                Item::Path { strokes, .. } => match strokes.first() {
                    Some(Stroke::Line(x1, _, x2, _)) => Some(x2 - x1),
                    _ => None,
                },
                _ => None,
            })
            .unwrap()
    };
    let short = shaft(r"$$\xrightarrow{a}$$");
    assert!(short > 0.0);
    assert!(shaft(r"$$\xrightarrow{abcdefghij}$$") > short);
    assert!(shaft(r"$$\xLeftarrow[abcdefghij]{a}$$") > short);
}

#[test]
fn paragraphs_wrap_to_the_width() {
    let text = "word ".repeat(60);
    let wide = lay(&text, 4000.0);
    let narrow = lay(&text, 200.0);
    assert_eq!(lines(&wide[0].0), 1);
    assert!(lines(&narrow[0].0) > 3, "{}", lines(&narrow[0].0));
    // 行数增加时高度随之增加。
    assert!(narrow[0].1 > wide[0].1 * 3.0);
}

#[test]
fn text_items_end_where_they_are_drawn() {
    // 测试字体中 AV 之间有字距调整，结果不随系统字体变化；其中没有的字回退到系统字体。
    let mut fonts = FontSet::default();
    fonts.ui.insert(
        0,
        FontSpec::Bytes(include_bytes!("../tests/fonts/kerning.ttf")),
    );
    let white = Color::hex(0xffffff);
    let mut renderer = Renderer::offscreen_with(800.0, 600.0, 1.0, white, &fonts).unwrap();
    // 字距、行内代码两侧、样式交界处的标点、折行和硬换行。
    for (markdown, width) in [
        ("AV **bold** `AV` AV", 600.0),
        (
            "AA 带来双重好处——不仅**单块解压时间砍半**，还能并行解压。",
            600.0,
        ),
        ("他说<b>“OK</b>”，**中文**——*English*", 80.0),
        ("中文  \n——English", 600.0),
    ] {
        let laid = lay_in(&mut renderer, markdown, width, &HashMap::new(), (0.0, 0.0));
        renderer.draw(|frame| {
            for item in &laid[0].0.items {
                if let Item::Text {
                    x,
                    baseline,
                    text,
                    font,
                    color,
                    span: Some(span),
                } = item
                {
                    // 下一段从量出的终点开始画：两者不同时文字重叠或留出空隙。
                    let end = text.draw(frame, *font, (*x, *baseline), *color, frame.bounds());
                    let measured = x + span.advances.iter().sum::<f32>();
                    assert!(
                        (end - measured).abs() < 0.01,
                        "{markdown}：{text:?} 画到 {end}，量出 {measured}"
                    );
                }
            }
        });
    }
}

#[test]
fn punctuation_follows_the_whole_sentence_across_styles() {
    // （Markdown，标点所在的整句）：硬换行之后的文字自成一句。
    for (markdown, sentence) in [
        ("**中文**——English", "中文——English"),
        ("中文<b>——</b>English", "中文——English"),
        ("他说<b>“OK</b>”", "他说“OK”"),
        ("中文  \n——English", "——English"),
    ] {
        let mut renderer = Renderer::offscreen(800.0, 600.0, 1.0, Color::hex(0xffffff)).unwrap();
        let laid = lay_in(&mut renderer, markdown, 600.0, &HashMap::new(), (0.0, 0.0));
        renderer.draw(|frame| {
            for item in &laid[0].0.items {
                let Item::Text {
                    text,
                    font,
                    span: Some(span),
                    ..
                } = item
                else {
                    continue;
                };
                if !text.contains(['—', '“', '”']) {
                    continue;
                }
                let at = sentence.find(&**text).unwrap();
                let expected = frame.advances_in(*font, sentence, at..at + text.len());
                let same = span.advances.len() == expected.len()
                    && span
                        .advances
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| (a - b).abs() < 0.01);
                assert!(
                    same,
                    "{markdown}：{text:?} {:?} != {expected:?}",
                    span.advances
                );
            }
        });
    }
}

#[test]
fn headings_are_larger_than_body_text_and_record_anchors() {
    let laid = lay("# Getting Started\n\nbody\n", 600.0);
    let (heading, body) = (&laid[0].0, &laid[1].0);
    assert!(texts(heading)[0].1 > texts(body)[0].1);
    assert_eq!(heading.anchors.len(), 1);
    assert_eq!(heading.anchors[0].0, "getting-started");
    assert!(body.anchors.is_empty());
}

#[test]
fn tables_wider_than_the_text_scroll_sideways() {
    let cell = "a-long-unbreakable-cell-value";
    let row = format!("| {} |\n", [cell; 8].join(" | "));
    let rule = format!("|{}\n", "---|".repeat(8));
    let laid = lay(&format!("{row}{rule}{row}"), 300.0);
    assert_eq!(laid[0].0.scrolls.len(), 1);
    assert!(laid[0].0.scrolls[0].max() > 0.0);
}

#[test]
fn task_list_items_have_checkboxes() {
    let laid = lay("- [x] done\n- [ ] todo\n", 600.0);
    let checks: Vec<bool> = laid[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Check { checked, .. } => Some(*checked),
            _ => None,
        })
        .collect();
    assert_eq!(checks, [true, false]);
}

#[test]
fn code_blocks_keep_their_text_and_are_highlighted() {
    let laid = lay("```rust\nfn main() {}\n```\n", 600.0);
    let out = &laid[0].0;
    let code = out.items.iter().find_map(|item| match item {
        Item::Code { text, diagram, .. } => Some((text.to_string(), *diagram)),
        _ => None,
    });
    let (text, diagram) = code.expect("代码块排出一个 `Item::Code`");
    assert!(text.contains("fn main() {}"), "{text:?}");
    assert!(!diagram);
    // 关键字按语法标记的颜色绘制。
    assert!(texts(out).iter().any(|t| t.2 == TOKEN));
}

#[test]
fn the_code_of_a_fenced_block_is_the_text_between_its_fences() {
    assert_eq!(
        fenced_code("```rust\nfn a() {}\n\nfn b() {}\n```"),
        "fn a() {}\n\nfn b() {}"
    );
    // 还没有结尾围栏：到末尾为止。
    assert_eq!(fenced_code("```\nlet x = 1;"), "let x = 1;");
    for empty in ["```", "```\n```", "```\n"] {
        assert_eq!(fenced_code(empty), "", "{empty:?}");
    }
}

#[test]
fn links_cover_their_text() {
    let laid = lay("see [the site](https://example.com) for more\n", 600.0);
    let link = laid[0].0.items.iter().find_map(|item| match item {
        Item::Link { rect, url, .. } => Some((*rect, url.to_string())),
        _ => None,
    });
    let (rect, url) = link.expect("链接排出一个 `Item::Link`");
    assert_eq!(url, "https://example.com");
    assert!(rect.w > 0.0 && rect.h > 0.0);
}

#[test]
fn emoji_sequences_are_laid_out_as_one_piece() {
    let spans = |out: &Out| -> Vec<(String, Vec<f32>)> {
        out.items
            .iter()
            .filter_map(|item| match item {
                Item::Text { text, span, .. } => {
                    Some((text.to_string(), span.as_ref()?.advances.to_vec()))
                }
                _ => None,
            })
            .collect()
    };
    let family = "👨\u{200d}👩\u{200d}👧";
    for (markdown, unit) in [
        (format!("a {family} b"), family),
        ("a 👍\u{1f3fd} b".to_owned(), "👍\u{1f3fd}"),
        ("a ⚠\u{fe0f} b".to_owned(), "⚠\u{fe0f}"),
        (format!("```\na {family} b\n```"), family),
    ] {
        let laid = lay(&markdown, 600.0);
        let found = spans(&laid[0].0);
        let (text, advances) = found.iter().find(|(text, _)| text.contains(unit)).unwrap();
        assert_eq!(advances.len(), text.chars().count(), "{markdown:?}");
        // 序列的宽度记在第一个字符上，其余字符为 0；没有 emoji 字体时各字符仍有自己的宽度，
        // 不做比较。
        let at = text[..text.find(unit).unwrap()].chars().count();
        let members = &advances[at + 1..at + unit.chars().count()];
        if members.iter().all(|&w| w == 0.0) {
            assert!(advances[at] > 0.0, "{markdown:?}");
        }
    }
    // 很窄时在序列前后折行，序列中间不折：每一行的文字要么含整个序列，要么不含其中的字符。
    let laid = lay(&format!("word {family} word {family} word"), 40.0);
    for (_, _, _, text) in texts(&laid[0].0) {
        let inside = text.chars().filter(|c| family.contains(*c)).count();
        assert!(inside % family.chars().count() == 0, "{text:?}");
    }
}

/// 预览很窄时图的字号停在下限，不再随宽度缩小：虚线的线段长度随字号缩小，线段数随之暴增。
#[test]
fn narrow_previews_keep_diagram_strokes_bounded() {
    let source = "```mermaid\nsequenceDiagram\n\
        autonumber\n\
        participant 前端\n\
        participant Frontend\n\
        participant API\n\
        前端->>Frontend: json入参\n\
        Frontend->>API: 原始入参\n\
        API-->>Frontend: 返回，结果（新版）\n\
        Frontend-->>前端: json数据\n\
        ```\n";
    let laid = lay(source, 1.0);
    let strokes: usize = (laid[0].0.items.iter())
        .map(|item| match item {
            Item::Path { strokes, .. } => strokes.len(),
            _ => 0,
        })
        .sum();
    assert!((1..1_000).contains(&strokes), "{strokes} strokes");
}

/// 状态图中往返和并排的连线上的文字不重叠。
#[test]
fn edge_labels_do_not_overlap() {
    let source = "```mermaid\nstateDiagram-v2\n\
        [*] --> queued: 提交通过校验\n\
        [*] --> succeeded: 输入与通过验收的旧任务完全相同（复用结果）\n\
        queued --> running: worker 领取（没有租约）\n\
        running --> queued: 租约过期（worker 失联），重试次数未用完\n\
        queued --> canceled: 取消\n\
        running --> canceled: 心跳发现取消，终止 pi 容器\n\
        queued --> failed: 排队超过截止时间（expired）\n\
        running --> succeeded: 有结果（passed 或 degraded）\n\
        running --> failed: 拿不出结果（input_error / refused / system_error）\n\
        canceled --> [*]\nsucceeded --> [*]\nfailed --> [*]\n```\n";
    let laid = lay(source, 900.0);
    // 按字号估算文字宽度：汉字为一个字号，其余字符为半个字号。
    let boxes: Vec<(String, Rect)> = laid[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                x,
                baseline,
                text,
                font,
                ..
            } => {
                let size = font.size;
                let w: f32 = text
                    .chars()
                    .map(|c| if c.is_ascii() { size * 0.5 } else { size })
                    .sum();
                Some((
                    text.to_string(),
                    Rect::new(*x, baseline - size * 0.8, w, size),
                ))
            }
            _ => None,
        })
        .collect();
    assert!(boxes.iter().any(|(t, _)| t.contains("领取")), "{boxes:?}");
    for (i, (a, ra)) in boxes.iter().enumerate() {
        for (b, rb) in &boxes[i + 1..] {
            let r = ra.inset(1.0, 1.0).intersect(rb.inset(1.0, 1.0));
            assert!(r.w <= 0.0 || r.h <= 0.0, "「{a}」和「{b}」重叠");
        }
    }
}

/// 回归：行内代码排在行尾、整段换到下一行时，开头的留白留在上一行，画成一块空的底色。
#[test]
fn inline_code_moves_to_the_next_line_with_its_padding() {
    let markdown =
        "修复分支：`fix/review-findings`（自 `perf/large-file-loading` 拉出，十个提交，未推送）";
    for width in (160..520).step_by(4) {
        let laid = lay(markdown, width as f32);
        let fills = laid[0].0.items.iter().filter_map(|item| match item {
            Item::Fill { rect, .. } => Some(*rect),
            _ => None,
        });
        for rect in fills {
            assert!(rect.w > 8.0, "宽 {width} 时有一块空的代码底色：{rect:?}");
        }
    }
}

#[test]
fn drift_moves_positions_after_the_first_edit() {
    // 在第 10 个字节处插入 3 个字节。
    let drift = Drift { from: 10, delta: 3 };
    assert_eq!(drift.moved(9), 9);
    assert_eq!(drift.moved(10), 13);
    assert_eq!(drift.moved_start(10), 10);
    assert_eq!(drift.moved_start(11), 14);
    // 删去第 10 至 15 个字节：其中的位置落在改动处。
    let drift = Drift {
        from: 10,
        delta: -5,
    };
    assert_eq!(drift.moved(12), 10);
    assert_eq!(drift.moved(20), 15);
    // 顶层块的起点在改动之后时整块移动，块内的相对位置不变。
    assert_eq!(drift.within(4), Drift { from: 6, delta: -5 });
    assert_eq!(drift.within(11), Drift::NONE);
    assert_eq!(Drift::NONE.moved(usize::MAX - 1), usize::MAX - 1);
}

#[test]
fn a_live_cell_hides_its_padding_and_shows_typed_spaces() {
    fn shown(segment: &str, caret: usize) -> Option<&str> {
        table::cell_content(segment, caret).map(|range| &segment[range])
    }
    // 光标在边距中或文字中：只显示文字。
    assert_eq!(shown(" 甲 ", 0), Some("甲"));
    assert_eq!(shown(" 甲 ", 1), Some("甲"));
    assert_eq!(shown(" 甲 ", 5), Some("甲"));
    // 在末尾输入的空格显示到光标为止。
    assert_eq!(shown(" 甲   ", 5), Some("甲 "));
    assert_eq!(shown(" 甲   ", 4), Some("甲"));
    // 在开头输入的空格在光标位于开头的空白中时显示。
    assert_eq!(shown("   甲 ", 3), Some("  甲"));
    assert_eq!(shown("   甲 ", 6), Some("甲"));
    // 没有边距、全为空白。
    assert_eq!(shown("甲", 0), Some("甲"));
    assert_eq!(shown("   ", 1), None);
}

/// 返回 `out` 中文字项的（左端，文字）。
fn placed(out: &Out) -> Vec<(f32, String)> {
    out.items
        .iter()
        .filter_map(|item| match item {
            Item::Text { x, text, .. } => Some((*x, text.to_string())),
            _ => None,
        })
        .collect()
}

#[test]
fn text_after_shaped_scripts_starts_where_the_shaped_text_ends() {
    let mut renderer = Renderer::offscreen(10.0, 10.0, 1.0, Color::hex(0xffffff)).unwrap();
    for lead in ["किताब पढ़ो ", "สวัสดีครับ ", "e\u{301}te\u{301} "]
    {
        let laid = lay(&format!("{lead}**x**"), 800.0);
        let items = placed(&laid[0].0);
        let bold = items
            .iter()
            .find(|(_, text)| text == "x")
            .expect("粗体的 x");
        let mut width = 0.0;
        renderer.draw(|frame| width = frame.measure(Font::ui(16.0), lead));
        assert!(
            (bold.0 - width).abs() < 0.01,
            "{lead}：{} ≠ {width}",
            bold.0
        );
    }
}

#[test]
fn wrapped_thai_lines_start_on_a_consonant() {
    // 泰文的词之间不写空格，只能强制断行；元音符号和声调符号不放在行首。
    let laid = lay(&"กี่ที่นี่".repeat(30), 120.0);
    let lines: Vec<String> = placed(&laid[0].0)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert!(lines.len() > 3, "{lines:?}");
    for line in &lines {
        let first = line.chars().next().unwrap();
        assert!(matches!(first, 'ก' | 'ท' | 'น'), "{line}");
    }
    assert_eq!(lines.concat(), "กี่ที่นี่".repeat(30));
}

#[test]
fn thai_paragraphs_wrap_between_words() {
    let laid = lay(&"สวัสดีครับ".repeat(20), 150.0);
    let lines: Vec<String> = placed(&laid[0].0)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert!(lines.len() > 3, "{lines:?}");
    for line in &lines {
        assert!(
            line.starts_with("สวัสดี") || line.starts_with("ครับ"),
            "{line}"
        );
    }
}

/// 回归（#927）：连续的全角标点、emoji 之后的间距随上下文变化。段落和代码块折行切开的各段从
/// 整段中截取，画出的终点与量出的宽度一致，光标能到达行尾。
#[test]
fn split_text_ends_where_it_was_measured() {
    let text = "追踪（（tracing））：记录每次调用 🔍 追踪（（tracing））：记录";
    for markdown in [text.to_owned(), format!("```\n{text}\n```")] {
        let mut renderer = Renderer::offscreen(800.0, 600.0, 1.0, Color::hex(0xffffff)).unwrap();
        let laid = lay_in(&mut renderer, &markdown, 150.0, &HashMap::new(), (0.0, 0.0));
        let mut pieces = 0;
        renderer.draw(|frame| {
            for item in &laid[0].0.items {
                if let Item::Text {
                    x,
                    baseline,
                    text,
                    font,
                    span: Some(span),
                    ..
                } = item
                {
                    let end = text.draw(frame, *font, (*x, *baseline), TEXT, frame.bounds());
                    let measured = x + span.advances.iter().sum::<f32>();
                    assert!((end - measured).abs() < 0.01, "{markdown}: {:?}", &**text);
                    pieces += 1;
                }
            }
        });
        assert!(pieces > 2, "{markdown}");
    }
}
