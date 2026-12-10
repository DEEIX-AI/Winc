//! `display_link` 的测试：代码发出的每条 `QuartzCore` 消息都存在且参数编码一致。

use super::*;
use crate::macos::tests::method_encoding;

#[test]
fn display_link_messages_match_quartz_core() {
    // 只在 macOS 14 起有：更早的系统上 `new` 返回 `None`，不发这些消息。
    let Some(class) = AnyClass::get(c"CADisplayLink") else {
        return;
    };
    if class
        .instance_method(sel!(setPreferredFrameRateRange:))
        .is_none()
    {
        return;
    }
    assert_eq!(
        method_encoding(c"CADisplayLink", sel!(setPreferredFrameRateRange:), true),
        format!("v@:{}", FrameRateRange::ENCODING)
    );
    assert_eq!(
        method_encoding(c"CADisplayLink", sel!(setPaused:), true),
        format!("v@:{}", Bool::ENCODING)
    );
    assert_eq!(
        method_encoding(c"CADisplayLink", sel!(addToRunLoop:forMode:), true),
        "v@:@@"
    );
    assert_eq!(
        method_encoding(c"CADisplayLink", sel!(invalidate), true),
        "v@:"
    );
    assert_eq!(
        method_encoding(c"NSView", sel!(displayLinkWithTarget:selector:), true),
        "@@:@:"
    );

    // 接收回调的类：方法存在，未设置回调时调用也不会出错。
    let target = target_class().unwrap();
    assert!(target.instance_method(sel!(wincFrame:)).is_some());
    frame(std::ptr::null_mut(), sel!(wincFrame:), std::ptr::null_mut());
}
