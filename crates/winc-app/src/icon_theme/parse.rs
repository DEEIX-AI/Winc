//! 读主题文件：图标定义、字体和各组对应。

use winc_config::Json;
use winc_i18n::t;

use super::*;

/// 主题文件的大小上限（字节）：Material Icon Theme 的主题文件约 450 KB。
const THEME_LIMIT: u64 = 16 << 20;

/// VS Code 文件树文字的字号与图标边长之比（13 : 16）：字体图标的字号写成百分比时相对文字。
const TEXT_TO_ICON: f32 = 13.0 / 16.0;

/// 读入主题文件 `path`；`root` 是扩展的目录，`path` 在它里面。
#[allow(clippy::disallowed_methods, reason = "图标主题安装在本机配置目录")]
pub(super) fn load(id: &str, path: &Path, root: &Path) -> Result<IconTheme, String> {
    let error = |e: std::io::Error| format!("{}: {e}", path.display());
    let size = std::fs::metadata(path).map_err(error)?.len();
    if size > THEME_LIMIT {
        return Err(format!(
            "{}: {}",
            path.display(),
            t!("icon-theme-too-large")
        ));
    }
    let text = std::fs::read_to_string(path).map_err(error)?;
    // 主题文件所在的目录（相对扩展目录，用 `/` 分隔），主题中的路径相对它。
    let dir = path
        .parent()
        .and_then(|dir| dir.strip_prefix(root).ok())
        .map(|dir| {
            let parts: Vec<_> = dir.iter().map(|part| part.to_string_lossy()).collect();
            parts.join("/")
        })
        .unwrap_or_default();
    from_text(id, &text, root, &dir).map_err(|e| format!("{}: {e}", path.display()))
}

/// 解析主题文件的内容 `text`：主题文件在扩展目录 `root` 下的 `dir` 中。
pub(super) fn from_text(id: &str, text: &str, root: &Path, dir: &str) -> Result<IconTheme, String> {
    let (json, _) = Json::parse_jsonc(text).ok_or_else(|| t!("icon-theme-invalid-file"))?;
    if json.as_object().is_none() {
        return Err(t!("icon-theme-invalid-file").to_owned());
    }
    let fonts = fonts(&json, root, dir);
    let mut index = HashMap::new();
    let mut definitions = Vec::new();
    if let Some(entries) = json.get("iconDefinitions").and_then(Json::as_object) {
        for (name, value) in entries {
            if let Some(definition) = definition(value, root, dir, &fonts) {
                index.insert(name.as_str(), definitions.len() as u32);
                definitions.push(definition);
            }
        }
    }
    let base = associations(&json, &index);
    let light = json.get("light").map(|light| associations(light, &index));
    Ok(IconTheme {
        id: id.to_owned(),
        definitions,
        fonts,
        base,
        light,
        names: RefCell::default(),
        pixels: RefCell::default(),
        font_data: RefCell::default(),
    })
}

/// 把相对 `dir` 的路径 `path` 化成相对扩展目录的路径（用 `/` 分隔）。
///
/// 路径是绝对路径、带盘符，或者经 `..` 跑出扩展目录时返回 `None`：主题来自网上，不能借此读到
/// 扩展以外的文件。
pub(crate) fn resolve(dir: &str, path: &str) -> Option<String> {
    if path.starts_with(['/', '\\']) {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ if part.contains([':', '\0']) => return None,
            _ => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// 主题的 `fonts`：每个字体取第一个能读的文件（WOFF、TTF、OTF；不支持 WOFF2）。
fn fonts(json: &Json, root: &Path, dir: &str) -> Vec<FontSource> {
    let Some(fonts) = json.get("fonts").and_then(Json::as_array) else {
        return Vec::new();
    };
    fonts
        .iter()
        .filter_map(|font| {
            let id = font.get("id").and_then(Json::as_str)?;
            let path = font
                .get("src")
                .and_then(Json::as_array)?
                .iter()
                .filter(|src| {
                    let format = src.get("format").and_then(Json::as_str).unwrap_or("");
                    !format.eq_ignore_ascii_case("woff2")
                })
                .find_map(|src| {
                    let path = src.get("path").and_then(Json::as_str)?;
                    let lower = path.to_ascii_lowercase();
                    let readable = [".woff", ".ttf", ".otf"].iter().any(|e| lower.ends_with(e));
                    readable.then(|| resolve(dir, path)).flatten()
                })?;
            let scale = font.get("size").and_then(Json::as_str).and_then(font_scale);
            Some(FontSource {
                id: id.to_owned(),
                path: root.join(path),
                scale: scale.unwrap_or(TEXT_TO_ICON),
            })
        })
        .collect()
}

/// 一个图标定义：`iconPath` 指向的文件，或 `fontCharacter` 指定的字符。
fn definition(value: &Json, root: &Path, dir: &str, fonts: &[FontSource]) -> Option<Definition> {
    if let Some(path) = value.get("iconPath").and_then(Json::as_str) {
        return Some(Definition::File(root.join(resolve(dir, path)?)));
    }
    let ch = value
        .get("fontCharacter")
        .and_then(Json::as_str)
        .and_then(font_character)?;
    let font = match value.get("fontId").and_then(Json::as_str) {
        Some(id) => fonts.iter().position(|font| font.id == id)?,
        None if fonts.is_empty() => return None,
        None => 0,
    };
    Some(Definition::Glyph {
        font,
        ch,
        color: value
            .get("fontColor")
            .and_then(Json::as_str)
            .and_then(hex_color),
        scale: value
            .get("fontSize")
            .and_then(Json::as_str)
            .and_then(font_scale),
    })
}

/// `fontCharacter` 的字符：写成 `\E001` 的码位，或者字符本身。
pub(super) fn font_character(text: &str) -> Option<char> {
    if let Some(hex) = text.strip_prefix('\\') {
        return char::from_u32(u32::from_str_radix(hex, 16).ok()?);
    }
    let mut chars = text.chars();
    let ch = chars.next()?;
    chars.next().is_none().then_some(ch)
}

/// `#RGB`、`#RRGGBB`、`#RRGGBBAA` 写法的颜色，透明度不用；返回 `0xRRGGBB`。
pub(super) fn hex_color(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 | 4 => {
            let digit = |i: usize| u32::from_str_radix(&hex[i..=i], 16).ok().map(|d| d * 17);
            Some((digit(0)? << 16) | (digit(1)? << 8) | digit(2)?)
        }
        6 | 8 => u32::from_str_radix(&hex[..6], 16).ok(),
        _ => None,
    }
}

/// 字体图标的字号（`150%`、`14px`）相对图标边长的比例，限制在 0.25 到 2 之间。
pub(super) fn font_scale(text: &str) -> Option<f32> {
    let text = text.trim();
    let scale = if let Some(percent) = text.strip_suffix('%') {
        percent.trim().parse::<f32>().ok()? / 100.0 * TEXT_TO_ICON
    } else {
        text.strip_suffix("px")?.trim().parse::<f32>().ok()? / ICON_SIZE
    };
    scale.is_finite().then(|| scale.clamp(0.25, 2.0))
}

/// 主题（或其中的 `light`）里的各组对应；名字和扩展名转成小写，指向不存在的图标的项不要。
fn associations(json: &Json, index: &HashMap<&str, u32>) -> Associations {
    let single = |key: &str| {
        let name = json.get(key)?.as_str()?;
        index.get(name).copied()
    };
    let table = |key: &str| -> HashMap<String, u32> {
        let Some(entries) = json.get(key).and_then(Json::as_object) else {
            return HashMap::new();
        };
        entries
            .iter()
            .filter_map(|(name, icon)| Some((name.to_lowercase(), *index.get(icon.as_str()?)?)))
            .collect()
    };
    Associations {
        file: single("file"),
        folder: single("folder"),
        folder_expanded: single("folderExpanded"),
        file_extensions: table("fileExtensions"),
        file_names: table("fileNames"),
        folder_names: table("folderNames"),
        folder_names_expanded: table("folderNamesExpanded"),
        language_ids: table("languageIds"),
    }
}
