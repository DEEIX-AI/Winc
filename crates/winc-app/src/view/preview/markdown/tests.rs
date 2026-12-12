//! `markdown` 的测试辅助：读取排版结果中图形超出内容的宽度和表格单元格的位置，供预览的
//! 界面测试检查和点击。

use super::*;

#[test]
fn a_skipped_dragged_block_still_registers_its_images() {
    use std::collections::HashMap;
    use std::path::PathBuf;

    let path = PathBuf::from("assets/example.png");
    let items = vec![Item::Image {
        rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        path: path.clone(),
        at: None,
        title: None,
    }];
    let slots: HashMap<PathBuf, ImageSlot> = HashMap::new();
    let (mut shown, mut wanted) = (Vec::new(), Vec::new());
    note_images(&items, 2.0, &slots, &mut shown, &mut wanted);
    assert_eq!(shown, std::slice::from_ref(&path));
    assert_eq!(wanted, [(path.clone(), (20, 20))]);
}
