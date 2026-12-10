//! 基准输出的解析测试：`footprint` 的单位换算与 `WINC` 字段的提取。

use super::*;

#[test]
fn parses_footprint_units() {
    assert_eq!(
        parse_footprint("winc [1]: 64-bit    Footprint: 49 MB (16384 bytes per page)"),
        Some(49.0)
    );
    assert_eq!(
        parse_footprint("x Footprint: 512 KB (16384 bytes per page)"),
        Some(0.5)
    );
    assert_eq!(parse_footprint("nothing here"), None);
}
