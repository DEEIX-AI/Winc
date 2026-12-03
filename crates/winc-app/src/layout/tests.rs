//! `layout` 的测试：命中的区域取靠前一条。

use super::*;

#[test]
fn hit_takes_the_first_region_under_the_point() {
    let regions = [
        (Rect::new(0.0, 0.0, 10.0, 10.0), 'a'),
        (Rect::new(5.0, 5.0, 10.0, 10.0), 'b'),
    ];
    assert_eq!(hit(&regions, 7.0, 7.0), Some('a'));
    assert_eq!(hit(&regions, 12.0, 12.0), Some('b'));
    assert_eq!(hit(&regions, 30.0, 30.0), None);
}
