//! 词边界的测试：泰文、老挝文按词切开，其他文字和词内不切。

use super::*;

/// 返回按 [`word_breaks`] 切开后的各段。
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    for at in word_breaks(text).into_iter().chain([text.len()]) {
        out.push(&text[from..at]);
        from = at;
    }
    out
}

#[test]
fn thai_and_lao_split_between_words() {
    assert_eq!(words("สวัสดีครับ"), ["สวัสดี", "ครับ"]);
    assert_eq!(words("ພາສາລາວ"), ["ພາສາ", "ລາວ"]);
}
