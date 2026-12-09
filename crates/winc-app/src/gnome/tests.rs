//! `gnome` 的测试：`button-layout` 的解析。

use super::*;

use WindowControl::{Close, Maximize, Minimize};

/// 按冒号前左、冒号后右、各自从左到右的排布。
fn layout(left: &[WindowControl], right: &[WindowControl]) -> WindowControls {
    WindowControls {
        left: left.to_vec(),
        right: right.to_vec(),
    }
}

#[test]
fn buttons_go_to_the_end_and_order_the_layout_gives() {
    assert_eq!(
        layout_of("appmenu:minimize,maximize,close"),
        Some(layout(&[], &[Minimize, Maximize, Close]))
    );
    assert_eq!(
        layout_of("close,minimize,maximize:"),
        Some(layout(&[Close, Minimize, Maximize], &[]))
    );
    assert_eq!(
        layout_of("close:minimize,maximize"),
        Some(layout(&[Close], &[Minimize, Maximize]))
    );
    assert_eq!(layout_of("appmenu:close"), Some(layout(&[], &[Close])));
}

#[test]
fn a_layout_without_buttons_or_a_colon_is_not_used() {
    assert_eq!(layout_of("appmenu:"), None);
    assert_eq!(layout_of("minimize,maximize,close"), None);
}
