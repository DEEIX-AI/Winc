//! 本地时间的短格式：月和日、时和分。

/// 返回 Unix 毫秒 `ms` 在本机时区的 `MM/DD HH:MM`。
pub(super) fn stamp(ms: u64) -> String {
    let secs = i64::try_from(ms / 1000).unwrap_or(i64::MAX);
    let (_, month, day, hour, minute, _) = local_time_at(secs);
    format!("{month:02}/{day:02} {hour:02}:{minute:02}")
}

/// 返回 Unix 秒 `secs` 在本机时区的时间：年、月、日、时、分、秒。夏令时按那一刻的规则算。
#[cfg(unix)]
#[allow(unsafe_code)] // localtime_r
fn local_time_at(secs: i64) -> (i32, i32, i32, i32, i32, i32) {
    let time = secs as libc::time_t;
    let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: `localtime_r` 只读 `time`、只写传入的结构体，失败时返回空指针。
    if unsafe { libc::localtime_r(&time, tm.as_mut_ptr()).is_null() } {
        return (1970, 1, 1, 0, 0, 0);
    }
    // SAFETY: 调用成功时结构体已初始化。
    let tm = unsafe { tm.assume_init() };
    let (year, month) = (tm.tm_year + 1900, tm.tm_mon + 1);
    (year, month, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// 返回 Unix 秒 `secs` 在本机时区的时间：年、月、日、时、分、秒。夏令时按那一刻的规则算。
#[cfg(windows)]
#[allow(unsafe_code)] // FileTimeToSystemTime、SystemTimeToTzSpecificLocalTime
fn local_time_at(secs: i64) -> (i32, i32, i32, i32, i32, i32) {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // FILETIME 从 1601 年起，以 100 纳秒为单位。
    let Some(ticks) = (secs.checked_add(11_644_473_600))
        .and_then(|s| u64::try_from(s).ok())
        .and_then(|s| s.checked_mul(10_000_000))
    else {
        return (1970, 1, 1, 0, 0, 0);
    };
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (
        std::mem::MaybeUninit::<SYSTEMTIME>::zeroed(),
        std::mem::MaybeUninit::<SYSTEMTIME>::zeroed(),
    );
    // SAFETY: 两个函数只读、写传入的结构体，失败时返回 0；第一个参数为空指针时按当前时区换算。
    let ok = unsafe {
        FileTimeToSystemTime(&file, utc.as_mut_ptr()) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), utc.as_ptr(), local.as_mut_ptr())
                != 0
    };
    if !ok {
        return (1970, 1, 1, 0, 0, 0);
    }
    // SAFETY: 调用成功时结构体已初始化。
    let t = unsafe { local.assume_init() };
    let field = i32::from;
    let (year, month, day) = (field(t.wYear), field(t.wMonth), field(t.wDay));
    (
        year,
        month,
        day,
        field(t.wHour),
        field(t.wMinute),
        field(t.wSecond),
    )
}

#[cfg(not(any(unix, windows)))]
fn local_time_at(_secs: i64) -> (i32, i32, i32, i32, i32, i32) {
    (1970, 1, 1, 0, 0, 0)
}
