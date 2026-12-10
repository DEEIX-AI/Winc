//! `cells` 的测试：按行拆分单元格、Tab 与回车在单元格之间移动，以及增删行和列。

use super::*;

fn contents(line: &str) -> Vec<&str> {
    cells(line)
        .iter()
        .map(|c| &line[c.content.clone()])
        .collect()
}

#[test]
fn rows_split_into_cells() {
    assert_eq!(contents("| a | b |"), ["a", "b"]);
    assert_eq!(contents("a | b"), ["a", "b"]);
    assert_eq!(contents("| a \\| b | `c` |"), ["a \\| b", "`c`"]);
    assert_eq!(cells("|  | x |")[0].content, 2..2);
    // 只有 `|` 时没有单元格；空行是一个空单元格；末尾的 `\\|` 中 `|` 未被转义。
    assert!(cells("|").is_empty());
    assert_eq!(contents(""), [""]);
    assert_eq!(contents("| a \\\\|  "), ["a \\\\"]);
    assert!(is_delimiter("|---|:-:|"));
    assert!(is_delimiter("--- | ---"));
    assert!(is_delimiter("  | :--- | ---: |  "));
    assert!(!is_delimiter(""));
    assert!(!is_delimiter("|   |"));
    assert!(!is_delimiter("| : |"));
    assert!(!is_delimiter("| --- \\| --- |"));
    assert!(!is_delimiter("| a | b |"));
    // 与切分单元格相同，按 Unicode 去除两侧空白（全角空格）。
    assert!(is_delimiter("|\u{3000}---\u{3000}|"));
}

#[test]
fn spreadsheet_cells_become_a_table() {
    let text = "名称\t数量\r\n苹果\t3\r\n a|b \t\r\n";
    assert_eq!(
        from_tsv(text).as_deref(),
        Some("| 名称 | 数量 |\n| --- | --- |\n| 苹果 | 3 |\n| a\\|b |  |\n")
    );
    // 只有一行、一列或列数不同时不是表格。
    assert_eq!(from_tsv("a\tb"), None);
    assert_eq!(from_tsv("a\nb"), None);
    assert_eq!(from_tsv("a\tb\nc"), None);
    assert_eq!(from_tsv("\tgcc a.c\n\tstrip a.out"), None);
}
