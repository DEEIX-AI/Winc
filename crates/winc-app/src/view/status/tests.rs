//! 状态栏的测试：分支一项的文字拆成分支名、和上游差的提交数与其余的文字。

use super::*;

#[test]
fn branch_text_splits_into_name_counts_and_the_rest() {
    let split = |text| {
        let (name, counts, rest) = branch_parts(text);
        let counts: Vec<_> = counts.into_iter().map(|c| (c.text, c.side)).collect();
        (name, counts, rest)
    };
    use git::track::Side::{Ahead, Behind};
    assert_eq!(
        split("main ↓2 ↑3 · fetching"),
        (
            "main",
            vec![("↓2".into(), Behind), ("↑3".into(), Ahead)],
            " · fetching"
        )
    );
    assert_eq!(
        split("(abc1234) ↑1"),
        ("(abc1234)", vec![("↑1".into(), Ahead)], "")
    );
    assert_eq!(split("main · rebasing"), ("main", vec![], " · rebasing"));
}
