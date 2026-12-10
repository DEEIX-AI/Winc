//! `layout` 的测试：折行时标点的处理。

use super::*;

/// 结束标点不放在行首，开始括号不留在行尾；每个字符按 1 个单位宽计算。
#[test]
fn wrapped_text_keeps_punctuation_with_its_neighbours() {
    for (text, width, lines) in [
        ("你好，世界。", 2.0, &["你", "好，", "世", "界。"][..]),
        ("运行（测试）完成", 3.0, &["运行", "（测", "试）完", "成"]),
        (
            "已开启「Python」插件",
            9.0,
            &["已开启", "「Python」插", "件"],
        ),
    ] {
        let wrapped = wrap::wrap_text(text, width, |s| s.chars().count() as f32);
        assert_eq!(wrapped, lines, "{text}");
    }
}
