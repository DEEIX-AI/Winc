use winc_preview::markdown::{parse, split_list_items};

use super::{InsertSide, TextInsert, plan_block_insert, plan_list_item_insert};

/// 对 `text` 应用 `insert`，并在光标位置插入 `|` 方便断言。
fn apply_with_caret(text: &str, insert: TextInsert) -> String {
    let mut out = format!(
        "{}{}{}",
        &text[..insert.range.start],
        insert.text,
        &text[insert.range.end..]
    );
    out.insert(insert.caret, '|');
    out
}

fn insert_block_live(text: &str, block: usize, side: InsertSide) -> String {
    insert_block_mode(text, block, side, true)
}

fn insert_block_split(text: &str, block: usize, side: InsertSide) -> String {
    insert_block_mode(text, block, side, false)
}

fn insert_block_mode(text: &str, block: usize, side: InsertSide, live: bool) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let parsed = parse(text);
    let plan =
        plan_block_insert(text, &parsed.ranges, block, side, eol, live).expect("应生成插入方案");
    apply_with_caret(text, plan)
}

fn insert_item(text: &str, item: usize, side: InsertSide) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let list = split_list_items(text).expect("应拆出列表项");
    let plan = plan_list_item_insert(text, 0, &list, item, side, eol).expect("应生成插入方案");
    apply_with_caret(text, plan)
}

#[test]
fn inserts_empty_block_above_first_and_middle_blocks() {
    // 可编辑预览：只插入一个空段落行，输入时再由 `insert_typed_text` 补齐与下一块的分隔空行。
    assert_eq!(insert_block_live("甲\n", 0, InsertSide::Above), "|\n甲\n");
    assert_eq!(
        insert_block_live("甲\n\n乙\n", 1, InsertSide::Above),
        "甲\n\n|\n乙\n"
    );
    // 相邻块之间原本没有空行时补齐与上一块的分隔空行。
    assert_eq!(
        insert_block_live("# 标题\n乙\n", 1, InsertSide::Above),
        "# 标题\n\n|\n乙\n"
    );
    // front matter 之后的块上方可插入，不破坏文首的 front matter。
    assert_eq!(
        insert_block_live("---\ntitle: a\n---\n\n乙\n", 1, InsertSide::Above),
        "---\ntitle: a\n---\n\n|\n乙\n"
    );
    // 分栏模式（左侧源码编辑区）：直接留出两侧分隔空行。
    assert_eq!(
        insert_block_split("甲\n", 0, InsertSide::Above),
        "|\n\n甲\n"
    );
    assert_eq!(
        insert_block_split("甲\n\n乙\n", 1, InsertSide::Above),
        "甲\n\n|\n\n乙\n"
    );
    assert_eq!(
        insert_block_split("# 标题\n乙\n", 1, InsertSide::Above),
        "# 标题\n\n|\n\n乙\n"
    );
}

#[test]
fn inserts_empty_block_below_blocks_and_at_eof() {
    assert_eq!(
        insert_block_live("甲\n\n乙\n", 0, InsertSide::Below),
        "甲\n\n|\n乙\n"
    );
    assert_eq!(
        insert_block_live("# 标题\n乙\n", 0, InsertSide::Below),
        "# 标题\n\n|\n乙\n"
    );
    // 文末最后一块下方只保留一个空段落位置，不多出尾随空行。
    assert_eq!(insert_block_live("甲\n", 0, InsertSide::Below), "甲\n\n|");
    assert_eq!(insert_block_live("甲", 0, InsertSide::Below), "甲\n\n|");
    // 文末已有多个空行时保留原有尾随空行。
    assert_eq!(
        insert_block_live("甲\n\n\n", 0, InsertSide::Below),
        "甲\n\n|\n\n"
    );
    // 块间分隔空行含空格时仍视为分隔空行，不多插一个空段落。
    assert_eq!(
        insert_block_live("甲\n \n乙\n", 0, InsertSide::Below),
        "甲\n\n| \n乙\n"
    );
    // 代码块下方也能正确插入。
    assert_eq!(
        insert_block_live("```rust\nfn main() {}\n```\n\n乙\n", 0, InsertSide::Below),
        "```rust\nfn main() {}\n```\n\n|\n乙\n"
    );
    // 分栏模式：直接留出两侧分隔空行。
    assert_eq!(
        insert_block_split("甲\n\n乙\n", 0, InsertSide::Below),
        "甲\n\n|\n\n乙\n"
    );
    assert_eq!(
        insert_block_split("甲\n\n\n", 0, InsertSide::Below),
        "甲\n\n|\n\n\n"
    );
}

#[test]
fn preserves_crlf_line_endings_when_inserting_blocks() {
    assert_eq!(
        insert_block_live("甲\r\n\r\n乙\r\n", 1, InsertSide::Above),
        "甲\r\n\r\n|\r\n乙\r\n"
    );
    assert_eq!(
        insert_block_live("甲\r\n\r\n乙\r\n", 0, InsertSide::Below),
        "甲\r\n\r\n|\r\n乙\r\n"
    );
    assert_eq!(
        insert_block_live("甲\r\n", 0, InsertSide::Below),
        "甲\r\n\r\n|"
    );
    assert_eq!(
        insert_block_split("甲\r\n\r\n乙\r\n", 1, InsertSide::Above),
        "甲\r\n\r\n|\r\n\r\n乙\r\n"
    );
}

#[test]
fn inserts_unordered_and_task_list_items_above_and_below() {
    assert_eq!(
        insert_item("- 甲\n- 乙\n", 0, InsertSide::Above),
        "- |\n- 甲\n- 乙\n"
    );
    assert_eq!(
        insert_item("- 甲\n- 乙\n", 1, InsertSide::Above),
        "- 甲\n- |\n- 乙\n"
    );
    assert_eq!(
        insert_item("- 甲\n- 乙\n", 0, InsertSide::Below),
        "- 甲\n- |\n- 乙\n"
    );
    assert_eq!(
        insert_item("- 甲\n- 乙\n", 1, InsertSide::Below),
        "- 甲\n- 乙\n- |\n"
    );
    assert_eq!(
        insert_item("- 甲\n- 乙", 1, InsertSide::Below),
        "- 甲\n- 乙\n- |"
    );
    // 保留星号、缩进和未勾选的任务框。
    assert_eq!(
        insert_item("  * 甲\n  * 乙\n", 0, InsertSide::Below),
        "  * 甲\n  * |\n  * 乙\n"
    );
    assert_eq!(
        insert_item("- [x] 甲\n- [ ] 乙\n", 0, InsertSide::Below),
        "- [x] 甲\n- [ ] |\n- [ ] 乙\n"
    );
    // 嵌套子项归属父项，在父项下方插入同级项落在子项之后。
    assert_eq!(
        insert_item("- 甲\n  - 子项\n- 乙\n", 0, InsertSide::Below),
        "- 甲\n  - 子项\n- |\n- 乙\n"
    );
}

#[test]
fn inserts_loose_and_ordered_list_items_with_renumbering() {
    assert_eq!(
        insert_item("- 甲\n\n- 乙\n", 0, InsertSide::Below),
        "- 甲\n\n- |\n\n- 乙\n"
    );
    assert_eq!(
        insert_item("- 甲\n\n- 乙\n", 1, InsertSide::Below),
        "- 甲\n\n- 乙\n\n- |\n"
    );
    assert_eq!(
        insert_item("1. 甲\n2. 乙\n3. 丙\n", 0, InsertSide::Above),
        "1. |\n2. 甲\n3. 乙\n4. 丙\n"
    );
    assert_eq!(
        insert_item("1. 甲\n2. 乙\n3. 丙\n", 1, InsertSide::Above),
        "1. 甲\n2. |\n3. 乙\n4. 丙\n"
    );
    assert_eq!(
        insert_item("1. 甲\n2. 乙\n3. 丙\n", 1, InsertSide::Below),
        "1. 甲\n2. 乙\n3. |\n4. 丙\n"
    );
    assert_eq!(
        insert_item("1. 甲\n2. 乙\n3. 丙\n", 2, InsertSide::Below),
        "1. 甲\n2. 乙\n3. 丙\n4. |\n"
    );
    // 自定义起始编号与 `)` 分隔符。
    assert_eq!(
        insert_item("5) 甲\n6) 乙\n", 0, InsertSide::Below),
        "5) 甲\n6) |\n7) 乙\n"
    );
    // 全部写作 `1.` 的有序列表保持原样，不改写其余编号。
    assert_eq!(
        insert_item("1. 甲\n1. 乙\n", 0, InsertSide::Below),
        "1. 甲\n1. |\n1. 乙\n"
    );
    // CRLF 有序列表。
    assert_eq!(
        insert_item("1. 甲\r\n2. 乙\r\n", 0, InsertSide::Below),
        "1. 甲\r\n2. |\r\n3. 乙\r\n"
    );
}
