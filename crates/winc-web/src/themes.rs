//! 主题导出：内置主题来自 `winc-theme`（经 `scripts/sync-winc-theme.mjs` 生成的
//! `themes_generated.json`），避免将 `cpui-render`/`fontconfig` 引入静态 musl 网关。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const GENERATED_THEMES_JSON: &str = include_str!("themes_generated.json");

/// 一套导出到前端的主题定义。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeEntryDto {
    /// 主题标识（如 `winc-day`、`winc-night`）。
    pub id: String,
    /// 是否深色主题。
    pub dark: bool,
    /// 多语言显示名。
    pub names: BTreeMap<String, String>,
    /// 完整 `Palette` 色板 JSON 对象。
    pub palette: Value,
}

/// `GET /api/themes` 响应体。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemesResponse {
    /// 默认浅色主题 id。
    pub default_light: &'static str,
    /// 默认深色主题 id。
    pub default_dark: &'static str,
    /// 所有内置主题。
    pub themes: Vec<ThemeEntryDto>,
}

/// 解析内置主题列表。
pub fn load_themes() -> ThemesResponse {
    #[derive(Deserialize)]
    struct Raw {
        themes: Vec<ThemeEntryDto>,
    }
    let raw: Raw =
        serde_json::from_str(GENERATED_THEMES_JSON).expect("themes_generated.json 必须有效");
    ThemesResponse {
        default_light: "winc-day",
        default_dark: "winc-night",
        themes: raw.themes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_themes_load_with_winc_defaults() {
        let resp = load_themes();
        assert_eq!(resp.default_light, "winc-day");
        assert_eq!(resp.default_dark, "winc-night");
        assert!(resp.themes.len() >= 16);
        assert!(resp.themes.iter().any(|t| t.id == "winc-day" && !t.dark));
        assert!(resp.themes.iter().any(|t| t.id == "winc-night" && t.dark));
        let day = resp.themes.iter().find(|t| t.id == "winc-day").unwrap();
        assert_eq!(day.palette["frameBg"], "#e9ebef");
        assert_eq!(day.palette["editorBg"], "#fbfbfc");
        assert_eq!(day.palette["gitLanes"].as_array().unwrap().len(), 10);
        assert_eq!(day.palette["ansi"].as_array().unwrap().len(), 16);
    }
}
