//! 系统剪贴板中的图片：注册格式 `"PNG"` 的内容，以及位图（`CF_DIBV5`、`CF_DIB`）。
//!
//! Windows 上图片不经过 arboard：arboard 3.6.1 把位图交给 image crate 的无文件头 BMP 解码器后，
//! 像素紧跟位图头存放的 `CF_DIBV5` 会被多读 12 字节掩码而解码失败（1Password/arboard#234），
//! 截图工具写出的位图正是这种形状。这里直接向系统要数据：`"PNG"` 原样交出，位图由
//! [`super::dib::to_rgba`] 解码。macOS 上同样不经 arboard，见 `crate::macos::pasteboard`。

use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::{CF_DIB, CF_DIBV5};

/// 系统剪贴板中的图片。
pub(crate) enum ClipboardImage {
    /// 注册格式 `"PNG"` 的内容，已经是 PNG，不用解码。
    Png(Vec<u8>),
    /// 位图：`CF_DIBV5` 优先，没有时 `CF_DIB`。
    Dib(Vec<u8>),
}

/// 返回系统剪贴板中的图片；没有图片，或者剪贴板被别的程序占用时返回 `None`。
#[allow(unsafe_code)] // OpenClipboard、IsClipboardFormatAvailable、GetClipboardData
pub(crate) fn clipboard_image() -> Option<ClipboardImage> {
    // SAFETY: 打开剪贴板后只读取格式和数据，读到的内存复制出来，最后关闭剪贴板；打开失败时
    // 什么也不读。
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut image = None;
        if let Some(format) = format_id("PNG") {
            image = read(format).map(ClipboardImage::Png);
        }
        if image.is_none() {
            for format in [CF_DIBV5, CF_DIB] {
                if let Some(dib) = read(u32::from(format)) {
                    image = Some(ClipboardImage::Dib(dib));
                    break;
                }
            }
        }
        CloseClipboard();
        image
    }
}

/// 剪贴板中是否有图片；只问系统有哪些格式，不解码。
#[allow(unsafe_code)] // OpenClipboard、IsClipboardFormatAvailable
pub(crate) fn clipboard_has_image() -> bool {
    // SAFETY: 只询问格式是否存在，不读取任何数据，问完关闭剪贴板。
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let png = format_id("PNG").is_some_and(|format| IsClipboardFormatAvailable(format) != 0);
        let has = png
            || IsClipboardFormatAvailable(u32::from(CF_DIBV5)) != 0
            || IsClipboardFormatAvailable(u32::from(CF_DIB)) != 0;
        CloseClipboard();
        has
    }
}

/// 返回注册格式 `name` 的编号；系统分配不到编号时返回 `None`。
#[allow(unsafe_code)] // RegisterClipboardFormatW
fn format_id(name: &str) -> Option<u32> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: `name` 以 NUL 结尾，在调用期间一直有效；注册只登记格式名，不读写剪贴板。
    match unsafe { RegisterClipboardFormatW(name.as_ptr()) } {
        0 => None,
        format => Some(format),
    }
}

/// 复制剪贴板中格式 `format` 的数据；格式不存在或读不出时返回 `None`。
///
/// # Safety
///
/// 调用时必须已经打开剪贴板，并在返回前不再有别的线程关闭它。
#[allow(unsafe_code)] // IsClipboardFormatAvailable、GetClipboardData、GlobalSize、GlobalLock
unsafe fn read(format: u32) -> Option<Vec<u8>> {
    // SAFETY: 剪贴板已经打开；格式编号来自 `format_id` 或系统常量。
    if unsafe { IsClipboardFormatAvailable(format) } == 0 {
        return None;
    }
    // SAFETY: 同上。取到的是系统放进剪贴板的内存块，本进程只借用，不释放。
    let handle = unsafe { GetClipboardData(format) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: `handle` 非空且指向剪贴板给出的内存块。
    let size = unsafe { GlobalSize(handle) };
    if size == 0 {
        return None;
    }
    // SAFETY: 同上；加锁后返回的指针在对应的 `GlobalUnlock` 之前有效。
    let ptr = unsafe { GlobalLock(handle) }.cast::<u8>();
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` 指向 `size` 个字节的可读内存，复制在本函数返回前完成。
    let bytes = unsafe { std::slice::from_raw_parts(ptr, size) }.to_vec();
    // SAFETY: 与上面的 `GlobalLock` 配对；数据已经复制出来，不再使用 `ptr`。
    unsafe { GlobalUnlock(handle) };
    Some(bytes)
}
