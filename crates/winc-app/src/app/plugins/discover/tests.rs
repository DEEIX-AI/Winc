//! 菜单各项的文字：写短的路径与其他项相同时换回完整的路径。

use super::*;

#[test]
fn a_short_label_that_matches_another_entry_shows_the_full_path() {
    let row = |value: &str, title: &str| Row::Value(value.to_owned(), title.to_owned(), None);
    let mut rows = vec![
        row("", "Auto"),
        row("venv/bin/python", "venv/bin/python"),
        row("/p/venv/bin/python", "venv/bin/python"),
        row("/p/.venv/bin/python", ".venv/bin/python"),
        Row::Browse,
    ];
    distinct(&mut rows, &[2, 3]);
    assert_eq!(rows[1], row("venv/bin/python", "venv/bin/python"));
    assert_eq!(rows[2], row("/p/venv/bin/python", "/p/venv/bin/python"));
    assert_eq!(rows[3], row("/p/.venv/bin/python", ".venv/bin/python"));
}
