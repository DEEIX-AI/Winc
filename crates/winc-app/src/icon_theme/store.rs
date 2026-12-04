//! 安装好的图标主题：列出、安装、删除。
//!
//! 每个扩展装在图标主题目录下以扩展 id（`发布者.名字`）命名的子目录中，只放清单
//! （`package.json`、`package.nls.json`）、各图标主题文件和它们引用的图标、字体；扩展的其余
//! 部分（脚本、说明、截图）不要。安装先写进同一目录下的临时目录，写完再换上，安装到一半失败
//! 不会留下半个扩展。

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use winc_config::Json;
use winc_i18n::t;
use winc_preview::archive::Zip;

use super::parse::resolve;

/// 清单、主题文件这类 JSON 文件的大小上限（字节）。
const JSON_LIMIT: usize = 16 << 20;

/// 一个扩展安装的文件数上限。Material Icon Theme 约 1300 个图标。
const MAX_FILES: usize = 20_000;

/// 一个扩展安装的文件总大小上限（字节）。
const MAX_BYTES: usize = 256 << 20;

/// 安装好的一个图标主题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// 主题的 id（配置中的 `iconTheme`）。
    pub id: String,
    /// 显示的名字。
    pub label: String,
    /// 扩展的 id（`发布者.名字`），也是它在图标主题目录中的子目录名。
    pub extension: String,
    /// 主题文件。
    pub path: PathBuf,
    /// 扩展的目录。
    pub root: PathBuf,
}

/// 安装时读取扩展里的文件：`.vsix` 包或者已解开的扩展目录。
pub trait Files {
    /// 读扩展中相对扩展根目录的文件 `path`（用 `/` 分隔）；没有这个文件时返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 文件存在但读不出时返回原因。
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String>;
}

/// `.vsix` 包：扩展的文件在包中的 `extension/` 下。
pub struct Vsix<'a>(Zip<'a>);

impl<'a> Vsix<'a> {
    /// 打开 `.vsix` 包的内容 `bytes`。
    ///
    /// # Errors
    ///
    /// 不是能读的 zip 包时返回原因。
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        Zip::open(bytes).map(Vsix)
    }
}

impl Files for Vsix<'_> {
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        self.0.read(&format!("extension/{path}")).transpose()
    }
}

/// 已解开的扩展目录（如 VS Code 安装的扩展）。
pub struct Folder(pub PathBuf);

impl Files for Folder {
    #[allow(clippy::disallowed_methods, reason = "读取本机 VS Code 安装的扩展")]
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let file = self.0.join(path);
        match std::fs::read(&file) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("{}: {error}", file.display())),
        }
    }
}

/// 可以从别处导入的一个图标主题（如 VS Code 已安装的扩展中的）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Available {
    /// 主题的 id。
    pub id: String,
    /// 显示的名字。
    pub label: String,
    /// 扩展的 id。
    pub extension: String,
    /// 扩展的目录。
    pub folder: PathBuf,
}

/// 扩展清单中的显示文字 `text`：`%键%` 写法按 `package.nls.json` 的内容 `nls` 换成文字。
fn localized(text: &str, nls: Option<&Json>) -> String {
    text.strip_prefix('%')
        .and_then(|key| key.strip_suffix('%'))
        .and_then(|key| nls?.get(key)?.as_str())
        .unwrap_or(text)
        .to_owned()
}

/// 清单 `manifest` 声明的图标主题：（id、显示的名字、主题文件相对扩展目录的路径）。
fn declared(manifest: &Json, nls: Option<&Json>) -> Vec<(String, String, String)> {
    let Some(themes) = manifest
        .get("contributes")
        .and_then(|c| c.get("iconThemes"))
        .and_then(Json::as_array)
    else {
        return Vec::new();
    };
    themes
        .iter()
        .filter_map(|theme| {
            let id = theme.get("id").and_then(Json::as_str)?;
            let path = resolve("", theme.get("path").and_then(Json::as_str)?)?;
            let label = theme.get("label").and_then(Json::as_str).unwrap_or(id);
            Some((id.to_owned(), localized(label, nls), path))
        })
        .collect()
}

/// 解析 JSON 文件的内容 `bytes`；`name` 用于错误说明。
fn parse_json(name: &str, bytes: &[u8]) -> Result<Json, String> {
    if bytes.len() > JSON_LIMIT {
        return Err(format!("{name}: {}", t!("icon-theme-too-large")));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| format!("{name}: {}", t!("icon-theme-invalid-file")))?;
    Json::parse_jsonc(text.trim_start_matches('\u{feff}'))
        .map(|(json, _)| json)
        .ok_or_else(|| format!("{name}: {}", t!("icon-theme-invalid-file")))
}

/// 读本机的 JSON 文件；读不出或格式不对时返回 `None`。
#[allow(clippy::disallowed_methods, reason = "图标主题安装在本机配置目录")]
fn read_json(path: &Path) -> Option<Json> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > JSON_LIMIT as u64 {
        return None;
    }
    parse_json("", &std::fs::read(path).ok()?).ok()
}

/// 列出图标主题目录 `dir` 中安装的主题，按名字排序。目录不存在时为空。
#[allow(clippy::disallowed_methods, reason = "图标主题安装在本机配置目录")]
pub fn installed(dir: &Path) -> Vec<Installed> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut themes = Vec::new();
    for entry in entries.flatten() {
        let root = entry.path();
        let Some(extension) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        // 安装到一半的临时目录以点开头。
        if extension.starts_with('.') {
            continue;
        }
        let Some(manifest) = read_json(&root.join("package.json")) else {
            continue;
        };
        let nls = read_json(&root.join("package.nls.json"));
        for (id, label, path) in declared(&manifest, nls.as_ref()) {
            themes.push(Installed {
                id,
                label,
                extension: extension.clone(),
                path: root.join(path),
                root: root.clone(),
            });
        }
    }
    themes.sort_by(|a, b| (a.label.to_lowercase(), &a.id).cmp(&(b.label.to_lowercase(), &b.id)));
    themes
}

/// 列出 VS Code 扩展目录 `root` 中带图标主题的扩展里的主题，以及读取中的错误。
pub fn vscode(root: &Path) -> (Vec<Available>, Vec<String>) {
    let (extensions, errors) = crate::theme::vscode::extensions(root);
    let mut themes = Vec::new();
    for extension in extensions {
        let nls = read_json(&extension.folder.join("package.nls.json"));
        for (id, label, _) in declared(&extension.manifest, nls.as_ref()) {
            themes.push(Available {
                id,
                label,
                extension: extension.id.clone(),
                folder: extension.folder.clone(),
            });
        }
    }
    themes.sort_by(|a, b| (&a.extension, &a.label).cmp(&(&b.extension, &b.label)));
    (themes, errors)
}

/// 清单中的扩展 id（`发布者.名字`）；用作目录名，只留字母、数字和 `-`、`_`。
fn extension_id(manifest: &Json) -> Option<String> {
    let part = |key: &str| {
        let text = manifest.get(key)?.as_str()?;
        let clean: String = text
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        (!clean.is_empty()).then_some(clean)
    };
    Some(format!("{}.{}", part("publisher")?, part("name")?))
}

/// 从 `files` 安装扩展中的图标主题到图标主题目录 `dir`，返回装好的主题。已经装过同一个扩展
/// 时替换旧的。
///
/// # Errors
///
/// 不是 VS Code 扩展、扩展中没有图标主题、主题文件读不出，或者写不进目录时返回原因。
pub fn install(files: &dyn Files, dir: &Path) -> Result<Vec<Installed>, String> {
    let manifest_bytes = files
        .read("package.json")?
        .ok_or_else(|| t!("icon-theme-not-extension").to_owned())?;
    let manifest = parse_json("package.json", &manifest_bytes)?;
    let extension = extension_id(&manifest).ok_or_else(|| t!("icon-theme-not-extension"))?;
    let nls_bytes = files.read("package.nls.json")?;
    let nls = nls_bytes
        .as_deref()
        .and_then(|bytes| parse_json("package.nls.json", bytes).ok());
    let themes = declared(&manifest, nls.as_ref());
    if themes.is_empty() {
        return Err(t!("icon-theme-none-in-extension").to_owned());
    }

    // 要装的文件：清单、主题文件，以及主题引用的图标和字体。
    let mut contents = BTreeMap::new();
    contents.insert("package.json".to_owned(), manifest_bytes);
    if let Some(bytes) = nls_bytes {
        contents.insert("package.nls.json".to_owned(), bytes);
    }
    let mut wanted = BTreeSet::new();
    for (_, _, path) in &themes {
        let bytes = files
            .read(path)?
            .ok_or_else(|| format!("{path}: {}", t!("icon-theme-missing-file")))?;
        let theme = parse_json(path, &bytes)?;
        let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        wanted.extend(referenced(&theme, dir));
        contents.insert(path.clone(), bytes);
    }
    let mut total: usize = contents.values().map(Vec::len).sum();
    for path in wanted {
        if contents.contains_key(&path) {
            continue;
        }
        if contents.len() >= MAX_FILES {
            return Err(t!("icon-theme-too-large").to_owned());
        }
        // 主题引用了扩展中没有的文件时跳过这一个图标，界面上用 Winc 自带的图标。
        let Some(bytes) = files.read(&path)? else {
            continue;
        };
        total += bytes.len();
        if total > MAX_BYTES {
            return Err(t!("icon-theme-too-large").to_owned());
        }
        contents.insert(path, bytes);
    }

    write(dir, &extension, &contents).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(installed(dir)
        .into_iter()
        .filter(|theme| theme.extension == extension)
        .collect())
}

/// 主题文件 `theme`（在扩展中的目录 `dir` 下）引用的文件：图标和字体，相对扩展目录。
fn referenced(theme: &Json, dir: &str) -> Vec<String> {
    let icons = theme
        .get("iconDefinitions")
        .and_then(Json::as_object)
        .into_iter()
        .flat_map(|definitions| definitions.values())
        .filter_map(|definition| definition.get("iconPath")?.as_str());
    let fonts = theme
        .get("fonts")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|font| font.get("src")?.as_array())
        .flatten()
        .filter_map(|src| src.get("path")?.as_str());
    icons
        .chain(fonts)
        .filter_map(|path| resolve(dir, path))
        .collect()
}

/// 把 `contents`（相对扩展目录的路径 → 内容）写成 `dir` 下名为 `extension` 的扩展目录：先写进
/// 临时目录，再换掉旧的。
#[allow(clippy::disallowed_methods, reason = "图标主题安装在本机配置目录")]
fn write(dir: &Path, extension: &str, contents: &BTreeMap<String, Vec<u8>>) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp = dir.join(format!(".{extension}.{}.{stamp}", std::process::id()));
    let result = (|| {
        for (path, bytes) in contents {
            let file = temp.join(path);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&file, bytes)?;
        }
        let target = dir.join(extension);
        let old = dir.join(format!(".{extension}.{}.{stamp}.old", std::process::id()));
        let replaced = match std::fs::rename(&target, &old) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
        if let Err(error) = std::fs::rename(&temp, &target) {
            if replaced {
                let _ = std::fs::rename(&old, &target);
            }
            return Err(error);
        }
        if replaced {
            let _ = std::fs::remove_dir_all(&old);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    result
}

/// 删除图标主题目录 `dir` 中的扩展 `extension`（连同其中的全部主题）。
///
/// # Errors
///
/// 删除失败时返回原因。
#[allow(clippy::disallowed_methods, reason = "图标主题安装在本机配置目录")]
pub fn remove(dir: &Path, extension: &str) -> io::Result<()> {
    if extension.is_empty() || extension.starts_with('.') || extension.contains(['/', '\\']) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    std::fs::remove_dir_all(dir.join(extension))
}
