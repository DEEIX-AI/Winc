//! `diff` 模块的测试：逐行差分的应用、位置映射、行改动报告与按块套用。

use super::*;
use crate::text::EditBuffer;
use ropey::Rope;
use std::ops::Range;

fn map_position(changes: &[Change], pos: usize) -> usize {
    map_positions(changes, &[pos])[0]
}

fn apply(old: &str, changes: &[Change]) -> String {
    let mut rope = Rope::from_str(old);
    for change in changes {
        rope.replace(
            change.start,
            change.removed.chars().count(),
            &change.inserted,
        );
    }
    rope.to_string()
}

/// xorshift 伪随机数发生器，固定种子使测试结果可复现。
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

#[test]
fn changes_cover_only_the_lines_that_differ() {
    assert!(line_changes("a\nb\n", "a\nb\n").is_empty());

    let changes = line_changes("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n");
    assert_eq!(
        changes,
        [
            Change {
                start: 8,
                removed: String::new(),
                inserted: "e\n".into(),
            },
            Change {
                start: 2,
                removed: "b\n".into(),
                inserted: "B\n".into(),
            },
        ]
    );
    assert_eq!(apply("a\nb\nc\nd\n", &changes), "a\nB\nc\nd\ne\n");

    // 覆盖的边界：只多出末尾换行、全部删除、从空文本开始、中文按字符计位置、CRLF、单独的 CR。
    for (old, new) in [
        ("a\nb", "a\nb\n"),
        ("x\ny\n", ""),
        ("", "fn main() {}\n"),
        ("中文\n一\n二\n", "中文\n一\n三\n"),
        ("a\r\nb\r\n", "a\r\nc\r\n"),
        ("a\rb\rc\r", "a\rB\rc\r"),
    ] {
        let changes = line_changes(old, new);
        assert_eq!(apply(old, &changes), new, "{old:?} → {new:?}");
    }
    let changes = line_changes("中文\n一\n二\n", "中文\n一\n三\n");
    assert_eq!(changes[0].start, 5);
    // 单独的 `\r` 也算换行，只替换中间一行。
    assert_eq!(line_changes("a\rb\rc\r", "a\rB\rc\r")[0].removed, "b\r");
}

#[test]
fn random_texts_round_trip() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let words = ["fn", "x", "    ", "}", "", "let a = 1;", "\t", "中"];
    let text = |rng: &mut Rng| -> String {
        (0..rng.below(30))
            .map(|_| format!("{}\n", words[rng.below(words.len())]))
            .collect()
    };
    for _ in 0..500 {
        let (old, new) = (text(&mut rng), text(&mut rng));
        let changes = line_changes(&old, &new);
        assert_eq!(apply(&old, &changes), new, "{old:?} → {new:?}");
        // 修改按从后往前的顺序排列，前后两处互不重叠。
        for pair in changes.windows(2) {
            assert!(pair[1].start + pair[1].removed.chars().count() <= pair[0].start);
        }
    }
}

#[test]
fn too_many_differences_become_one_change() {
    let old: String = (0..1500).map(|i| format!("old {i}\n")).collect();
    let new: String = (0..1500).map(|i| format!("new {i}\n")).collect();
    let changes = line_changes(&old, &new);
    assert_eq!(changes.len(), 1);
    assert_eq!(apply(&old, &changes), new);
}

#[test]
fn positions_follow_the_text_they_were_on() {
    let old = "fn a() {\n  let x = 1;\n  call(x)\n}\nfn b() {}\n";
    let new = "fn a() {\n    let x = 1;\n    call(x);\n}\nfn b() {}\n";
    let changes = line_changes(old, new);
    let at = |text: &str, needle: &str| text.find(needle).unwrap();
    let map = |pos| map_position(&changes, pos);

    // 没改的行原样平移。
    assert_eq!(map(0), 0);
    assert_eq!(map(at(old, "fn b")), at(new, "fn b"));
    // 缩进变化后，光标仍在同一个字符之前；位于行首缩进内的光标移到该行首个字符之前。
    assert_eq!(map(at(old, "x = 1")), at(new, "x = 1"));
    assert_eq!(map(at(old, "  let")), at(new, "let"));
    // 行尾位置跟随该行最后一个字符，不会移到下一行。
    assert_eq!(map(at(old, "\n}")), at(new, ";\n}"));
    // 前面某行增加了一个字符（分号）后，后面各行的位置按增加量平移。
    assert_eq!(map(at(old, "}\nfn b")), at(new, "}\nfn b"));
}

#[test]
fn split_and_joined_lines_keep_the_word() {
    let old = "call(first, second, third)\n";
    let new = "call(\n    first,\n    second,\n    third,\n)\n";
    let changes = line_changes(old, new);
    let pos = old.find("second").unwrap() + 2;
    let mapped = map_position(&changes, pos);
    assert_eq!(new.chars().skip(mapped).take(4).collect::<String>(), "cond");

    let back = line_changes(new, old);
    let pos = new.find("third").unwrap();
    assert_eq!(map_position(&back, pos), old.find("third").unwrap());
}

#[test]
fn positions_mapped_together_match_one_by_one() {
    let old = "a\n  b(x)\nc\n  d\ne\n";
    let new = "a\n    b(x);\nc\n    d;\nE\n";
    let changes = line_changes(old, new);
    let positions: Vec<usize> = (0..=old.len()).rev().collect();
    let together = map_positions(&changes, &positions);
    for (&pos, mapped) in positions.iter().zip(together) {
        assert_eq!(mapped, map_positions(&changes, &[pos])[0], "{pos}");
    }
}

#[test]
fn blank_lines_and_indentation_keep_the_caret_on_its_line() {
    let old = "a {\n  x\n  \n  b\n}\n";
    let new = "a {\n    x\n\n    b\n}\n";
    let changes = line_changes(old, new);
    assert_eq!(changes.len(), 1);
    // 只有空白的行变成空行，光标留在该行，不移到下一行的字符之前。
    assert_eq!(map_position(&changes, 9), new.find("\n\n").unwrap() + 1);
    // 位于缩进内的光标停在该行首个字符之前。
    assert_eq!(map_position(&changes, 12), new.find('b').unwrap());
}

#[test]
fn reindenting_everything_keeps_the_caret_on_its_word() {
    // 每一行都重新缩进，整篇合并为一段改动（超过 `MAX_EDITS`，不再逐行细分），其中少数行多了
    // 分号。去掉空白后按内容重新对应，光标不会因前面累计增加的分号而逐渐偏离。
    let old: String = (0..600).map(|i| format!("  let v{i} = {i}\n")).collect();
    let new: String = (0..600)
        .map(|i| {
            let semi = if i % 50 == 0 { ";" } else { "" };
            format!("    let v{i} = {i}{semi}\n")
        })
        .collect();
    let changes = line_changes(&old, &new);
    assert_eq!(changes.len(), 1);
    let pos = old.find("v450 =").unwrap();
    assert_eq!(map_position(&changes, pos), new.find("v450 =").unwrap());
}

#[test]
fn line_hunks_report_replacements_insertions_and_deletions() {
    let old = "a\nb\nc\nd\ne\n";
    let new = "a\nB\nc\nd\nx\ny\ne\n";
    assert_eq!(
        line_hunks(old, new),
        [
            LineHunk {
                old: 1..2,
                new: 1..2
            },
            LineHunk {
                old: 4..4,
                new: 4..6
            },
        ]
    );
    assert_eq!(
        line_hunks("a\nb\n", "a\n"),
        [LineHunk {
            old: 1..2,
            new: 1..1
        }]
    );
    assert!(line_hunks("same\n", "same\n").is_empty());
    // 换行符的写法不同不算改动（`core.autocrlf` 下按检出方向转换的提交版本与工作区文件可能
    // 分别是 `\r\n` 和 `\n`）；文件末尾有无换行符仍算改动。
    assert!(line_hunks("a\r\nb\r\n", "a\nb\n").is_empty());
    assert!(line_hunks("a\rb\r", "a\nb\n").is_empty());
    assert_eq!(line_hunks("a\n", "a").len(), 1);
    // 写法不同的行中间夹着真正的改动：只有新增的那一行是改动。
    assert_eq!(
        line_hunks("a\r\nb\r\nc\r\n", "a\nb\nc\nd\n"),
        [LineHunk {
            old: 3..3,
            new: 3..4
        }]
    );
}

/// 提交版本为 `\r\n`（`core.autocrlf` 下按检出方向转换的结果）、工作区文件为 `\n` 时按块提交：
/// 只差换行符的行不成为改动，新增的一行可以单独选择，未选择的改动保留提交版本的内容。
#[test]
fn picking_ignores_line_ending_style() {
    let (head, disk) = ("a\r\nb\r\nc\r\n", "a\nB\nc\nd\n");
    assert_eq!(line_hunks(head, disk).len(), 2);
    let added = |_, old: Range<usize>| {
        if old.start == 3 {
            Pick::Apply
        } else {
            Pick::Skip
        }
    };
    assert_eq!(pick_changes(head, disk, true, added), "a\r\nb\r\nc\r\nd\n");
    assert_eq!(pick_changes(head, disk, true, |_, _| Pick::Skip), head);
}

/// 块的键与逐行比较一致：换行符写法不同的同一段改动得到相同的键；有无换行符不同、或相邻
/// 两行的内容拼接相同时得到不同的键。
#[test]
fn hunk_keys_ignore_line_ending_style() {
    let key = |old: &[&str], new: &[&str]| hunk_key(old.iter().copied(), new.iter().copied());
    assert_eq!(key(&["a\r\n"], &["b\r\n"]), key(&["a\n"], &["b\n"]));
    assert_ne!(key(&["a"], &["b\n"]), key(&["a\n"], &["b\n"]));
    assert_ne!(key(&["ab\n"], &[]), key(&["a\n", "b\n"], &[]));
}

/// 按词比较时换行符单独成词，只比较换行的次数：行尾空白相同、换行符写法不同时，只标出真正
/// 改动的词。
#[test]
#[allow(clippy::single_range_in_vec_init)]
fn inline_changes_ignore_line_ending_style() {
    assert_eq!(
        inline_changes("x  \r\ny\r\n", "z  \ny\n"),
        (vec![0..1], vec![0..1])
    );
    assert_eq!(inline_changes("a\r\n\r\n", "a\n"), (vec![1..5], vec![1..2]));
}

#[test]
#[allow(clippy::single_range_in_vec_init)]
fn inline_changes_mark_whole_words() {
    let (old, new) = inline_changes("let total = count + 1;", "let sum = count + 2;");
    assert_eq!(old, [4..9, 20..21]);
    assert_eq!(new, [4..7, 18..19]);
    // 汉字按字符计位置，连续的汉字算一个词。
    let (old, new) = inline_changes("打开文件", "打开目录");
    assert_eq!((old, new), (vec![0..4], vec![0..4]));
    let (old, new) = inline_changes("a(b)", "a(b, c)");
    assert_eq!(old, Vec::<Range<usize>>::new());
    assert_eq!(new, [3..6]);
    let (old, new) = inline_changes("", "new");
    assert_eq!((old, new), (vec![], vec![0..3]));
}

#[test]
fn pick_changes_applies_only_the_chosen_changes() {
    let old = "a\nb\nc\nd\ne\n";
    let new = "a\nB\nc\nd\nx\ne\n";
    let (a, b) = (lines(old), lines(new));
    let hunks = line_hunks(old, new);
    let key = |h: &LineHunk| {
        hunk_key(
            a[h.old.clone()].iter().copied(),
            b[h.new.clone()].iter().copied(),
        )
    };
    let first = key(&hunks[0]);
    let only = |keep: bool| if keep { Pick::Apply } else { Pick::Skip };
    assert_eq!(
        pick_changes(old, new, true, |k, _| only(k == first)),
        "a\nB\nc\nd\ne\n"
    );
    assert_eq!(
        pick_changes(old, new, true, |k, _| only(k != first)),
        "a\nb\nc\nd\nx\ne\n"
    );
    assert_eq!(pick_changes(old, new, true, |_, _| Pick::Apply), new);
    assert_eq!(pick_changes(old, new, true, |_, _| Pick::Skip), old);
    // 按旧文本的行区间认：第二段在旧文本里是插在第 4 行的位置。
    assert_eq!(
        pick_changes(old, new, true, |_, o| only(o != (4..4))),
        "a\nB\nc\nd\ne\n"
    );
    // 插入与删除互换后是不同的改动，键也不同。
    assert_ne!(hunk_key(["a\n"], []), hunk_key([], ["a\n"]));
}

/// 返回只跳过 `old`、`new` 所列行的 [`Pick`]。
fn skipping(old: &[usize], new: &[usize]) -> Pick {
    Pick::Lines(LineSet {
        old: old.iter().copied().collect(),
        new: new.iter().copied().collect(),
    })
}

#[test]
fn pick_changes_applies_single_lines_of_a_change() {
    let old = "a\nb\nc\nz\n";
    let new = "a\nB\nC\nD\nz\n";
    let apply = |old_lines: &[usize], new_lines: &[usize]| {
        pick_changes(old, new, true, |_, _| skipping(old_lines, new_lines))
    };
    // 不跳过任何行等于应用整段；跳过全部行等于不应用。
    assert_eq!(apply(&[], &[]), new);
    assert_eq!(apply(&[0, 1], &[0, 1, 2]), old);
    // 只加入部分新行，旧行全部删除。
    assert_eq!(apply(&[], &[1]), "a\nB\nD\nz\n");
    // 保留的旧行排在加入的新行之前。
    assert_eq!(apply(&[1], &[1, 2]), "a\nc\nB\nz\n");
}

/// 撤去选中的改动后，结果是旧文本加上没有选中的部分：整段与按行都与 [`pick_changes`] 互补；
/// 没有改动的行保持新文本中的换行符写法。
#[test]
fn drop_changes_keeps_only_the_unchosen_changes() {
    let old = "a\nb\nc\nz\ny\n";
    let new = "a\r\nB\r\nC\r\nD\r\nz\r\nY\r\n";
    let last = |o: &Range<usize>| o.start == 4;
    let drop = |pick: Pick| {
        drop_changes(old, new, true, |_, o| {
            if last(&o) { Pick::Skip } else { pick.clone() }
        })
    };
    assert_eq!(drop(Pick::Apply), "a\r\nb\nc\nz\r\nY\r\n");
    assert_eq!(drop(Pick::Skip), new);
    // 只提交了 c 的删除和 B 的加入：撤去它们，c 回来，B 去掉。
    assert_eq!(
        drop(skipping(&[0], &[1, 2])),
        "a\r\nc\nC\r\nD\r\nz\r\nY\r\n"
    );
}

#[test]
fn pick_changes_keeps_kept_lines_apart_at_the_end_of_the_file() {
    // 旧文本末尾没有换行符，保留它之后再接新行时需要补上。
    assert_eq!(
        pick_changes("a\nb", "a\nc\n", true, |_, _| skipping(&[0], &[])),
        "a\nb\nc\n"
    );
    assert_eq!(
        pick_changes("a\r\nb", "a\r\nc\r\n", true, |_, _| skipping(&[0], &[])),
        "a\r\nb\r\nc\r\n"
    );
    // 新文本末尾没有换行符，未加入最后一行时前面的行保持原样。
    assert_eq!(
        pick_changes("a\n", "a\nb\nc", true, |_, _| skipping(&[], &[1])),
        "a\nb\n"
    );
}

/// 缩进启发式：开启时把纯新增/纯删除的改动组挪到缩进更自然的位置。
#[test]
fn indent_heuristic_moves_insertions_over_duplicate_lines() {
    // Myers 把插入放在第一个 `a` 之后，开启启发式后挪到第二个 `a` 之后。
    let old = "a\nb\na\nc\n";
    let new = "a\nb\na\nnew\nc\n";
    assert_eq!(
        line_hunks_with(old, new, true),
        vec![LineHunk {
            old: 3..3,
            new: 3..4
        }]
    );
    // 关闭时保持 Myers 的原始切分。
    assert_eq!(line_hunks_with(old, new, false), line_hunks(old, new));
}

#[test]
fn indent_heuristic_is_a_no_op_without_duplicate_lines() {
    // 无重复行时组滑不动，开不开启发式结果一样。
    let old = "a\nb\nc\n";
    let new = "a\nB\nc\n";
    assert_eq!(line_hunks_with(old, new, true), line_hunks(old, new));
    assert_eq!(line_hunks_with(old, new, false), line_hunks(old, new));
}

#[test]
fn indent_heuristic_matches_line_hunks_for_edits() {
    // 普通编辑（两侧都有改动行）时 compact 不改变切分位置，开不开启发式一样。
    let old = "a\nb\nc\nd\ne\n";
    let new = "a\nB\nc\nd\nx\ny\ne\n";
    assert_eq!(line_hunks_with(old, new, true), line_hunks(old, new));
    assert_eq!(line_hunks_with(old, new, false), line_hunks(old, new));
}

#[test]
fn indent_heuristic_ignores_eol_styles_and_missing_trailing_newline() {
    // 换行符写法不影响缩进（缩进只看行内容）；有无尾换行也不影响。
    let old = "a\nb\na\nc\r\n";
    let new = "a\nb\na\nnew\r\nc\r\n";
    // 写死数值而不是只比较段数与行数，否则启发式完全失效时这个测试照样通过。
    let want = [LineHunk {
        old: 3..3,
        new: 3..4,
    }];
    assert_eq!(line_hunks_with(old, new, true), want);
    assert_eq!(line_hunks_with(old, new, false), want);
    assert!(line_hunks_with("", "", true).is_empty());
    // 只有一行、整行删掉：这是纯删除，不是「没有改动」。
    assert_eq!(
        line_hunks_with("a\n", "", true),
        [LineHunk {
            old: 0..1,
            new: 0..0,
        }]
    );
}

#[test]
fn indent_heuristic_pure_deletion_over_duplicate_lines() {
    // 两处 `a` 等价，删哪个结果相同，所以切分位置不动。
    let old = "a\nb\na\nc\n";
    let new = "a\nb\nc\n";
    let want = [LineHunk {
        old: 2..3,
        new: 2..2,
    }];
    assert_eq!(line_hunks_with(old, new, true), want);
    assert_eq!(line_hunks_with(old, new, false), want);
}

#[test]
fn compact_hunks_survives_one_sided_empty_ranges() {
    // 扫描游标在两侧独立递减：一侧走穿文件头（降到 -1）而另一侧还在往前走时，那一侧的负下标
    // 必须挡住，否则 `flags[i as usize]` 会以 `usize::MAX` 越界 panic。Myers 自己很少产出这种
    // 形态，但 `compact_hunks` 是公开接口，合法输入上不该 panic。
    let old: Vec<&str> = vec!["    }", "", "    fn b() {"];
    let new: Vec<&str> = vec!["    }", "    x();", "    fn b() {"];
    // 结果只要是个合法区间对就算过。
    let got = compact_hunks(&old, &new, &[(1..1, 1..2)], true);
    assert_eq!(got.len(), 1);
    assert!(got[0].0.start <= got[0].0.end && got[0].1.start <= got[0].1.end);
    let got = compact_hunks(&old, &new, &[(0..0, 0..0)], true);
    assert!(
        got.iter()
            .all(|(o, n)| o.start <= o.end && n.start <= n.end)
    );
}
