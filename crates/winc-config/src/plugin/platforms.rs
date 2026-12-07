//! 插件清单中的运行平台及继承规则。

use crate::Json;

use super::keys::PLATFORM_NAMES;

/// 插件支持的操作系统。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// macOS。
    Macos = 1,
    /// Linux（含 WSL）。
    Linux = 2,
    /// Windows。
    Windows = 4,
}

impl Platform {
    /// 本机操作系统。
    pub const LOCAL: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::Macos
    } else {
        Self::Linux
    };

    /// 返回清单中使用的系统名称，也是 `${host:os}` 的取值。
    pub fn key(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }

    /// 返回界面中使用的系统名称。
    pub fn name(self) -> &'static str {
        match self {
            Self::Macos => "macOS",
            Self::Linux => "Linux",
            Self::Windows => "Windows",
        }
    }
}

/// 清单项适用的系统集合。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Platforms(u8);

impl Platforms {
    /// 未限定平台的清单项。
    pub const ALL: Self = Self(7);
    /// 尚未识别的 Unix 主机需要同时适用的系统。
    pub const UNIX: Self = Self(3);

    pub(super) fn read(item: &Json, default: Self) -> Option<Self> {
        let Some(value) = item.get("platforms") else {
            return Some(default);
        };
        let mut found = Self::default();
        for value in value.as_array()? {
            let platform = match value
                .as_str()
                .filter(|name| PLATFORM_NAMES.contains(name))?
            {
                "macos" => Platform::Macos,
                "linux" => Platform::Linux,
                "windows" => Platform::Windows,
                _ => return None,
            };
            if !default.contains(platform) || found.contains(platform) {
                return None;
            }
            found.0 |= platform as u8;
        }
        (!found.is_empty()).then_some(found)
    }

    /// 是否包含单个系统。
    pub fn contains(self, platform: Platform) -> bool {
        self.0 & platform as u8 != 0
    }

    /// 是否覆盖所给系统集合。
    pub fn includes(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// 是否没有适用系统。
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// 按界面显示顺序返回所有适用系统。
    pub fn iter(self) -> impl Iterator<Item = Platform> {
        [Platform::Macos, Platform::Linux, Platform::Windows]
            .into_iter()
            .filter(move |&platform| self.contains(platform))
    }

    /// 移除另一个清单项已占用的系统。
    pub fn without(self, used: Self) -> Self {
        Self(self.0 & !used.0)
    }
}
