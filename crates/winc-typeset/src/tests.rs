//! 排版的测试：折行、标题、表格、任务列表、代码块和链接排出的项。

use super::*;
use cpui_render::Renderer;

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
