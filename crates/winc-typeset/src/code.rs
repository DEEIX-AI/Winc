//! 代码块的排版：按行切分、着色和折行。

use super::*;

impl Cx<'_, '_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn code(
        &mut self,
        lang: &str,
        text: &str,
        map: &SourceMap,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Vec<Item>,
    ) -> Flow {
        let pad = self.base;
        let size = self.base * 0.85;
        let line_h = (size * 1.45).round();
        let m = self.frame.metrics(Font::mono(size));
        // 行号栏：容得下最大行号的位数，与代码之间隔一个字宽。
        let count = text.split('\n').count();
        let gutter = match self.line_numbers {
            true => (count.to_string().len() + 1) as f32 * m.cell,
            false => 0.0,
        };
        let room = (width - pad * 2.0 - gutter).max(size);
        let language = winc_syntax::find(lang);
        let mut state = language.map_or(winc_syntax::LineState::Normal, |l| l.start_state());
        let bg_at = out.len();
        let mut top = y + pad;
        let mut first_baseline = None;
        let row = Row {
            room,
            size,
            line_h,
            ascent: m.ascent,
            descent: m.descent,
        };
        let mut line_start = 0;
        for (n, line) in text.split('\n').enumerate() {
            let source = map.source(line_start).and_then(|s| u32::try_from(s).ok());
            line_start += line.len() + 1;
            let source = source.unwrap_or(0);
            let piece = self.code_piece(line, source, lang, language, &mut state, row);
            let baseline = top + piece.first_baseline.unwrap_or(0.0);
            first_baseline.get_or_insert(baseline);
            if self.line_numbers {
                // 行号右对齐，不属于块文字：不能选中，也不随复制带出。
                let number = (n + 1).to_string();
                let w = number.len() as f32 * m.cell;
                out.push(Item::Text {
                    x: x + pad + gutter - m.cell - w,
                    baseline,
                    text: number.into(),
                    font: Font::mono(size),
                    // 行号只作定位参考：不透明度取次要色的 60%（取自调参：浅色、深色主题下都能
                    // 看清，又明显淡于代码）。
                    color: self.colors.muted.alpha(self.colors.muted.a * 0.6),
                    span: None,
                });
            }
            self.paste(&piece, x + pad + gutter, top, source, out);
            top += piece.height;
        }
        let height = top + pad - y;
        let rect = Rect::new(x, y, width, height);
        out.insert(
            bg_at,
            Item::Fill {
                rect,
                color: self.colors.code_block,
                radius: 6.0,
            },
        );
        // 放在代码后面：按钮盖在文字上。
        out.push(Item::Code {
            rect,
            text: text.into(),
            diagram: false,
        });
        Flow {
            height,
            first_baseline,
        }
    }

    /// 排代码的一行（见 [`Cx::code_line`]），按内容、行首的词法状态和排法缓存。
    ///
    /// 长代码块改一行、在显示原文的大块里打字时，只重排改了的那一行。`source` 是这一行在原文
    /// 中的位置，取出后粘贴时按它挪；`state` 换成行末的词法状态。
    pub(super) fn code_piece(
        &mut self,
        line: &str,
        source: u32,
        lang: &str,
        language: Option<&'static winc_syntax::Language>,
        state: &mut winc_syntax::LineState,
        row: Row,
    ) -> Arc<memo::Piece> {
        let key = memo::key(|h| {
            line.hash(h);
            state.hash(h);
            lang.hash(h);
            row.room.to_bits().hash(h);
            row.size.to_bits().hash(h);
            row.line_h.to_bits().hash(h);
        });
        self.memo.touch(key);
        if let Some((piece, next)) = self.memo.lines.get(&key) {
            *state = *next;
            return Arc::clone(piece);
        }
        let mut piece =
            self.isolated(|cx, out| cx.code_line(line, Some(source), language, state, row, out));
        piece.source = source;
        let piece = Arc::new(piece);
        self.memo.lines.insert(key, (Arc::clone(&piece), *state));
        piece
    }

    /// 排代码块的一行（坐标从 0 起），太长时在字之间折到下一行；`source` 是这一行在原文中的
    /// 位置（相对顶层块），`state` 是行首的词法状态，排完换成行末的。
    pub(super) fn code_line(
        &mut self,
        line: &str,
        source: Option<u32>,
        language: Option<&'static winc_syntax::Language>,
        state: &mut winc_syntax::LineState,
        row: Row,
        out: &mut Vec<Item>,
    ) -> Flow {
        let chars: Vec<char> = line
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();
        let text_color = self.colors.text;
        // 每个字的颜色：按语法高亮。
        let mut colors = vec![text_color; chars.len()];
        // 过长的行不着色，行末的状态沿用行首的，与编辑区对长行的处理相同：词法分析的耗时不随
        // 一行的长度无限增长。
        if let Some(language) = language.filter(|_| chars.len() <= winc_syntax::MAX_LINE_CHARS) {
            let mut tokens = Vec::new();
            // 制表符与替换制表符的空格各占一个字符，token 的字符偏移与 `chars` 一致。
            *state = winc_syntax::highlight_text(language, line, *state, &mut tokens);
            for token in &tokens {
                let color = (self.token)(token.kind);
                for c in &mut colors[token.start.min(chars.len())..token.end.min(chars.len())] {
                    *c = color;
                }
            }
        }
        // 同一 emoji 序列（如代码中的键帽 `1️⃣`）归入首字符颜色，避免着色边界把序列拆开。
        let emoji_unit_len = |i: usize| -> usize {
            if chars
                .get(i + 1)
                .is_some_and(|&next| winc_emoji::may_join(chars[i], next))
            {
                winc_emoji::sequence_len(chars[i..].iter().copied())
            } else {
                1
            }
        };
        let mut unit_start = 0;
        while unit_start < chars.len() {
            let len = emoji_unit_len(unit_start);
            if len > 1 {
                let color = colors[unit_start];
                colors[unit_start + 1..unit_start + len].fill(color);
            }
            unit_start += len;
        }
        // 同一行同一颜色的字合成一段；代码行与原文逐字节相同（制表符换成的空格也是
        // 一个字节），没有不连续之处。
        #[derive(Default)]
        struct CodeRun {
            text: String,
            advances: Vec<f32>,
            /// 当前段在块文本（`self.chars`）中的起始字符偏移。
            char_offset: usize,
            x: f32,
            color: Option<Color>,
            source: Option<u32>,
            /// 当前段在本行 `chars` 切片中的起始下标。
            line_index: usize,
        }

        let size = row.size;
        let font = Font::mono(size);
        let baseline = |top: f32| top + (row.line_h - row.ascent - row.descent) / 2.0 + row.ascent;
        // 按同色段分别量宽，与每段实际绘制的子串一致。
        let mut widths = Vec::with_capacity(chars.len());
        let mut seg = 0;
        while seg < chars.len() {
            let color = colors[seg];
            let end = seg + colors[seg..].iter().take_while(|&&c| c == color).count();
            widths.extend(self.frame.advances(font, &chars[seg..end]));
            seg = end;
        }
        let mut flush =
            |frame: &mut Frame<'_>, run: &mut CodeRun, end: usize, pen: &mut f32, top: f32| {
                if !run.text.is_empty() {
                    let color = run.color.unwrap_or(text_color);
                    let mut advances = std::mem::take(&mut run.advances);
                    // 同一颜色的段被折行切开时，按实际绘制的子串重新量宽，使光标与绘制一致。
                    let split = (run.line_index > 0 && colors[run.line_index - 1] == color)
                        || (end < chars.len() && colors[end] == color);
                    if split {
                        advances = frame.advances(font, &chars[run.line_index..end]);
                        *pen = run.x + advances.iter().sum::<f32>();
                    }
                    out.push(Item::Text {
                        x: run.x,
                        baseline: baseline(top),
                        text: std::mem::take(&mut run.text).into(),
                        font,
                        color,
                        span: Some(Span {
                            start: run.char_offset,
                            advances: advances.into(),
                            source: run.source,
                            jumps: None,
                        }),
                    });
                }
                run.color = None;
            };
        let (mut top, mut pen) = (0.0, 0.0);
        let mut run = CodeRun::default();
        let mut byte = 0;
        let mut i = 0;
        while i < chars.len() {
            let len = emoji_unit_len(i);
            let unit_w: f32 = widths[i..i + len].iter().sum();
            if run.color.is_some_and(|rc| rc != colors[i]) {
                flush(self.frame, &mut run, i, &mut pen, top);
            }
            // 按 emoji 序列整体折行，即使回退字体给后续字符分配非零宽度也不会拆开序列。
            if pen + unit_w > row.room && pen > 0.0 {
                flush(self.frame, &mut run, i, &mut pen, top);
                top += row.line_h;
                pen = 0.0;
            }
            if run.text.is_empty() {
                run.char_offset = self.chars;
                run.x = pen;
                run.source = source.map(|s| s + byte);
                run.line_index = i;
            }
            run.color = Some(colors[i]);
            for j in i..i + len {
                let c = chars[j];
                let w = widths[j];
                byte += c.len_utf8() as u32;
                run.text.push(c);
                run.advances.push(w);
                self.text.push(c);
                self.chars += 1;
                pen += w;
            }
            i += len;
        }
        flush(self.frame, &mut run, chars.len(), &mut pen, top);
        // 空行留一段没有字的文字：光标在空行上时也有位置可画，块文字里也占一个换行。
        if chars.is_empty() {
            out.push(Item::Text {
                x: 0.0,
                baseline: baseline(0.0),
                text: "".into(),
                font: Font::mono(size),
                color: text_color,
                span: Some(Span {
                    start: self.chars,
                    advances: Arc::new([]),
                    source,
                    jumps: None,
                }),
            });
        }
        // 块文字里空行也占一个换行。
        self.text.push('\n');
        self.chars += 1;
        Flow {
            height: top + row.line_h,
            first_baseline: Some(baseline(0.0)),
        }
    }
}
