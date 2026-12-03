//! `display_link` 的测试：显示链接按应用的方式加入运行循环后确实被唤醒，以及代码发出的每条
//! `QuartzCore` 消息都存在且参数编码一致。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::macos::tests::method_encoding;

/// 显示链接加入 `run_loop` 后运行 0.3 秒，返回回调是否被调用：`add` 负责把链接加入运行循环。
/// 只计本链接的目标收到的回调。拿不到屏幕或系统不支持屏幕的显示链接时返回 `None`。
///
/// # Safety
///
/// 在有运行循环的线程上调用；`add` 收到的是有效的 `CADisplayLink` 和当前线程的 `NSRunLoop`。
unsafe fn fires(add: unsafe fn(&AnyObject, *mut AnyObject)) -> Option<bool> {
    // SAFETY: 都是公开 API；`screen`、`link` 经判空后使用，`run_loop` 是当前线程的运行循环；
    // 显示链接用完后调用 `invalidate`，登记的回调在目标释放前移除。
    unsafe {
        let screen: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
        let screen = screen.as_ref()?;
        if !msg_send![screen, respondsToSelector: sel!(displayLinkWithTarget:selector:)] {
            return None;
        }
        let target: Retained<AnyObject> = msg_send![target_class().unwrap(), new];
        let link: *mut AnyObject =
            msg_send![screen, displayLinkWithTarget: &*target, selector: sel!(wincFrame:)];
        let link = Retained::retain(link)?;
        // 回调按目标对象的地址登记：目标存活期间地址不会给别的对象，其他测试的回调不计入。
        let key = Retained::as_ptr(&target) as usize;
        let frames = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&frames);
        TICKS.lock().unwrap().push((
            key,
            Arc::new(move || {
                counter.fetch_add(1, Ordering::Relaxed);
            }),
        ));
        let run_loop: *mut AnyObject = msg_send![class!(NSRunLoop), currentRunLoop];
        add(&link, run_loop);
        let until: *mut AnyObject = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.3f64];
        let _: () = msg_send![run_loop, runUntilDate: until];
        let _: () = msg_send![&*link, invalidate];
        TICKS.lock().unwrap().retain(|(target, _)| *target != key);
        Some(frames.load(Ordering::Relaxed) > 0)
    }
}

/// 对照：把显示链接加入运行循环的默认模式，即 `runUntilDate:` 运行的模式。
///
/// # Safety
///
/// 同 [`schedule`]。
unsafe fn schedule_default(link: &AnyObject, run_loop: *mut AnyObject) {
    // SAFETY: 由调用方保证 `link`、`run_loop` 有效；`NSDefaultRunLoopMode` 是 Foundation 导出的
    // 常量，在进程内始终有效。
    unsafe {
        let _: () = msg_send![link, addToRunLoop: run_loop, forMode: NSDefaultRunLoopMode];
    }
}

#[link(name = "Foundation", kind = "framework")]
// SAFETY: `NSDefaultRunLoopMode` 是 Foundation 导出的指向 NSString 的全局变量，由框架在链接时
// 提供，在进程整个生命周期内有效。
unsafe extern "C" {
    /// Foundation 导出的默认模式常量。
    static NSDefaultRunLoopMode: &'static AnyObject;
}

#[test]
fn a_scheduled_display_link_fires() {
    // 加入运行循环的方式不对（例如另外创建内容为 "kCFRunLoopCommonModes" 的字符串当作模式）时，
    // 显示链接一次也不会被调用，动画只画第一帧。用屏幕的显示链接（不依赖窗口）按应用的方式
    // 加入当前线程的运行循环；没有被调用时，再用加入默认模式的显示链接对照：对照也没有被调用，
    // 说明这台机器的屏幕不刷新（没有图形会话的虚拟机），无从检查。
    // SAFETY: 测试线程有自己的运行循环；`schedule`、`schedule_default` 的前提由 `fires` 满足。
    unsafe {
        if fires(schedule) != Some(false) {
            return;
        }
        assert_ne!(fires(schedule_default), Some(true), "显示链接没有被叫");
    }
}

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
