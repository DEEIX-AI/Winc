//! 程序坞和应用包的图标：运行期间与退出后都显示设置中选的款式。

#![allow(clippy::disallowed_methods, reason = "只访问本机：应用包在本机的路径")]

use sha2::{Digest, Sha256};

use super::dialogs::icon_image;
use super::files::ns_string;
use super::install::bundle_path;
use super::*;

/// macOS 自定义目录图标在应用包根目录下写入的文件名（`Icon\r`）。
const CUSTOM_ICON_FILE: &str = "Icon\r";

/// 记在 `Icon\r` 扩展属性里的标识名：保存当前写入的图标指纹，用来判断磁盘上的图标是否已匹配，
/// 也避免恢复默认款式时误删用户在访达里自行粘贴的图标。
const ICON_TAG_ATTR: &CStr = c"com.deeix.winc.app-icon";

/// 供 `WincDockTile.docktileplugin` 读取的偏好键名和跨进程通知名。
const DOCK_TILE_ICON_KEY: &str = "WincDockIcon";
const DOCK_TILE_NOTIFICATION: &str = "com.deeix.winc.iconDidChange";

/// `NSBitmapImageFileTypePNG`（`<AppKit/NSBitmapImageRep.h>`）。
const BITMAP_IMAGE_FILE_TYPE_PNG: usize = 4;

/// 把程序坞和应用包的图标换成 `icon`（RGBA 像素，不预乘，边长），`None` 时恢复应用包自带的图标。
///
/// 像素数与边长不符时不改动。须在主线程调用：
/// - 运行期间通过 `NSApplication.setApplicationIconImage:` 立即刷新程序坞与切换器图标；
/// - 写入偏好设置并发送分布式通知给 `WincDockTile.docktileplugin`，使退出后程序坞立即显示当前款式；
/// - 以 `.app` 包运行时同时通过 `NSWorkspace` 维护应用包的 `Icon\r`，使访达与聚焦搜索保持一致。
pub fn set_dock_icon(icon: Option<(Vec<u8>, u32)>) {
    let (image, tag) = match icon {
        Some((rgba, size)) => {
            if rgba.len() != size as usize * size as usize * 4 {
                return;
            }
            let tag = icon_fingerprint(&rgba, size);
            let pixels = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| {
                    let a = u32::from(px[3]);
                    let premultiplied = |c: u8| (u32::from(c) * a + 127) / 255;
                    a << 24
                        | premultiplied(px[0]) << 16
                        | premultiplied(px[1]) << 8
                        | premultiplied(px[2])
                })
                .collect();
            let snapshot = Snapshot {
                pixels,
                width: size,
                height: size,
            };
            // 位图是 Retina 屏上的 2 倍图，逻辑尺寸取一半。
            let logical = size as f32 / 2.0;
            let icon = MenuIcon {
                image: &snapshot,
                size: (logical, logical),
            };
            let Some(image) = icon_image(&icon) else {
                return;
            };
            (Some(image), Some(tag))
        }
        None => (None, None),
    };
    // SAFETY: `NSApplication` 的公开 API，在主线程调用；`setApplicationIconImage:` 接受 `NSImage`
    // 或 `nil`（恢复应用包里的图标），图像由 `Retained` 持有到调用结束，系统自行保留。
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let ptr: *const AnyObject = image
            .as_deref()
            .map_or(std::ptr::null(), std::ptr::from_ref);
        let () = msg_send![app, setApplicationIconImage: ptr];
    }
    sync_dock_tile_plugin(image.as_deref());
    if let Some(bundle) = bundle_path() {
        set_bundle_icon(&bundle, image.as_deref(), tag);
    }
}

/// 将 `image` 编码为 PNG `NSData`，供 `WincDockTile.docktileplugin` 读取。
fn png_data(image: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: `NSImage.representations`、`NSArray.firstObject`、`NSDictionary.dictionary` 和
    // `NSBitmapImageRep.representationUsingType:properties:` 都是公开 API，返回值先判空再保留。
    unsafe {
        let reps: *mut AnyObject = msg_send![image, representations];
        let rep: *mut AnyObject = msg_send![reps.as_ref()?, firstObject];
        let rep = rep.as_ref()?;
        let empty: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
        let data: *mut AnyObject = msg_send![
            rep,
            representationUsingType: BITMAP_IMAGE_FILE_TYPE_PNG,
            properties: empty.as_ref()?
        ];
        Retained::retain(data)
    }
}

/// 将当前图标的 PNG 写入偏好设置并通知 `WincDockTile.docktileplugin` 刷新；内容未变时跳过。
fn sync_dock_tile_plugin(image: Option<&AnyObject>) {
    let Some(key) = ns_string(DOCK_TILE_ICON_KEY) else {
        return;
    };
    let Some(notification) = ns_string(DOCK_TILE_NOTIFICATION) else {
        return;
    };
    let png = match image {
        Some(image) => {
            let Some(data) = png_data(image) else {
                return;
            };
            Some(data)
        }
        None => None,
    };
    // SAFETY: `NSUserDefaults` 和 `NSDistributedNotificationCenter` 的公开 API，在主线程调用；
    // 对象先判空再使用。主程序写入自身域须用 `standardUserDefaults`（`initWithSuiteName:` 传入
    // 自身 bundle ID 会返回 `nil`）。
    unsafe {
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let Some(defaults) = defaults.as_ref() else {
            return;
        };
        let existing: *mut AnyObject = msg_send![defaults, dataForKey: &*key];
        let unchanged = match (existing.as_ref(), png.as_deref()) {
            (None, None) => true,
            (Some(old), Some(new)) => {
                let eq: bool = msg_send![old, isEqualToData: new];
                eq
            }
            _ => false,
        };
        if unchanged {
            return;
        }
        match png.as_deref() {
            Some(data) => {
                let () = msg_send![defaults, setObject: data, forKey: &*key];
            }
            None => {
                let () = msg_send![defaults, removeObjectForKey: &*key];
            }
        }
        let _: bool = msg_send![defaults, synchronize];
        let center: *mut AnyObject =
            msg_send![class!(NSDistributedNotificationCenter), defaultCenter];
        if !center.is_null() {
            let () = msg_send![
                center,
                postNotificationName: &*notification,
                object: std::ptr::null::<AnyObject>(),
                userInfo: std::ptr::null::<AnyObject>(),
                deliverImmediately: true
            ];
        }
    }
}

/// 计算图标像素和边长的 SHA-256 指纹，写入 `Icon\r` 的扩展属性以核对磁盘上的图标是否已匹配。
fn icon_fingerprint(rgba: &[u8], size: u32) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(size.to_le_bytes());
    hasher.update(rgba);
    hasher.finalize().into()
}

/// 读取 `file` 上由本模块写入的图标指纹；文件不存在、无该属性或长度不符时返回 `None`。
fn read_icon_tag(file: &Path) -> Option<[u8; 32]> {
    let path = CString::new(file.as_os_str().as_bytes()).ok()?;
    let mut buf = [0u8; 32];
    // SAFETY: `path` 和 `ICON_TAG_ATTR` 是以 NUL 结尾的 C 字符串，`buf` 有效且长度为 32 字节，
    // 符合 macOS `getxattr(2)` 约定。
    let len = unsafe {
        libc::getxattr(
            path.as_ptr(),
            ICON_TAG_ATTR.as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            0,
            0,
        )
    };
    (len == 32).then_some(buf)
}

/// 将图标指纹写入 `file` 的扩展属性；失败时忽略。
fn write_icon_tag(file: &Path, tag: [u8; 32]) {
    let Ok(path) = CString::new(file.as_os_str().as_bytes()) else {
        return;
    };
    // SAFETY: `path` 和 `ICON_TAG_ATTR` 是以 NUL 结尾的 C 字符串，`tag` 有效且长度为 32 字节，
    // 符合 macOS `setxattr(2)` 约定。
    unsafe {
        libc::setxattr(
            path.as_ptr(),
            ICON_TAG_ATTR.as_ptr(),
            tag.as_ptr().cast(),
            tag.len(),
            0,
            0,
        );
    }
}

/// 更新 `path` 的修改时间，提示系统的 `IconServices` 和访达刷新应用包图标缓存。
fn touch_bundle(path: &Path) {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return;
    };
    // SAFETY: `path` 是以 NUL 结尾的 C 字符串，`times` 为空表示设为当前时间，符合 `utimes(2)` 约定。
    unsafe {
        libc::utimes(path.as_ptr(), std::ptr::null());
    }
}

/// 把应用包 `bundle` 的自定义图标同步为 `image`（指纹 `tag`），`None` 时清除本模块写入的自定义
/// 图标以恢复应用包自带的图标。
fn set_bundle_icon(bundle: &Path, image: Option<&AnyObject>, tag: Option<[u8; 32]>) {
    let marker = bundle.join(CUSTOM_ICON_FILE);
    let current = read_icon_tag(&marker);
    if current == tag {
        return;
    }
    let Some(path) = bundle.to_str().and_then(ns_string) else {
        return;
    };
    let ptr: *const AnyObject = image.map_or(std::ptr::null(), std::ptr::from_ref);
    let replacing = image.is_some() && marker.exists();
    // SAFETY: `NSWorkspace` 的公开 API，在主线程调用；`setIcon:forFile:options:` 接受 `NSImage`
    // 或 `nil`、`NSString` 和 `NSWorkspaceIconCreationOptions`（`NSUInteger`），图像和路径由
    // 借用与 `Retained` 持有到调用结束。替换已有自定义图标时先清空再写入，促使系统刷新缓存。
    let ok = unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        !workspace.is_null() && {
            if replacing {
                let _: bool = msg_send![
                    workspace,
                    setIcon: std::ptr::null::<AnyObject>(),
                    forFile: &*path,
                    options: 0usize
                ];
            }
            let ok: bool = msg_send![workspace, setIcon: ptr, forFile: &*path, options: 0usize];
            ok
        }
    };
    if ok {
        if let Some(tag) = tag {
            write_icon_tag(&marker, tag);
        }
        touch_bundle(bundle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::tests::method_encoding;

    #[test]
    fn appkit_icon_selectors_match_expected_encodings() {
        assert_eq!(
            method_encoding(c"NSApplication", sel!(setApplicationIconImage:), true),
            "v@:@"
        );
        assert_eq!(
            method_encoding(c"NSWorkspace", sel!(setIcon:forFile:options:), true),
            "B@:@@Q"
        );
        assert_eq!(
            method_encoding(
                c"NSBitmapImageRep",
                sel!(representationUsingType:properties:),
                true
            ),
            "@@:Q@"
        );
        assert_eq!(
            method_encoding(
                c"NSDistributedNotificationCenter",
                sel!(postNotificationName:object:userInfo:deliverImmediately:),
                true
            ),
            "v@:@@@B"
        );
    }

    #[test]
    fn bundle_icon_persists_skips_matching_and_clears() {
        let dir =
            std::env::temp_dir().join(format!("winc-dock-icon-test-{}.app", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let snapshot = Snapshot {
            pixels: vec![0xFFFF_FFFF; 64 * 64],
            width: 64,
            height: 64,
        };
        let icon = MenuIcon {
            image: &snapshot,
            size: (32.0, 32.0),
        };
        let image = icon_image(&icon).expect("icon_image");
        assert!(png_data(&image).is_some());
        let tag_a = [1u8; 32];
        let tag_b = [2u8; 32];
        let marker = dir.join(CUSTOM_ICON_FILE);

        set_bundle_icon(&dir, Some(&image), Some(tag_a));
        assert!(marker.exists());
        assert_eq!(read_icon_tag(&marker), Some(tag_a));
        let before = std::fs::metadata(&marker).unwrap().modified().unwrap();

        // 磁盘上的指纹已匹配：跳过写盘。
        set_bundle_icon(&dir, Some(&image), Some(tag_a));
        assert_eq!(
            std::fs::metadata(&marker).unwrap().modified().unwrap(),
            before
        );

        // 换了新款式：更新图标与指纹。
        set_bundle_icon(&dir, Some(&image), Some(tag_b));
        assert_eq!(read_icon_tag(&marker), Some(tag_b));

        // 恢复默认款式：清除本模块写入的 Icon\r。
        set_bundle_icon(&dir, None, None);
        assert!(!marker.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
