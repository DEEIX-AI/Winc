//! 文件图标主题：VS Code 格式的图标主题（扩展清单中的 `contributes.iconThemes`）。
//!
//! 主题文件把图标的定义（`iconDefinitions`：SVG、PNG 文件或字体中的字符）和文件名、扩展名、
//! 语言、目录名对应起来（`fileNames`、`fileExtensions`、`languageIds`、`folderNames`……），
//! `light` 中是浅色配色专用的对应。查找的先后与 VS Code 相同：完整的文件名、扩展名（从长到短，
//! `d.ts` 先于 `ts`）、语言、默认的 `file`；浅色配色先查 `light` 再查主题本身。
//!
//! 图标按显示的像素大小现画并缓存。主题给不出图标、图标画不出来时用 Winc 自带的图标。
//!
//! 主题从 `.vsix` 文件或 VS Code 已安装的扩展导入，安装在配置目录的
//! `icon-themes` 中（见 [`store`]）；配置的 `iconTheme` 是主题的 id，与 VS Code 的
//! `workbench.iconTheme` 写法相同。正在使用的主题对整个界面线程只有一份（见 [`current`]）。

mod font;
mod parse;
mod raster;
pub(crate) mod store;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use cpui_render::{Frame, Rect};
use winc_preview::image::Pixels;

/// 主题图标画出来的边长（逻辑像素），与 VS Code 文件树中的图标一样大。
pub const ICON_SIZE: f32 = 16.0;

/// 文件名查找结果最多缓存的条数：超过时清空重来。每帧对每个可见的文件名查找一次，缓存免去
/// 每次转小写、查好几张表。
const NAME_CACHE_LIMIT: usize = 8192;

/// 一个图标的来源。
#[derive(Debug, Clone, PartialEq)]
enum Definition {
    /// SVG 或位图文件（绝对路径）。
    File(PathBuf),
    /// 字体中的一个字符。
    Glyph {
        /// 字体在 [`IconTheme::fonts`] 中的下标。
        font: usize,
        /// 字符。
        ch: char,
        /// 颜色 `0xRRGGBB`；没写时用界面的文字颜色。
        color: Option<u32>,
        /// 字号相对图标边长的比例；没写时用字体的。
        scale: Option<f32>,
    },
}

/// 图标字体：文件和字号。
#[derive(Debug, Clone, PartialEq)]
struct FontSource {
    /// 主题中的 id，图标定义的 `fontId` 按它找字体。
    id: String,
    /// WOFF、TTF 或 OTF 文件（绝对路径）。
    path: PathBuf,
    /// 字号相对图标边长的比例。
    scale: f32,
}

/// 一组文件名、目录名到图标（[`IconTheme::definitions`] 的下标）的对应：主题本身一组，`light`
/// 中浅色配色专用的一组。名字和扩展名都已转成小写。
#[derive(Debug, Default, PartialEq)]
struct Associations {
    file: Option<u32>,
    folder: Option<u32>,
    folder_expanded: Option<u32>,
    file_extensions: HashMap<String, u32>,
    file_names: HashMap<String, u32>,
    folder_names: HashMap<String, u32>,
    folder_names_expanded: HashMap<String, u32>,
    language_ids: HashMap<String, u32>,
}

/// 名字查找缓存的键：深浅配色、种类、名字（原样，未转小写）。
type NameKey = (bool, Kind, Box<str>);

/// 画好的图标的缓存键：图标、边长（物理像素）、是否深色配色。
type PixelKey = (u32, u32, bool);

/// 查找图标的对象。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    File,
    Folder,
    OpenFolder,
}

/// 读入的一个图标主题。
#[derive(Debug)]
pub struct IconTheme {
    /// 主题的 id（配置中的 `iconTheme`）。
    id: String,
    /// 全部图标的定义。
    definitions: Vec<Definition>,
    /// 字符图标用的字体。
    fonts: Vec<FontSource>,
    /// 主题本身的对应。
    base: Associations,
    /// 浅色配色专用的对应；主题没有 `light` 时为空。
    light: Option<Associations>,
    /// 名字到图标的查找结果。
    names: RefCell<HashMap<NameKey, Option<u32>>>,
    /// 画好的图标：键是图标、边长（物理像素）、是否深色配色。画不出来的记为 `None`，不再重试。
    pixels: RefCell<HashMap<PixelKey, Option<Arc<Pixels>>>>,
    /// 读入的字体文件，键是 [`IconTheme::fonts`] 的下标；读不出来的记为 `None`。
    font_data: RefCell<HashMap<usize, Option<Rc<Vec<u8>>>>>,
}

impl IconTheme {
    /// 读入主题文件 `path`；`root` 是扩展的目录，主题引用的文件不能在它之外。
    ///
    /// # Errors
    ///
    /// 读不出文件、不是 JSON 对象时返回原因。
    pub fn load(id: &str, path: &Path, root: &Path) -> Result<IconTheme, String> {
        parse::load(id, path, root)
    }

    /// 返回文件 `name` 的图标；主题没有给出时返回 `None`。`dark` 是当前配色是否为深色。
    pub fn file_icon(&self, name: &str, dark: bool) -> Option<u32> {
        self.cached(dark, Kind::File, name, |lower| {
            self.find_file(name, lower, dark)
        })
    }

    /// 返回目录 `name` 的图标，`open` 是目录是否展开；主题没有给出时返回 `None`。
    pub fn folder_icon(&self, name: &str, open: bool, dark: bool) -> Option<u32> {
        let kind = if open { Kind::OpenFolder } else { Kind::Folder };
        self.cached(dark, kind, name, |lower| {
            self.find_folder(lower, open, dark)
        })
    }

    /// 查过的名字直接取结果，否则按小写的名字查找并记下。
    fn cached(
        &self,
        dark: bool,
        kind: Kind,
        name: &str,
        find: impl FnOnce(&str) -> Option<u32>,
    ) -> Option<u32> {
        let key = (dark, kind, Box::<str>::from(name));
        if let Some(&found) = self.names.borrow().get(&key) {
            return found;
        }
        let found = find(&name.to_lowercase());
        let mut names = self.names.borrow_mut();
        if names.len() >= NAME_CACHE_LIMIT {
            names.clear();
        }
        names.insert(key, found);
        found
    }

    /// 按顺序查找的几组对应：浅色配色先查 `light`。
    fn layers(&self, dark: bool) -> impl Iterator<Item = &Associations> {
        let light = if dark { None } else { self.light.as_ref() };
        light.into_iter().chain(Some(&self.base))
    }

    /// 在各组对应的表 `table` 中依次找 `key`。
    fn lookup(
        &self,
        dark: bool,
        key: &str,
        table: impl Fn(&Associations) -> &HashMap<String, u32>,
    ) -> Option<u32> {
        self.layers(dark).find_map(|a| table(a).get(key).copied())
    }

    /// 查找文件的图标：完整的文件名、扩展名（从长到短）、语言、默认的文件图标。
    fn find_file(&self, name: &str, lower: &str, dark: bool) -> Option<u32> {
        if let Some(icon) = self.lookup(dark, lower, |a| &a.file_names) {
            return Some(icon);
        }
        // `a.d.ts` 依次查 `d.ts`、`ts`；`.gitignore` 查 `gitignore`。
        for (dot, _) in lower.match_indices('.') {
            let ext = &lower[dot + 1..];
            if !ext.is_empty()
                && let Some(icon) = self.lookup(dark, ext, |a| &a.file_extensions)
            {
                return Some(icon);
            }
        }
        let language = winc_syntax::detect(name).id;
        for id in vscode_language_ids(language) {
            if let Some(icon) = self.lookup(dark, id, |a| &a.language_ids) {
                return Some(icon);
            }
        }
        self.layers(dark).find_map(|a| a.file)
    }

    /// 查找目录的图标。展开的目录先找展开时专用的图标，没有时用合上时的同名图标。
    fn find_folder(&self, lower: &str, open: bool, dark: bool) -> Option<u32> {
        if open && let Some(icon) = self.lookup(dark, lower, |a| &a.folder_names_expanded) {
            return Some(icon);
        }
        if let Some(icon) = self.lookup(dark, lower, |a| &a.folder_names) {
            return Some(icon);
        }
        let expanded = open
            .then(|| self.layers(dark).find_map(|a| a.folder_expanded))
            .flatten();
        expanded.or_else(|| self.layers(dark).find_map(|a| a.folder))
    }

    /// 把图标 `icon` 画成 `px` × `px` 的位图（不预乘的 RGBA），结果缓存；画不出来时返回 `None`。
    pub fn pixels(&self, icon: u32, px: u32, dark: bool) -> Option<Arc<Pixels>> {
        let key = (icon, px, dark);
        if let Some(found) = self.pixels.borrow().get(&key) {
            return found.clone();
        }
        let drawn = self.render(icon, px, dark).map(Arc::new);
        self.pixels.borrow_mut().insert(key, drawn.clone());
        drawn
    }

    fn render(&self, icon: u32, px: u32, dark: bool) -> Option<Pixels> {
        match self.definitions.get(icon as usize)? {
            Definition::File(path) => raster::file(path, px),
            &Definition::Glyph {
                font,
                ch,
                color,
                scale,
            } => {
                let source = self.fonts.get(font)?;
                let data = self.font_data(font)?;
                // 没写颜色的字符图标用文件树文字的灰色。
                let color = color.unwrap_or(if dark { 0xC5C5C5 } else { 0x424242 });
                let em = px as f32 * scale.unwrap_or(source.scale);
                raster::glyph(&data, ch, em, px, color)
            }
        }
    }

    /// 读入第 `index` 个字体，WOFF 解成 TTF；结果缓存。
    fn font_data(&self, index: usize) -> Option<Rc<Vec<u8>>> {
        if let Some(found) = self.font_data.borrow().get(&index) {
            return found.clone();
        }
        let data = self
            .fonts
            .get(index)
            .and_then(|source| font::load(&source.path))
            .map(Rc::new);
        self.font_data.borrow_mut().insert(index, data.clone());
        data
    }
}

/// VS Code 中与 Winc 的语言 `id` 对应的语言 id，依次查找；名字不同的列出 VS Code 的写法。
fn vscode_language_ids(id: &str) -> impl Iterator<Item = &str> {
    let aliases: &[&str] = match id {
        "shell" => &["shellscript"],
        "tsx" => &["typescriptreact"],
        "batch" => &["bat"],
        "text" => &["plaintext"],
        "common-lisp" => &["commonlisp", "lisp"],
        "protobuf" => &["proto3", "proto"],
        "hcl" => &["terraform"],
        "objective-cpp" => &["objective-cpp", "objectivecpp"],
        _ => &[],
    };
    aliases.iter().copied().chain(Some(id))
}

thread_local! {
    /// 正在使用的图标主题。界面只在一个线程上绘制，各窗口共用这一份。
    static CURRENT: RefCell<Option<Rc<IconTheme>>> = const { RefCell::new(None) };
}

/// 返回正在使用的图标主题；用 Winc 自带的图标时返回 `None`。
pub fn current() -> Option<Rc<IconTheme>> {
    CURRENT.with_borrow(Clone::clone)
}

/// 换用图标主题 `theme`；`None` 改回 Winc 自带的图标。
pub fn set_current(theme: Option<IconTheme>) {
    CURRENT.set(theme.map(Rc::new));
}

/// 按配置的 `iconTheme`（`id`）换用 `dir`（图标主题目录）中安装的主题；`id` 为 `None` 时用
/// Winc 自带的图标。已在使用同一个主题时什么都不做。
///
/// # Errors
///
/// 找不到这个主题或读不出主题文件时改用自带的图标，返回原因。
pub fn apply(dir: Option<&Path>, id: Option<&str>) -> Result<(), String> {
    let Some(id) = id else {
        set_current(None);
        return Ok(());
    };
    if current().is_some_and(|theme| theme.id == id) {
        return Ok(());
    }
    reload(dir, id)
}

/// 重新读入 `dir` 中 id 为 `id` 的主题并换用它（主题刚安装或更新过时调用）。
///
/// # Errors
///
/// 同 [`apply`]。
pub fn reload(dir: Option<&Path>, id: &str) -> Result<(), String> {
    let found = dir.and_then(|dir| store::installed(dir).into_iter().find(|t| t.id == id));
    let loaded = match found {
        Some(theme) => IconTheme::load(id, &theme.path, &theme.root),
        None => Err(winc_i18n::t!("icon-theme-not-installed", id = id)),
    };
    let (theme, result) = match loaded {
        Ok(theme) => (Some(theme), Ok(())),
        Err(error) => (None, Err(error)),
    };
    set_current(theme);
    result
}

/// 用主题 `theme` 的图标 `icon` 画一个 [`ICON_SIZE`] 见方的图标，中心在 `(cx, cy)`；图标画不
/// 出来时什么都不画，返回 `false`。
pub fn draw(
    frame: &mut Frame<'_>,
    theme: &IconTheme,
    icon: u32,
    (cx, cy): (f32, f32),
    dark: bool,
    clip: Rect,
) -> bool {
    let scale = frame.scale();
    let px = (ICON_SIZE * scale).round().max(1.0) as u32;
    let Some(pixels) = theme.pixels(icon, px, dark) else {
        return false;
    };
    // 左上角落在物理像素上，图标不因半个像素的偏移变模糊。
    let half = px as f32 / 2.0;
    let x = ((cx * scale) - half).round() / scale;
    let y = ((cy * scale) - half).round() / scale;
    frame.pixels((x, y), pixels.width, pixels.height, &pixels.rgba, clip);
    true
}

/// 正在使用的主题给文件 `name` 画图标，中心在 `center`；没有主题、主题没有给出或画不出来时
/// 返回 `false`，由调用方画自带的图标。
pub fn draw_file(
    frame: &mut Frame<'_>,
    name: &str,
    center: (f32, f32),
    dark: bool,
    clip: Rect,
) -> bool {
    let Some(theme) = current() else {
        return false;
    };
    theme
        .file_icon(name, dark)
        .is_some_and(|icon| draw(frame, &theme, icon, center, dark, clip))
}

/// 正在使用的主题给目录 `name` 画图标（`open` 为展开的样子），中心在 `center`；其余同
/// [`draw_file`]。
pub fn draw_folder(
    frame: &mut Frame<'_>,
    name: &str,
    open: bool,
    center: (f32, f32),
    dark: bool,
    clip: Rect,
) -> bool {
    let Some(theme) = current() else {
        return false;
    };
    theme
        .folder_icon(name, open, dark)
        .is_some_and(|icon| draw(frame, &theme, icon, center, dark, clip))
}
