//! Windows 上跟随系统的深浅色外观。
//!
//! 外观记录在注册表当前用户的 `Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`
//! 键的 `AppsUseLightTheme` 值（1 为浅色，0 为深色）。系统切换深浅色时 winit 收到
//! `WM_SETTINGCHANGE` 广播，用 uxtheme 未公开的 `ShouldAppsUseDarkMode`（序号 132）重算，
//! 该接口在进程内返回切换前的旧值，winit 因此不发出 `ThemeChanged`，`Window::theme` 也停留在
//! 旧值。这里不依赖 winit，直接读注册表并监视其变化，经 `UserEvent::SystemThemeChanged` 分发
//! （X11、Wayland 上是 `crate::color_scheme` 的门户版本）。

use winit::window::Theme;

/// 系统当前的外观：读注册表得出，读不到时返回 `None`。
///
/// 不问 `window.theme()`：winit 记录的外观在系统切换后过期（见模块文档）。
#[allow(unsafe_code)] // RegGetValueW
pub fn current() -> Option<Theme> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let value: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    let mut data: u32 = 0;
    let mut bytes = size_of::<u32>() as u32;
    // SAFETY: 键路径和值名都以 NUL 结尾；`data` 与 `bytes` 描述同一段内存，调用期间有效；
    // 类型参数为空表示不需要返回实际类型。
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut data).cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    Some(if data == 0 { Theme::Dark } else { Theme::Light })
}

/// 在后台等待系统外观变化，每次变化以新的外观调用 `changed`；建窗口之前调用一次。
///
/// 监视的是注册表而不是等 `WM_SETTINGCHANGE` 广播：定时切换深浅色的工具直接写注册表，这条
/// 路径也能覆盖。一次注册只通知一次，每轮等完都重新打开键、重新注册。启动时不主动调用一次
/// `changed`（建窗口时已用 [`current`] 取初值）；中途失败时线程安静退出，启动时读到的初值
/// 不受影响。
#[allow(unsafe_code)] // RegOpenKeyExW、CreateEventW、RegNotifyChangeKeyValue、WaitForSingleObject、RegCloseKey、CloseHandle
pub fn watch(changed: impl Fn(Theme) + Send + 'static) {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, KEY_QUERY_VALUE, REG_NOTIFY_CHANGE_LAST_SET,
        RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW,
    };
    use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
    std::thread::spawn(move || {
        // 一轮：打开键、建事件、注册通知、等变化、清理；一次注册只通知一次，下一轮重新来。
        loop {
            let key: Vec<u16> =
                "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
                    .encode_utf16()
                    .collect();
            let mut opened: HKEY = std::ptr::null_mut();
            // SAFETY: 键路径以 NUL 结尾；`opened` 是有效的输出位置。
            if unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    0,
                    KEY_NOTIFY | KEY_QUERY_VALUE,
                    &mut opened,
                )
            } != ERROR_SUCCESS
            {
                return;
            }
            // SAFETY: 不带安全属性、不命名（空指针），`bManualReset` 与 `bInitialState` 均为 0：
            // 创建自动复位、无信号的事件；失败时返回空句柄。
            let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
            if event.is_null() {
                // SAFETY: `opened` 刚打开且不再使用；关闭失败没有其他影响。
                unsafe { RegCloseKey(opened) };
                return;
            }
            // SAFETY: `opened` 已打开；`event` 非空且刚创建；`bWatchSubtree` 为 0（只看本键
            // 的值），`fAsynchronous` 为 1（变化时触发事件而不是调用回调）。
            if unsafe { RegNotifyChangeKeyValue(opened, 0, REG_NOTIFY_CHANGE_LAST_SET, event, 1) }
                != ERROR_SUCCESS
            {
                // SAFETY: 两个句柄都已打开且不再使用；关闭失败没有其他影响。
                unsafe {
                    RegCloseKey(opened);
                    CloseHandle(event);
                }
                return;
            }
            // SAFETY: `event` 是本线程创建且尚未关闭的有效句柄；`INFINITE` 表示没有超时。
            unsafe { WaitForSingleObject(event, INFINITE) };
            // SAFETY: 两个句柄都已打开且不再使用；关闭失败没有其他影响。
            unsafe {
                RegCloseKey(opened);
                CloseHandle(event);
            }
            if let Some(theme) = current() {
                changed(theme);
            }
        }
    });
}
