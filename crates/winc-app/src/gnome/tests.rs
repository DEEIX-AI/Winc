//! `gnome` 的测试：`button-layout` 的解析。

use super::*;

#[test]
fn a_layout_without_buttons_or_a_colon_is_not_used() {
    assert_eq!(layout_of("appmenu:"), None);
    assert_eq!(layout_of("minimize,maximize,close"), None);
}
