//! 把 Myers 差分得到的改动组挪到更自然的位置。
//!
//! 改动组先沿两侧滑到能滑的最远处（合并相邻组、消掉碎片），再用缩进启发式把组挪到切起来
//! 更好看的位置。启发式默认开启。
//!
//! 只负责 compact 这一段：改动组由本 crate 的 Myers 产出后传进来。

use std::ops::Range;

/// 缩进列数上限：超过就按这个值算。
const MAX_INDENT: i32 = 200;
/// 连续空行数上限：超过就按这个值算，保证评分能放进 i64。
const MAX_BLANKS: i32 = 20;
/// 改动组最多滑动多远。
const MAX_SLIDING: isize = 100;

// 缩进启发式的经验权重：数值越大表示这个切分位置越不好。只用来互相比较，整体乘同一个系数
// 不会改变行为。
const START_OF_FILE_PENALTY: i64 = 1;
const END_OF_FILE_PENALTY: i64 = 21;
const TOTAL_BLANK_WEIGHT: i64 = -30;
const POST_BLANK_WEIGHT: i64 = 6;
const RELATIVE_INDENT_PENALTY: i64 = -4;
const RELATIVE_INDENT_WITH_BLANK_PENALTY: i64 = 10;
const RELATIVE_OUTDENT_PENALTY: i64 = 24;
const RELATIVE_OUTDENT_WITH_BLANK_PENALTY: i64 = 17;
const RELATIVE_DEDENT_PENALTY: i64 = 23;
const RELATIVE_DEDENT_WITH_BLANK_PENALTY: i64 = 17;
/// 比较两个切分位置时，有效缩进每差一级折合的罚分。
const INDENT_WEIGHT: i64 = 60;

/// 一个假设的切分位置的特征。
#[derive(Debug, Clone, Copy)]
struct Split {
    /// 切分点之后（除空行外）是否已到文件末尾。
    end_of_file: bool,
    /// 切分点后第一行的缩进，空行为 -1。
    indent: i32,
    /// 切分点上方连续空行的行数。
    pre_blank: i32,
    /// 切分点上方最近的非空行的缩进，没有为 -1。
    pre_indent: i32,
    /// 切分点后第一行之后连续空行的行数。
    post_blank: i32,
    /// 切分点后第一行之后最近的非空行的缩进，没有为 -1。
    post_indent: i32,
}

/// 一个切分位置的评分，两项都越小越好。
#[derive(Debug, Clone, Copy)]
struct Score {
    /// 有效缩进。
    effective_indent: i64,
    /// 罚分。
    penalty: i64,
}

impl Score {
    const ZERO: Score = Score {
        effective_indent: 0,
        penalty: 0,
    };
}

/// 一个改动组。
///
/// 两个字段都是带哨兵的改动标记数组下标（见 [`sentinel`]）：真实行号从 1 起。`start` 是组之后
/// 第一处未修改行的下标，`end` 是组内最后一处改动行的下标加一，空组时 `end == start - 1`——
/// 用 `isize` 就是为了省掉这个减法前的判空。
#[derive(Debug, Clone, Copy)]
struct Group {
    start: usize,
    end: isize,
}

impl Group {
    fn size(self) -> usize {
        (self.end - self.start as isize).max(0) as usize
    }

    fn is_empty(self) -> bool {
        self.size() == 0
    }
}

/// 一行的缩进列数：制表符按 8 列对齐，空行或全空白行返回 -1。
fn indent(line: &str) -> i32 {
    let mut ret = 0i32;
    for c in line.bytes() {
        match c {
            b' ' => ret += 1,
            b'\t' => ret += 8 - ret % 8,
            b'\n' | b'\r' | 0x0b | 0x0c => {}
            _ => return ret,
        }
        if ret >= MAX_INDENT {
            return MAX_INDENT;
        }
    }
    -1
}

/// 量出 `side` 中 `split` 上方切分的特征。`split` 是 0 基行号，越界处（文件头之前或文件尾之后）
/// 的缩进按 -1 算。
fn measure(side: &[&str], split: isize) -> Split {
    let rows = side.len() as isize;
    let at = |i: isize| -> i32 {
        if i < 0 || i >= rows {
            -1
        } else {
            indent(side[i as usize])
        }
    };
    let end_of_file = split >= rows;
    let line_indent = if end_of_file { -1 } else { at(split) };

    let mut pre_blank = 0;
    let mut pre_indent = -1;
    let mut i = split - 1;
    while i >= 0 {
        pre_indent = at(i);
        if pre_indent != -1 {
            break;
        }
        pre_blank += 1;
        if pre_blank == MAX_BLANKS {
            pre_indent = 0;
            break;
        }
        i -= 1;
    }

    let mut post_blank = 0;
    let mut post_indent = -1;
    let mut j = split + 1;
    while j < rows {
        post_indent = at(j);
        if post_indent != -1 {
            break;
        }
        post_blank += 1;
        if post_blank == MAX_BLANKS {
            post_indent = 0;
            break;
        }
        j += 1;
    }

    Split {
        end_of_file,
        indent: line_indent,
        pre_blank,
        pre_indent,
        post_blank,
        post_indent,
    }
}

/// 按 `m` 给切分位置记一个「不好」的分数。
fn score_add(m: &Split, score: &mut Score) {
    if m.pre_indent == -1 && m.pre_blank == 0 {
        score.penalty += START_OF_FILE_PENALTY;
    }
    if m.end_of_file {
        score.penalty += END_OF_FILE_PENALTY;
    }

    // 切分点之后的空行数，含紧跟切分点的那一行。
    let post_blank = if m.indent == -1 { 1 + m.post_blank } else { 0 };
    let total_blank = m.pre_blank + post_blank;

    score.penalty += TOTAL_BLANK_WEIGHT * i64::from(total_blank);
    score.penalty += POST_BLANK_WEIGHT * i64::from(post_blank);

    let indent = if m.indent != -1 {
        m.indent
    } else {
        m.post_indent
    };
    let any_blanks = total_blank != 0;

    score.effective_indent += i64::from(indent);

    if indent == -1 || m.pre_indent == -1 {
        // 文件末尾，或上方没有非空行可比。
    } else if indent > m.pre_indent {
        score.penalty += if any_blanks {
            RELATIVE_INDENT_WITH_BLANK_PENALTY
        } else {
            RELATIVE_INDENT_PENALTY
        };
    } else if indent == m.pre_indent {
        // 与上一行缩进相同。
    } else if m.post_indent != -1 && m.post_indent > indent {
        // 比上一行缩进少、比下一行多：多半是新块的开头。
        score.penalty += if any_blanks {
            RELATIVE_OUTDENT_WITH_BLANK_PENALTY
        } else {
            RELATIVE_OUTDENT_PENALTY
        };
    } else {
        // 多半是上一块的结束。
        score.penalty += if any_blanks {
            RELATIVE_DEDENT_WITH_BLANK_PENALTY
        } else {
            RELATIVE_DEDENT_PENALTY
        };
    }
}

/// `a` 是否不劣于 `b`。用 `<=` 而不是 `<`：等分时让后出现的位置胜出。
fn score_not_worse(a: &Score, b: &Score) -> bool {
    let cmp = (a.effective_indent > b.effective_indent) as i64
        - (a.effective_indent < b.effective_indent) as i64;
    INDENT_WEIGHT * cmp + (a.penalty - b.penalty) <= 0
}

/// 给 `flags` 两端各加一个清零的哨兵，滑动时就不必另写边界判断。
///
/// 返回的数组下标比真实行号大 1：`out[0]` 是开头哨兵，`out[r + 1]` 是第 `r` 行。
fn sentinel(flags: &[bool]) -> Vec<bool> {
    let len = flags.len();
    let mut out = vec![false; len + 2];
    out[1..len + 1].copy_from_slice(flags);
    out
}

/// 带哨兵的下标 `i` 对应的行内容。`i` 为 0（开头哨兵）时返回空串。
fn line<'a>(side: &'a [&'a str], i: usize) -> &'a str {
    side.get(i.checked_sub(1).unwrap_or(usize::MAX))
        .copied()
        .unwrap_or("")
}

/// 把下一个（可能为空的）改动组交给 `g`。组已在文件末尾时返回 `None`。
fn advance(g: &mut Group, flags: &[bool]) -> Option<()> {
    if g.end >= flags.len() as isize {
        return None;
    }
    g.start = g.end as usize + 1;
    g.end = g.start as isize;
    while (g.end as usize) < flags.len() && flags[g.end as usize] {
        g.end += 1;
    }
    Some(())
}

/// 把上一个（可能为空的）改动组交给 `g`，`before` 是 `g` 当前的起点。组已在文件开头时返回 `None`。
fn retreat(g: &mut Group, flags: &[bool], before: usize) -> Option<()> {
    if before == 1 {
        return None;
    }
    g.end = (before - 2) as isize;
    g.start = before - 1;
    while g.start > 1 && flags[g.start - 1] {
        g.start -= 1;
    }
    Some(())
}

/// 改动组 `g` 能否向下滑：能滑就交换组首与组尾之外的第一行，并吞掉紧跟其后的改动组。
fn slide_down(side: &[&str], changed: &mut [bool], g: &mut Group) -> bool {
    // 组尾的真实行是 `g.end - 1`，它后面还得有行才能滑进来。
    let rows = changed.len() as isize - 2;
    if g.end > rows || line(side, g.start) != line(side, g.end as usize) {
        return false;
    }
    changed[g.start] = false;
    changed[g.end as usize] = true;
    g.start += 1;
    g.end += 1;
    // 末尾哨兵恒为 false，这个边界检查让 `g.end` 停在它上面。
    while g.end < changed.len() as isize && changed[g.end as usize] {
        g.end += 1;
    }
    true
}

/// 改动组 `g` 能否向上滑：能滑就交换组前一行与组尾，并吞掉紧邻的前一个改动组。
fn slide_up(side: &[&str], changed: &mut [bool], g: &mut Group) -> bool {
    // `start` 为 1 时前一行是开头哨兵，不能上滑。
    if g.start <= 1 || g.end < 1 || line(side, g.start - 1) != line(side, g.end as usize - 1) {
        return false;
    }
    changed[g.start - 1] = true;
    changed[g.end as usize - 1] = false;
    g.start -= 1;
    g.end -= 1;
    while g.start > 1 && changed[g.start - 1] {
        g.start -= 1;
    }
    true
}

/// 用缩进启发式把 `g` 挪到评分最低的位置。评分只看 `old_side`。
///
/// `earliest_end` 是这一组滑到最高时的 `g.end`，`group_size` 是组内的改动行数。调用前该组已
/// 滑到最低，所以只需向上滑。返回 `false` 表示两侧改动组对不上了，调用方应停止压缩。
fn slide_by_score(
    old_side: &[&str],
    changed: &mut [bool],
    other: &mut Group,
    other_flags: &[bool],
    g: &mut Group,
    earliest_end: isize,
    group_size: usize,
) -> bool {
    // 评分下界取三项中最大的一项。全程用 isize，不能中途截断成 usize：一旦截断，MAX_SLIDING
    // 那一项会把起点压到 0，把整个文件的行都评一遍，而这里只想评组能滑到的那几个位置。
    let end = g.end;
    let mut shift = earliest_end;
    if end - group_size as isize - 1 > shift {
        shift = end - group_size as isize - 1;
    }
    if end - MAX_SLIDING > shift {
        shift = end - MAX_SLIDING;
    }

    // `shift` 是带哨兵的下标，比 0 基行号大 1，所以量缩进时减 1。它可能为负（组贴在文件开头），
    // `measure` 把负数当作文件头之前的哨兵。一个候选位置都没有时 `best_shift` 是 `None`，组停在原地。
    let mut best_score = Score::ZERO;
    let mut best_shift: Option<isize> = None;
    while shift <= end {
        let mut score = Score::ZERO;
        // 组后沿与组前沿各一个切分点。
        let m = measure(old_side, shift - 1);
        score_add(&m, &mut score);
        let m = measure(old_side, shift - 1 - group_size as isize);
        score_add(&m, &mut score);

        if best_shift.is_none() || score_not_worse(&score, &best_score) {
            best_score = score;
            best_shift = Some(shift);
        }
        shift += 1;
    }

    let best_shift = best_shift.unwrap_or(isize::MAX);
    while g.end > best_shift {
        // 到不了 best_shift 说明前面的滑动记账错了，但滑动本身已经完成，往外走而不是整个放弃。
        if !slide_up(old_side, changed, g) {
            break;
        }
        let before = other.start;
        if retreat(other, other_flags, before).is_none() {
            return false;
        }
    }
    true
}

/// 在 `old_side` 上滑动改动组，让改动落在更自然的位置。
///
/// `old_side`、`new_side` 是两侧的行内容（不含换行符），`old_changed`、`new_changed` 逐行标记
/// 是否改动，长度必须等于各自的行数。待压缩一侧的滑动结果写回 `old_changed`。
pub fn compact(
    old_side: &[&str],
    new_side: &[&str],
    old_changed: &mut [bool],
    new_changed: &mut [bool],
    indent_heuristic: bool,
) {
    if old_changed.len() != old_side.len() || new_changed.len() != new_side.len() {
        return;
    }
    let mut old_flags = sentinel(old_changed);
    let new_flags = sentinel(new_changed);
    // 两侧的改动组一旦对不上就停止压缩：已经滑完的部分保留，继续滑只会让两侧错位。
    let mut stopped = false;

    let mut g = Group { start: 1, end: 0 };
    let mut go = Group { start: 1, end: 0 };
    loop {
        // 待压缩一侧的空组直接跳过。
        if g.is_empty() {
            if advance(&mut g, &old_flags).is_none() || advance(&mut go, &new_flags).is_none() {
                break;
            }
            continue;
        }
        // 滑动中撞到对面的改动组会把两组合并，合并后组变宽，要重新上下滑一遍，直到组不再变宽。
        let mut group_size = g.size();
        let mut earliest_end: isize = 0;
        // 该组滑到某个位置时能否与对面的改动组对齐。
        let mut end_matching_other: Option<isize> = None;
        loop {
            if stopped {
                break;
            }
            // 先向上滑到不能再滑，记下最高的位置。
            while slide_up(old_side, &mut old_flags, &mut g) {
                let before = go.start;
                if retreat(&mut go, &new_flags, before).is_none() {
                    stopped = true;
                    break;
                }
            }
            if stopped {
                break;
            }
            earliest_end = g.end;
            if !go.is_empty() {
                end_matching_other = Some(g.end);
            }

            // 再向下滑到不能再滑。
            while slide_down(old_side, &mut old_flags, &mut g) {
                if advance(&mut go, &new_flags).is_none() {
                    stopped = true;
                    break;
                }
                if !go.is_empty() {
                    end_matching_other = Some(g.end);
                }
            }
            if stopped {
                break;
            }
            if g.size() == group_size {
                break;
            }
            group_size = g.size();
        }

        if stopped {
            break;
        }

        // 组能滑动时，这份自由度可以用来产出更直观的 diff。此刻组已滑到最低，所以启发式只需
        // 处理向上滑。
        if g.end != earliest_end {
            if end_matching_other.is_some() {
                // 把可能已经合并的改动组滑回去，与对面能对上的那组对齐，避免把一处改动拆成两处。
                while go.is_empty() {
                    if !slide_up(old_side, &mut old_flags, &mut g) {
                        stopped = true;
                        break;
                    }
                    let before = go.start;
                    if retreat(&mut go, &new_flags, before).is_none() {
                        stopped = true;
                        break;
                    }
                }
            } else if indent_heuristic {
                stopped = !slide_by_score(
                    old_side,
                    &mut old_flags,
                    &mut go,
                    &new_flags,
                    &mut g,
                    earliest_end,
                    group_size,
                );
            }
        }

        if stopped {
            break;
        }
        if advance(&mut g, &old_flags).is_none() || advance(&mut go, &new_flags).is_none() {
            break;
        }
    }

    // 滑动改的是带哨兵的副本，最后写回调用方给的数组。
    old_changed.copy_from_slice(&old_flags[1..old_flags.len() - 1]);
    new_changed.copy_from_slice(&new_flags[1..new_flags.len() - 1]);
}

/// 把 Myers 得到的改动区间压缩到更自然的位置。
///
/// `old_lines`、`new_lines` 是两侧的行内容（不含换行符），`hunks` 是 Myers 的输出，按位置从前
/// 到后排列，两侧区间长度可以不等（一侧为空是纯新增或删除）。返回压缩后的区间对，两侧行数不变。
///
/// `indent_heuristic` 只关掉「按缩进评分挑切分位置」这一步。滑动本身与开关无关，两种取值下都会
/// 做，所以 `false` 的结果未必等于 Myers 的原始切分，只是不再有缩进偏好。
pub fn compact_hunks(
    old_lines: &[&str],
    new_lines: &[&str],
    hunks: &[(Range<usize>, Range<usize>)],
    indent_heuristic: bool,
) -> Vec<(Range<usize>, Range<usize>)> {
    let mut old_changed = vec![false; old_lines.len()];
    let mut new_changed = vec![false; new_lines.len()];
    let mark = |flags: &mut Vec<bool>, range: &Range<usize>| {
        // 空区间是「在第 start 行之前插入」，没有改动行可标，位置由后面的扫描游标给出。
        let end = range.end.min(flags.len());
        if range.start < end {
            flags[range.start..end].fill(true);
        }
    };
    for (o, n) in hunks {
        mark(&mut old_changed, o);
        mark(&mut new_changed, n);
    }
    // 两侧各压一次。只压一侧时，纯新增/纯删除那侧（对面是空组）永远不滑动，启发式也就走不到。
    compact(
        old_lines,
        new_lines,
        &mut old_changed,
        &mut new_changed,
        indent_heuristic,
    );
    compact(
        new_lines,
        old_lines,
        &mut new_changed,
        &mut old_changed,
        indent_heuristic,
    );

    // 从尾部同时扫描两侧：只要一侧有改动行，就把连续的改动段合并成一条记录。从尾部扫描所以
    // 最后要反转成正序。
    let mut pairs: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let old_sent = sentinel(&old_changed);
    let new_sent = sentinel(&new_changed);
    let mut i1 = old_changed.len() as isize;
    let mut i2 = new_changed.len() as isize;
    // 一侧的游标可能降到 -1 而另一侧还在往前走，那一侧再看一眼的只能是「文件之前」，没有行，
    // 等同于哨兵的 false。
    let hit = |flags: &[bool], i: isize| i >= 0 && flags[i as usize];
    while i1 >= 0 || i2 >= 0 {
        let old_hit = hit(&old_sent, i1);
        let new_hit = hit(&new_sent, i2);
        if !old_hit && !new_hit {
            i1 -= 1;
            i2 -= 1;
            continue;
        }
        let end1 = i1;
        let end2 = i2;
        while hit(&old_sent, i1) {
            i1 -= 1;
        }
        while hit(&new_sent, i2) {
            i2 -= 1;
        }
        // 游标停在 0 基的段起点。改动行数为 0 的一侧没有行，用游标位置当插入点，区间为空；
        // 游标可能已经是 -1（整侧都没有改动行），那时插入点是 0。
        let old = if end1 - i1 > 0 {
            i1.max(0) as usize..end1 as usize
        } else {
            end1.max(0) as usize..end1.max(0) as usize
        };
        let new = if end2 - i2 > 0 {
            i2.max(0) as usize..end2 as usize
        } else {
            end2.max(0) as usize..end2.max(0) as usize
        };
        pairs.push((old, new));
        i1 -= 1;
        i2 -= 1;
    }
    pairs.reverse();
    pairs
}
