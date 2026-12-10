//! JSX 子文本与代码的着色边界。

use super::*;

#[test]
fn tsx_type_arguments_and_comparisons_remain_code() {
    let source = concat!(
        "const f = <T extends Upper>(x: Input): Output => x;",
        " const result = Left < Right && Above > Below;",
        " const view = <Button<Wrap<Data>>>Body</Button>;",
    );
    assert_eq!(
        texts("a.tsx", source, FollowingLine::default(), TokenKind::Type),
        [
            "T", "Upper", "Input", "Output", "Left", "Right", "Above", "Below", "Button", "Wrap",
            "Data", "Button"
        ],
    );
}
