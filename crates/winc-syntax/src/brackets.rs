//! 括号对：找出不在注释和字符串中的括号，给出配对关系、嵌套层级，以及括号对引导线的位置。
//!
//! 解析结果按行缓存。一行只在文本、行首词法状态、语言或 Tab 宽度变化时重新分析，每次更新最多
//! 分析 [`ParseContext::budget`] 行，其余留到下次更新；配对关系从第一处变化的行起重建。文档中的
//! 一处连续改动只需重新分析改动所在的行到未改动的后缀之间的各行，其余行沿用缓存。
//!
//! 参与配对的是 `()`、`[]`、`{}`。位于注释、字符串和转义序列中的括号由逐行词法分析的
//! token 判断，与语法着色使用同一套规则。

use std::ops::Range;

use winc_core::text::{self, Lines, MAX_LINE_BYTES};

use crate::{Language, LineState, MAX_LINE_CHARS, Token, TokenKind};

/// `brackets`、`stack` 等表中表示「没有」的下标。
const NONE: u32 = u32::MAX;

/// 参与配对的括号：（开括号，闭括号），类型序号为在表中的下标。
const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// 返回字符 `c` 的括号类型；不是 [`PAIRS`] 中的括号时为 `None`。
fn bracket_kind(c: char) -> Option<BracketKind> {
    PAIRS.iter().enumerate().find_map(|(ty, &(open, close))| {
        (c == open || c == close).then_some(BracketKind {
            ty: ty as u8,
            open: c == open,
        })
    })
}

/// 一个字符的括号类型。
#[derive(Debug, Clone, Copy)]
struct BracketKind {
    /// 在 [`PAIRS`] 中的下标。
    ty: u8,
    /// 是否开括号。
    open: bool,
}

/// 文档中的一个位置：行号（从 0 起）和行内字符序号（从 0 起）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BracketPosition {
    /// 行号（从 0 起）。
    pub line: usize,
    /// 行内字符序号（从 0 起）。
    pub col: usize,
}

/// 文档中一个括号的解析结果。
///
/// 层级是括号所在的嵌套深度：最外层的开括号为 0，闭括号与其配对的开括号同级。没有配对的
/// 开括号是「未闭合」，没有配对的闭括号是「未开启」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedBracket {
    /// 括号的位置。
    pub position: BracketPosition,
    /// 括号字符。
    pub ch: char,
    /// 是否开括号。
    pub open: bool,
    /// 嵌套深度（从 0 起）。
    pub level: u32,
    /// 配对括号的位置；未闭合或未开启时为 `None`。
    pub pair: Option<BracketPosition>,
}

/// 一对括号及其引导线的位置。
///
/// 开、闭括号不在同一行时提供竖线所在的列；在同一行内闭合时也提供，但只画横线（见
/// [`Guide::single_line`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guide {
    /// 括号对的嵌套深度（从 0 起）。
    pub level: u32,
    /// 开括号的位置。
    pub open: BracketPosition,
    /// 闭括号的位置。
    pub close: BracketPosition,
    /// 开括号所在的显示列（从 0 起）。
    pub open_cells: u32,
    /// 闭括号所在的显示列（从 0 起）。
    pub close_cells: u32,
    /// 竖线所在的显示列：开括号、闭括号和括号内各行缩进的最小值。
    pub cells: u32,
    /// 是否在同一行内闭合：这样的括号对只画一条横线，不画竖线。
    pub single_line: bool,
}

impl Guide {
    /// 竖线是否与开括号对齐，即开括号所在行不需要横向引导线。
    pub fn open_aligned(&self) -> bool {
        self.cells >= self.open_cells
    }

    /// 竖线是否与闭括号对齐，即闭括号所在行不需要横向引导线。
    pub fn close_aligned(&self) -> bool {
        self.cells >= self.close_cells
    }
}

/// 一个括号在文档中的位置、配对关系和引导线列。
#[derive(Debug)]
struct Bracket {
    line: u32,
    col: u32,
    /// 字符所在的显示列。
    cells: u32,
    /// 括号类型序号，见 [`PAIRS`]。
    ty: u8,
    open: bool,
    /// 所在的嵌套深度（从 0 起）。
    level: u32,
    /// 配对括号在本表中的下标；没有配对时为 [`NONE`]。
    partner: u32,
    /// 所在括号对的开括号（本表中的下标）；最外层时为 [`NONE`]。
    parent: u32,
    /// 开括号入栈时外层括号的最小缩进（见 [`OpenBracket::min_indent`]）：该括号出栈之前外层的
    /// 值不变，从中间一行起重建配对关系时据此恢复栈。闭括号不使用。
    outer_min: u32,
    /// 引导线所在的显示列；单行括号对和未闭合的括号不使用。
    guide: u32,
}

/// 尚未配对的括号及其内容的最小缩进。
#[derive(Debug, Clone, Copy)]
struct OpenBracket {
    /// `Brackets::brackets` 中的下标。
    index: u32,
    /// 该括号位于栈顶时各行的缩进与已出栈的更内层括号的最小缩进，两者中的最小值；还没有
    /// 内容行时为 [`NONE`]。出栈时并入下一层，因此栈顶以下的各项不随每行更新。
    min_indent: u32,
}

/// 一行中检出的括号。
#[derive(Debug, Clone, Copy)]
struct RawBracket {
    /// 行内字符序号。
    col: u32,
    /// 字符所在的显示列。
    cells: u32,
    ty: u8,
    open: bool,
}

/// 一行的词法状态和检出的括号。
#[derive(Debug)]
struct LineRecord {
    /// 行首的词法状态。
    start: LineState,
    /// 下一行行首的词法状态。
    end: LineState,
    /// 行首非空白字符所在的显示列；整行只有空白时为 `None`。
    indent: Option<u32>,
    brackets: Box<[RawBracket]>,
}

/// 更新解析结果所需的参数。
#[derive(Debug, Clone, Copy)]
pub struct ParseContext {
    /// 词法分析使用的语言。
    pub language: &'static Language,
    /// Tab 的显示宽度（显示列）。
    pub tab_width: usize,
    /// 文档版本。
    pub revision: u64,
    /// 自上次更新以来第一处可能改动的行。
    pub first_changed_line: usize,
    /// 未改动内容在新文档中的起始行；旧文档中的对应行按行数差算出。
    ///
    /// 为 `None` 时从 `first_changed_line` 起重新分析到文档末尾。
    pub reuse: Option<usize>,
    /// 本次更新最多分析的行数；其余的行留到下次更新（见 [`Brackets::pending`]）。
    pub budget: usize,
}

/// 一个文档的括号对解析结果。
#[derive(Debug)]
pub struct Brackets {
    /// 词法分析使用的语言。
    language: &'static Language,
    /// Tab 的显示宽度（显示列）。
    tab_width: usize,
    /// 上次更新时的文档版本。
    revision: u64,
    /// 是否已经解析过：新建的结果还没有各行记录，不能因为版本相同就跳过。
    parsed: bool,
    /// 上次更新时重新分析的行数。
    analyzed: usize,
    /// 各行的词法状态和括号，行数与文档相同。尚未分析的行是空记录，或是沿用的旧记录。
    lines: Vec<LineRecord>,
    /// 已按当前内容分析过的开头行数：其后的行有待分析或核对行首词法状态。
    checked: usize,
    /// 此行及之后的记录各自与上一条记录衔接（行首状态等于上一行的行尾状态），之前未分析的行
    /// 必须分析，不能因行首状态相同而沿用。
    scan_until: usize,
    /// 全部括号，按位置排列。
    brackets: Vec<Bracket>,
    /// 每行行首最内层的开括号（`brackets` 中的下标）；没有时为 [`NONE`]。
    line_open: Vec<u32>,
    /// 每行行首、计入该行缩进之前栈顶的最小缩进（见 [`OpenBracket::min_indent`]）。
    line_min: Vec<u32>,
    /// 每行第一个括号的下标；末尾多一项，为最后一行的最后一个括号之后。
    line_first: Vec<u32>,
    /// 组装配对关系时使用的开括号栈，保留容量。
    stack: Vec<OpenBracket>,
    /// 栈中每种括号类型各有几个开括号：没有时不必扫描整个栈。
    open_counts: [u32; PAIRS.len()],
}

impl Brackets {
    /// 创建空的解析结果。
    pub fn new(language: &'static Language, tab_width: usize) -> Self {
        Self {
            language,
            tab_width,
            revision: 0,
            parsed: false,
            analyzed: 0,
            lines: Vec::new(),
            checked: 0,
            scan_until: 0,
            brackets: Vec::new(),
            line_open: Vec::new(),
            line_min: Vec::new(),
            line_first: Vec::new(),
            stack: Vec::new(),
            open_counts: [0; PAIRS.len()],
        }
    }

    /// 返回上次更新时的文档版本。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// 解析参数是否与给定的相同。
    fn matches(&self, language: &Language, tab_width: usize) -> bool {
        self.language.id == language.id && self.tab_width == tab_width
    }

    /// 是否还有尚未分析的行：需要再次调用 [`Self::update`]，期间的配对关系是近似的。
    pub fn pending(&self) -> bool {
        self.checked < self.lines.len()
    }

    /// 按文档当前内容更新解析结果，最多分析 `context.budget` 行。
    ///
    /// 语言或 Tab 宽度变化时丢弃全部缓存。版本和参数都没变、且已全部分析时不做任何事。
    pub fn update(&mut self, text: &impl Lines, context: &ParseContext) {
        let ParseContext {
            language,
            tab_width,
            revision,
            budget,
            ..
        } = *context;
        let current = self.parsed && self.revision == revision && self.matches(language, tab_width);
        if current && !self.pending() {
            self.analyzed = 0;
            return;
        }
        if !current {
            self.follow_edit(text.line_count(), context);
        }
        // 之前的行与上次组装时相同，配对关系从这里起重建。
        let from = self.checked;
        self.revision = revision;
        self.parsed = true;
        self.analyzed = self.scan(text, budget);
        self.assemble(from);
    }

    /// 按改动提示调整各行记录，使行数与新文档 `line_count` 行一致。
    ///
    /// 改动所在的行换成空记录，未改动的后缀整体移动，两者都留给 [`Self::scan`] 核对。
    fn follow_edit(&mut self, line_count: usize, context: &ParseContext) {
        let params_changed = !self.parsed || !self.matches(context.language, context.tab_width);
        if params_changed {
            self.language = context.language;
            self.tab_width = context.tab_width;
            self.lines.clear();
            self.checked = 0;
            self.scan_until = 0;
        }
        let first = context
            .first_changed_line
            .min(line_count)
            .min(self.lines.len());
        let old_count = self.lines.len();
        // 复用的后缀必须与改动后的文档行数一致，且不能伸进改动的各行。
        let reuse = context.reuse.and_then(|new_line| {
            let old_line = (new_line as i64) - (line_count as i64 - old_count as i64);
            (0 <= old_line
                && new_line <= line_count
                && first <= new_line
                && first <= old_line as usize
                && line_count - new_line == old_count - old_line as usize)
                .then_some((new_line, old_line as usize))
        });
        let blank = || LineRecord {
            start: context.language.start_state(),
            end: context.language.start_state(),
            indent: None,
            brackets: Box::new([]),
        };
        match reuse {
            Some((new_line, old_line)) => {
                let suffix = self.lines.split_off(old_line);
                self.lines.truncate(first);
                self.lines.resize_with(new_line, blank);
                self.lines.extend(suffix);
                // 尚未分析完时，已分析的部分与沿用的记录在 `checked` 处不一定衔接，该行之前同样
                // 必须分析。旧范围随后缀移动，落在改动中的并入改动的范围。
                let until = if self.checked < old_count {
                    self.scan_until.max(self.checked)
                } else {
                    self.scan_until
                };
                self.scan_until = match until {
                    until if until <= old_line => new_line,
                    until => until - old_line + new_line,
                };
            }
            None => {
                self.lines.truncate(first);
                self.lines.resize_with(line_count, blank);
                self.scan_until = line_count;
            }
        }
        self.checked = self.checked.min(first);
    }

    /// 从第一行未核对的行起逐行分析，最多 `budget` 行；返回分析的行数。
    ///
    /// 遇到行首词法状态与沿用的记录相同、且之后没有必须分析的行时，其余各行全部沿用。
    fn scan(&mut self, text: &impl Lines, budget: usize) -> usize {
        let mut scanner = Scanner::new(self.language, self.tab_width);
        let mut state = match self.checked.checked_sub(1) {
            Some(line) => self.lines[line].end,
            None => self.language.start_state(),
        };
        let mut analyzed = 0;
        while self.checked < self.lines.len() {
            let line = self.checked;
            if line >= self.scan_until && self.lines[line].start == state {
                self.checked = self.lines.len();
                break;
            }
            if analyzed == budget {
                break;
            }
            let record = scanner.analyze(text, line, state);
            state = record.end;
            self.lines[line] = record;
            self.checked += 1;
            analyzed += 1;
        }
        if !self.pending() {
            self.scan_until = 0;
        }
        analyzed
    }

    /// 返回第 `line` 行行首仍处于打开状态的括号对的开括号，从最内层到最外层。
    ///
    /// 结果可能包含未闭合的开括号：它们的引导线不绘制，但其中的括号对仍按各自的层级绘制。
    pub fn enclosing(&self, line: usize) -> Enclosing<'_> {
        Enclosing {
            brackets: &self.brackets,
            next: self.line_open.get(line).copied().unwrap_or(NONE),
        }
    }

    /// 返回第 `line` 行上开始的括号的开括号下标，按出现顺序；包括同一行内闭合的括号对。
    ///
    /// 调用方用 [`Brackets::guide`] 过滤掉没有引导线的括号对。
    pub fn opening_on(&self, line: usize) -> OpeningOn<'_> {
        let start = self.line_first.get(line).copied().unwrap_or(NONE);
        let end = self.line_first.get(line + 1).copied().unwrap_or(NONE);
        let (start, end) = if start == NONE || end == NONE {
            (0, 0)
        } else {
            (start as usize, end as usize)
        };
        OpeningOn {
            brackets: &self.brackets,
            next: start,
            end,
            line,
        }
    }

    /// 返回开括号 `open` 所属括号对的引导线；没有配对时为 `None`。
    pub fn guide(&self, open: u32) -> Option<Guide> {
        let bracket = self.brackets.get(open as usize)?;
        if !bracket.open || bracket.partner == NONE {
            return None;
        }
        let close = &self.brackets[bracket.partner as usize];
        Some(Guide {
            level: bracket.level,
            open: BracketPosition {
                line: bracket.line as usize,
                col: bracket.col as usize,
            },
            close: BracketPosition {
                line: close.line as usize,
                col: close.col as usize,
            },
            open_cells: bracket.cells,
            close_cells: close.cells,
            cells: bracket.guide,
            single_line: bracket.line == close.line,
        })
    }

    /// 返回包含位置 `line` 行 `col` 列（光标位于该字符之前）的最内层括号对的开括号。
    ///
    /// 同一行内闭合的括号对也算：光标在 `foo(a|)` 中时取圆括号，而不是外层跨行的括号对。
    pub fn innermost_pair_at(&self, line: usize, col: usize) -> Option<u32> {
        let mut best: Option<u32> = None;
        for open in self.opening_on(line) {
            let bracket = &self.brackets[open as usize];
            if bracket.partner == NONE {
                continue;
            }
            if self.contains(open, line, col) {
                let deeper = best.is_none_or(|id| self.brackets[id as usize].level < bracket.level);
                if deeper {
                    best = Some(open);
                }
            }
        }
        if best.is_some() {
            return best;
        }
        self.enclosing(line).find(|&open| {
            self.brackets[open as usize].partner != NONE && self.contains(open, line, col)
        })
    }

    /// 返回与行范围 `lines` 相交的全部多行括号对，按开括号位置排列。
    pub fn pairs_in(&self, lines: Range<usize>) -> Vec<Guide> {
        let mut out = Vec::new();
        if lines.is_empty() {
            return out;
        }
        for line in lines.clone() {
            for open in self.opening_on(line) {
                if let Some(guide) = self.guide(open)
                    && !guide.single_line
                {
                    out.push(guide);
                }
            }
        }
        // 范围以前打开、仍在范围以内的括号对。
        for open in self.enclosing(lines.start) {
            if let Some(guide) = self.guide(open)
                && !guide.single_line
                && guide.open.line < lines.start
                && lines.start <= guide.close.line
            {
                out.push(guide);
            }
        }
        out.sort_by_key(|guide| (guide.open.line, guide.open.col));
        out.dedup_by_key(|guide| (guide.open.line, guide.open.col));
        out
    }

    /// 返回文档中全部括号的解析结果，按位置排列。
    pub fn parsed(&self) -> Vec<ParsedBracket> {
        (0..self.brackets.len() as u32)
            .map(|index| self.parsed_at(index))
            .collect()
    }

    /// 返回第 `line` 行的第一个非空白字符所在的显示列；整行只有空白时为 `None`。
    pub fn indent(&self, line: usize) -> Option<u32> {
        self.lines.get(line).and_then(|record| record.indent)
    }

    /// 返回下标为 `index` 的括号的解析结果。
    fn parsed_at(&self, index: u32) -> ParsedBracket {
        let bracket = &self.brackets[index as usize];
        let pair = (bracket.partner != NONE).then(|| {
            let partner = &self.brackets[bracket.partner as usize];
            BracketPosition {
                line: partner.line as usize,
                col: partner.col as usize,
            }
        });
        let (open, close) = PAIRS[bracket.ty as usize];
        let ch = if bracket.open { open } else { close };
        ParsedBracket {
            position: BracketPosition {
                line: bracket.line as usize,
                col: bracket.col as usize,
            },
            ch,
            open: bracket.open,
            level: bracket.level,
            pair,
        }
    }

    /// 位置 (`line`, `col`) 是否在开括号 `open` 所属的括号对内。
    fn contains(&self, open: u32, line: usize, col: usize) -> bool {
        let bracket = &self.brackets[open as usize];
        if bracket.partner == NONE {
            return false;
        }
        let close = &self.brackets[bracket.partner as usize];
        let at = (line, col);
        (bracket.line as usize, bracket.col as usize) <= at
            && at <= (close.line as usize, close.col as usize)
    }

    /// 从第 `from` 行起按行记录重建括号的配对关系、层级、引导线列和每行行首的栈顶；之前各行的
    /// 结果沿用，栈按第 `from` 行行首的栈顶和各括号记下的外层最小缩进恢复。
    ///
    /// 组装时顺带维护每个开括号内各行的最小缩进：每行行首的缩进只计入栈顶，括号出栈时并入
    /// 下一层，代价与重建的行数和括号数之和成正比，不随未闭合括号的数量增长。配对时取最小缩进、
    /// 开括号列和闭括号列中的最小值，即竖线所在的列。
    fn assemble(&mut self, from: usize) {
        let lines = self.lines.len();
        // 上次组装的结果只记到各行行首：从文档末尾起重建时退回到上次的最后一行。
        let from = from.min(self.line_open.len().saturating_sub(1));
        self.stack.clear();
        self.open_counts = [0; PAIRS.len()];
        let cut = self.line_first.get(from).map_or(0, |&first| first as usize);
        let mut next = self.line_open.get(from).copied().unwrap_or(NONE);
        let mut min_indent = self.line_min.get(from).copied().unwrap_or(NONE);
        // 第 `from` 行行首仍未闭合的括号：配对在重建的部分中重新确定。
        while next != NONE {
            let bracket = &mut self.brackets[next as usize];
            bracket.partner = NONE;
            bracket.guide = NONE;
            self.open_counts[bracket.ty as usize] += 1;
            self.stack.push(OpenBracket {
                index: next,
                min_indent,
            });
            min_indent = bracket.outer_min;
            next = bracket.parent;
        }
        self.stack.reverse();
        self.brackets.truncate(cut);
        self.line_open.truncate(from);
        self.line_open.resize(lines, NONE);
        self.line_min.truncate(from);
        self.line_min.resize(lines, NONE);
        self.line_first.truncate(from);
        self.line_first.reserve(lines + 1 - from);
        for line in from..lines {
            self.line_min[line] = self.stack.last().map_or(NONE, |open| open.min_indent);
            if let Some(indent) = self.lines[line].indent
                && let Some(top) = self.stack.last_mut()
            {
                top.min_indent = top.min_indent.min(indent);
            }
            self.line_open[line] = self.stack.last().map_or(NONE, |open| open.index);
            self.line_first.push(self.brackets.len() as u32);
            for index in 0..self.lines[line].brackets.len() {
                let raw = self.lines[line].brackets[index];
                if raw.open {
                    let parent = self.stack.last().map_or(NONE, |open| open.index);
                    let outer_min = self.stack.last().map_or(NONE, |open| open.min_indent);
                    let level = self.stack.len() as u32;
                    let index = self.brackets.len() as u32;
                    self.brackets.push(Bracket {
                        line: line as u32,
                        col: raw.col,
                        cells: raw.cells,
                        ty: raw.ty,
                        open: true,
                        level,
                        partner: NONE,
                        parent,
                        guide: NONE,
                        outer_min,
                    });
                    self.stack.push(OpenBracket {
                        index,
                        min_indent: NONE,
                    });
                    self.open_counts[raw.ty as usize] += 1;
                    continue;
                }
                // 栈中没有这种开括号时不可能配上，不必扫描整个栈。
                let matched = if self.open_counts[raw.ty as usize] == 0 {
                    None
                } else {
                    self.stack
                        .iter()
                        .rposition(|open| self.brackets[open.index as usize].ty == raw.ty)
                };
                let index = self.brackets.len() as u32;
                match matched {
                    Some(position) => {
                        let open = self.stack[position].index;
                        // 一并出栈的未闭合括号位于该括号对之内，它们的内容也计入最小缩进。
                        let mut indent = NONE;
                        for popped in &self.stack[position..] {
                            let ty = self.brackets[popped.index as usize].ty as usize;
                            self.open_counts[ty] -= 1;
                            indent = indent.min(popped.min_indent);
                        }
                        self.stack.truncate(position);
                        if let Some(outer) = self.stack.last_mut() {
                            outer.min_indent = outer.min_indent.min(indent);
                        }
                        self.brackets[open as usize].partner = index;
                        self.brackets[open as usize].guide = self.brackets[open as usize]
                            .cells
                            .min(raw.cells)
                            .min(indent);
                        let level = self.brackets[open as usize].level;
                        let parent = self.brackets[open as usize].parent;
                        self.brackets.push(Bracket {
                            line: line as u32,
                            col: raw.col,
                            cells: raw.cells,
                            ty: raw.ty,
                            open: false,
                            level,
                            partner: open,
                            parent,
                            guide: NONE,
                            outer_min: NONE,
                        });
                    }
                    None => {
                        let level = self.stack.len() as u32;
                        let parent = self.stack.last().map_or(NONE, |open| open.index);
                        self.brackets.push(Bracket {
                            line: line as u32,
                            col: raw.col,
                            cells: raw.cells,
                            ty: raw.ty,
                            open: false,
                            level,
                            partner: NONE,
                            parent,
                            guide: NONE,
                            outer_min: NONE,
                        });
                    }
                }
            }
        }
        self.line_first.push(self.brackets.len() as u32);
    }
}

/// [`Brackets::enclosing`] 的迭代器：从最内层到最外层。
pub struct Enclosing<'a> {
    brackets: &'a [Bracket],
    next: u32,
}

impl Iterator for Enclosing<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next == NONE {
            return None;
        }
        let bracket = self.brackets.get(self.next as usize)?;
        let index = self.next;
        self.next = bracket.parent;
        Some(index)
    }
}

/// [`Brackets::opening_on`] 的迭代器：只交出这一行上开始的开括号。
pub struct OpeningOn<'a> {
    brackets: &'a [Bracket],
    next: usize,
    end: usize,
    line: usize,
}

impl Iterator for OpeningOn<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<Self::Item> {
        while self.next < self.end {
            let index = self.next as u32;
            self.next += 1;
            let bracket = &self.brackets[index as usize];
            if bracket.open && bracket.line as usize == self.line {
                return Some(index);
            }
        }
        None
    }
}

/// 逐行分析的缓冲区，跨行复用。
struct Scanner {
    language: &'static Language,
    tab_width: usize,
    /// 当前行的文字。
    buffer: String,
    /// 当前行的 token。
    tokens: Vec<Token>,
}

impl Scanner {
    fn new(language: &'static Language, tab_width: usize) -> Self {
        Self {
            language,
            tab_width,
            buffer: String::new(),
            tokens: Vec::new(),
        }
    }

    /// 分析一行：推算词法状态，检出不在注释、字符串和转义序列中的括号。
    fn analyze(&mut self, text: &impl Lines, line: usize, start: LineState) -> LineRecord {
        self.buffer.clear();
        let content = text.line_prefix(line, MAX_LINE_BYTES);
        let slice = content.slice();
        let mut long = false;
        for (index, c) in slice.chars().enumerate() {
            if index == MAX_LINE_CHARS {
                long = true;
                break;
            }
            self.buffer.push(c);
        }
        // 超长行不分析：与高亮状态的推算一致，保持行首状态，其后的行也不受这一行影响。
        if long {
            let indent = indent_of(&self.buffer, self.tab_width);
            return LineRecord {
                start,
                end: start,
                indent,
                brackets: Box::new([]),
            };
        }
        let content = self.buffer.as_str();
        // 没有括号的行只推算词法状态，不生成 token。
        let has_brackets = content.chars().any(|c| bracket_kind(c).is_some());
        let end = if self.language.compiled.is_some() && !has_brackets {
            crate::lexer::scan_line(self.language, content, start)
        } else {
            crate::highlight_text(self.language, content, start, &mut self.tokens)
        };
        let brackets: Box<[RawBracket]> = if has_brackets {
            detect(content, &self.tokens, self.tab_width)
        } else {
            Box::new([])
        };
        LineRecord {
            start,
            end,
            indent: indent_of(content, self.tab_width),
            brackets,
        }
    }
}

/// 返回 `line` 行首非空白字符所在的显示列；整行只有空白时为 `None`。
fn indent_of(line: &str, tab_width: usize) -> Option<u32> {
    let mut cells = 0usize;
    let mut behind = text::Behind::default();
    for c in line.chars() {
        if c != ' ' && c != '\t' {
            return Some(cells as u32);
        }
        cells += behind.cells(c, cells, tab_width);
    }
    None
}

/// 检出 `line` 中不在注释、字符串和转义序列中的括号。
fn detect(line: &str, tokens: &[Token], tab_width: usize) -> Box<[RawBracket]> {
    let mut out = Vec::new();
    let mut token = 0;
    let mut cells = 0usize;
    let mut behind = text::Behind::default();
    for (col, c) in line.chars().enumerate() {
        while tokens.get(token).is_some_and(|token| token.end <= col) {
            token += 1;
        }
        let quoted = tokens
            .get(token)
            .is_some_and(|token| token.start <= col && is_quoted(token.kind));
        if !quoted && let Some(kind) = bracket_kind(c) {
            out.push(RawBracket {
                col: col as u32,
                cells: cells as u32,
                ty: kind.ty,
                open: kind.open,
            });
        }
        cells += behind.cells(c, cells, tab_width);
    }
    out.into_boxed_slice()
}

/// 类别为 `kind` 的 token 中的括号不参与配对。
fn is_quoted(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Comment | TokenKind::String | TokenKind::Escape
    )
}

#[cfg(test)]
mod tests;
