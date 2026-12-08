//! 逐行追溯的测试：改动前后的行沿袭，改过的行记为未提交；底色槽位同提交同色、相邻不同色。

use ropey::Rope;
use winc_editor::git::{Blame, BlameCommit};

use super::{UNCOMMITTED_BAND, band_slots, shifted};

/// 三次提交，各管一行。
fn blame() -> Blame {
    let commit = |summary: &str| BlameCommit {
        summary: summary.into(),
        ..BlameCommit::default()
    };
    Blame {
        commits: vec![commit("a"), commit("b"), commit("c")],
        lines: vec![0, 1, 2],
    }
}

fn summaries(blame: &Blame) -> Vec<String> {
    let name = |&i: &u32| {
        let c = &blame.commits[i as usize];
        if c.uncommitted {
            "?".into()
        } else {
            c.summary.clone()
        }
    };
    blame.lines.iter().map(name).collect()
}

#[test]
fn shifting_keeps_untouched_lines_and_marks_edits_uncommitted() {
    let old = Rope::from_str("one\ntwo\nthree\n");
    let cases = [
        ("one\nnew\ntwo\nthree\n", vec!["a", "?", "b", "c"]),
        ("one\ntwo!\nthree\n", vec!["a", "?", "c"]),
        ("one\nthree\n", vec!["a", "c"]),
        ("zero\none\ntwo\nthree\n", vec!["?", "a", "b", "c"]),
        ("one\ntwo\nthree\nfour\n", vec!["a", "b", "c", "?"]),
        ("", vec![]),
    ];
    for (new, want) in cases {
        let got = shifted(&blame(), &old, &Rope::from_str(new));
        assert_eq!(summaries(&got), want, "{new:?}");
    }
}

#[test]
fn shifting_reuses_the_uncommitted_commit() {
    let old = Rope::from_str("one\ntwo\nthree\n");
    let once = shifted(&blame(), &old, &Rope::from_str("one\nx\nthree\n"));
    let twice = shifted(
        &once,
        &Rope::from_str("one\nx\nthree\n"),
        &Rope::from_str("one\ny\nthree\n"),
    );
    assert_eq!(twice.commits.len(), once.commits.len());
}

/// 假提交号：字节 `byte` 重复 20 次，40 位十六进制。
fn oid(byte: u8) -> String {
    format!("{byte:02x}").repeat(20)
}

fn commit(oid: String) -> BlameCommit {
    BlameCommit {
        oid,
        ..BlameCommit::default()
    }
}

#[test]
fn bands_keep_same_commits_together_and_neighbours_apart() {
    // 找一个与 oid(1) 散列到同一槽位的提交号。
    let base = crate::theme::blame_slot(&oid(1));
    let other = (2..=u8::MAX)
        .map(oid)
        .find(|other| crate::theme::blame_slot(other) == base)
        .expect("散列应撞到同一个槽");
    // 两块相邻、提交不同：下一块换到别的槽位，两块才分得开。
    let blame = Blame {
        commits: vec![commit(oid(1)), commit(other)],
        lines: vec![0, 0, 1, 1],
    };
    let slots = band_slots(&blame);
    assert_eq!(slots[0], slots[1]);
    assert_eq!(slots[2], slots[3]);
    assert_ne!(slots[1], slots[2]);

    // 同一提交被另一个提交隔开：仍用同一个槽位，不因为中间隔着别的块就换色。
    let different = (2..=u8::MAX)
        .map(oid)
        .find(|other| crate::theme::blame_slot(other) != base)
        .expect("应能找到别的槽位");
    let blame = Blame {
        commits: vec![commit(oid(1)), commit(different)],
        lines: vec![0, 1, 0],
    };
    let slots = band_slots(&blame);
    assert_eq!(slots[0], slots[2]);
    assert_ne!(slots[0], slots[1]);
}

#[test]
fn uncommitted_lines_get_their_own_band() {
    let uncommitted = BlameCommit {
        uncommitted: true,
        ..BlameCommit::default()
    };
    let blame = Blame {
        commits: vec![commit(oid(1)), uncommitted],
        lines: vec![0, 1, 0],
    };
    let slots = band_slots(&blame);
    assert_eq!(slots[1], UNCOMMITTED_BAND);
    assert_eq!(slots[0], slots[2]);
}
