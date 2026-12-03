//! 列表设置的解析。

use super::*;

#[test]
fn exclude_patterns_are_split_and_deduplicated() {
    let cases: &[(&str, &[&str])] = &[
        ("", &[]),
        (".git, node_modules", &[".git", "node_modules"]),
        ("a，b、 c ,, a", &["a", "b", "c"]),
        ("build/*, !build/keep", &["build/*", "!build/keep"]),
        ("My Folder", &["My Folder"]),
    ];
    for (text, expected) in cases {
        assert_eq!(parse_exclude(text), *expected, "{text:?}");
    }
}
