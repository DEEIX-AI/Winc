//! `dialogs` 的测试：图标像素写入位图后不变形，以及代码发出的每条 `AppKit` 消息都真实存在且
//! 参数编码与传入类型一致。

use super::*;
use crate::macos::tests::method_encoding;

#[test]
fn panel_messages_match_appkit_signatures() {
    // 面板不能在测试中弹出（会显示在屏幕上，且必须在主线程），因此只核对发出的每条消息在
    // AppKit 中确实存在，且参数类型与传入的一致。
    let encoding = method_encoding;

    let bool_setter = "v@:B";
    for name in [
        sel!(setCanChooseFiles:),
        sel!(setCanChooseDirectories:),
        sel!(setAllowsMultipleSelection:),
    ] {
        assert_eq!(encoding(c"NSOpenPanel", name, true), bool_setter);
    }
    for name in [
        sel!(setPrompt:),
        sel!(setNameFieldLabel:),
        sel!(setNameFieldStringValue:),
        sel!(setDirectoryURL:),
    ] {
        assert_eq!(encoding(c"NSSavePanel", name, true), "v@:@");
    }
    assert_eq!(encoding(c"NSSavePanel", sel!(URL), true), "@@:");
    assert_eq!(
        encoding(
            c"NSSavePanel",
            sel!(beginSheetModalForWindow:completionHandler:),
            true
        ),
        "v@:@@?"
    );
    assert_eq!(encoding(c"NSOpenPanel", sel!(openPanel), false), "@@:");
    assert_eq!(encoding(c"NSSavePanel", sel!(savePanel), false), "@@:");
    assert_eq!(encoding(c"NSWindow", sel!(attachedSheet), true), "@@:");
    assert_eq!(
        encoding(c"NSURL", sel!(fileURLWithPath:isDirectory:), false),
        "@@:@B"
    );
    assert!(encoding(c"NSURL", sel!(fileSystemRepresentation), true).ends_with("*@:"));

    // 右键菜单。
    assert_eq!(
        encoding(c"NSMenu", sel!(setAutoenablesItems:), true),
        bool_setter
    );
    assert_eq!(encoding(c"NSMenu", sel!(addItem:), true), "v@:@");
    assert_eq!(encoding(c"NSMenu", sel!(setMinimumWidth:), true), "v@:d");
    assert_eq!(
        encoding(
            c"NSMenu",
            sel!(popUpMenuPositioningItem:atLocation:inView:),
            true
        ),
        "B@:@{CGPoint=dd}@"
    );
    assert_eq!(
        encoding(
            c"NSMenuItem",
            sel!(initWithTitle:action:keyEquivalent:),
            true
        ),
        "@@:@:@"
    );
    assert_eq!(
        encoding(c"NSMenuItem", sel!(setKeyEquivalentModifierMask:), true),
        "v@:Q"
    );
    assert_eq!(encoding(c"NSMenuItem", sel!(setTag:), true), "v@:q");
    assert_eq!(encoding(c"NSMenuItem", sel!(setState:), true), "v@:q");
    assert_eq!(encoding(c"NSMenuItem", sel!(tag), true), "q@:");
    assert_eq!(
        encoding(c"NSMenuItem", sel!(setEnabled:), true),
        bool_setter
    );
    assert_eq!(encoding(c"NSMenuItem", sel!(setTarget:), true), "v@:@");
    assert_eq!(encoding(c"NSMenuItem", sel!(separatorItem), false), "@@:");

    // 最近项目菜单：小字、图标、悬停提示。
    assert_eq!(encoding(c"NSMenuItem", sel!(setSubtitle:), true), "v@:@");
    assert_eq!(encoding(c"NSMenuItem", sel!(setImage:), true), "v@:@");
    assert_eq!(encoding(c"NSMenuItem", sel!(setToolTip:), true), "v@:@");
    assert_eq!(
        encoding(
            c"NSBitmapImageRep",
            sel!(initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bytesPerRow:bitsPerPixel:),
            true
        ),
        "@@:^*qqqqBB@qq"
    );
    assert_eq!(encoding(c"NSBitmapImageRep", sel!(bitmapData), true), "*@:");
    assert_eq!(
        encoding(
            c"NSBitmapImageRep",
            sel!(bitmapImageRepByRetaggingWithColorSpace:),
            true
        ),
        "@@:@"
    );
    assert_eq!(
        encoding(c"NSColorSpace", sel!(sRGBColorSpace), false),
        "@@:"
    );
    assert_eq!(
        encoding(c"NSImage", sel!(initWithSize:), true),
        "@@:{CGSize=dd}"
    );
    assert_eq!(encoding(c"NSImage", sel!(addRepresentation:), true), "v@:@");

    // 确认框。
    for name in [sel!(setMessageText:), sel!(setInformativeText:)] {
        assert_eq!(encoding(c"NSAlert", name, true), "v@:@");
    }
    assert_eq!(
        encoding(c"NSAlert", sel!(addButtonWithTitle:), true),
        "@@:@"
    );
    assert_eq!(
        encoding(
            c"NSAlert",
            sel!(beginSheetModalForWindow:completionHandler:),
            true
        ),
        "v@:@@?"
    );
    assert_eq!(encoding(c"NSButton", sel!(setKeyEquivalent:), true), "v@:@");
    assert_eq!(
        encoding(c"NSAlert", sel!(setShowsSuppressionButton:), true),
        bool_setter
    );
    assert_eq!(encoding(c"NSAlert", sel!(suppressionButton), true), "@@:");
    assert_eq!(encoding(c"NSButton", sel!(setTitle:), true), "v@:@");
    assert_eq!(encoding(c"NSButton", sel!(state), true), "q@:");
    assert_eq!(
        encoding(c"NSButton", sel!(setKeyEquivalentModifierMask:), true),
        "v@:Q"
    );

    // 废纸篓。
    assert_eq!(encoding(c"NSURL", sel!(fileURLWithPath:), false), "@@:@");
    assert_eq!(
        encoding(
            c"NSFileManager",
            sel!(trashItemAtURL:resultingItemURL:error:),
            true
        ),
        "B@:@^@^@"
    );
    assert_eq!(
        encoding(c"NSError", sel!(localizedDescription), true),
        "@@:"
    );
}
