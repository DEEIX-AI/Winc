//! 解析插件提供的菜单项和按钮。

use std::path::PathBuf;

use super::variables::has_input_reference;
use super::{Json, KeybindingTarget, relative_path, strings, text_field, valid_id};

/// 插件菜单项的位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuLocation {
    /// 文件树中的文件。
    File,
    /// 文件树中的目录或项目根目录。
    Folder,
    /// 文档标签。
    Tab,
    /// 编辑区。
    Editor,
    /// 有非空选区的编辑区。
    Selection,
}

impl MenuLocation {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "file" => Self::File,
            "folder" => Self::Folder,
            "tab" => Self::Tab,
            "editor" => Self::Editor,
            "selection" => Self::Selection,
            _ => return None,
        })
    }
}

/// 插件按钮的位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonLocation {
    /// 标签栏右端。
    TabBar,
    /// 状态栏。
    StatusBar,
}

/// 插件菜单项及其显示条件。
#[derive(Debug, Clone)]
pub struct Menu {
    /// 执行目标。
    pub target: KeybindingTarget,
    /// 菜单位置。
    pub locations: Vec<MenuLocation>,
    /// 覆盖目标标题的文字。
    pub title: Option<String>,
    /// 显示条件。
    pub when: When,
}

/// 插件按钮及其显示条件。
#[derive(Debug, Clone)]
pub struct Button {
    /// 执行目标。
    pub target: KeybindingTarget,
    /// 按钮位置。
    pub location: ButtonLocation,
    /// 按钮文字和悬停提示。
    pub title: String,
    /// 相对于插件目录的 SVG 路径。
    pub icon: Option<PathBuf>,
    /// 显示条件。
    pub when: When,
}

/// 插件界面条目的显示条件及保存时运行命令的条件。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct When {
    /// 目标语言标识。
    pub languages: Option<Vec<String>>,
    /// 目标文件扩展名。
    pub extensions: Option<Vec<String>>,
    /// 目标文件名。
    pub file_names: Option<Vec<String>>,
    /// 项目根目录下的文件或目录名。
    pub project_files: Option<Vec<String>>,
}

impl When {
    fn parse(item: &Json) -> Option<Self> {
        item.get("when")
            .map_or_else(|| Some(Self::default()), Self::parse_object)
    }

    pub(super) fn parse_object(when: &Json) -> Option<Self> {
        let name = |name: &str| !name.contains('/') && relative_path(name).is_some();
        let list = |field, valid: &dyn Fn(&str) -> bool| {
            let values = strings(when, field)?;
            values
                .iter()
                .all(|value| valid(value))
                .then(|| when.get(field).map(|_| values))
        };
        if when.as_object()?.keys().any(|field| {
            !["languages", "extensions", "fileNames", "projectFiles"].contains(&field.as_str())
        }) {
            return None;
        }
        Some(Self {
            languages: list("languages", &valid_id)?,
            extensions: list("extensions", &|ext| !ext.contains('.') && name(ext))?,
            file_names: list("fileNames", &name)?,
            project_files: list("projectFiles", &name)?,
        })
    }
}

impl Menu {
    pub(super) fn parse(item: &Json) -> Option<Self> {
        let target = KeybindingTarget::parse_command(item)?;
        let mut locations = Vec::new();
        for value in item.get("where")?.as_array()? {
            let location = MenuLocation::parse(value.as_str()?)?;
            if locations.contains(&location)
                || (matches!(target, KeybindingTarget::NamedSnippet(_))
                    && !matches!(location, MenuLocation::Editor | MenuLocation::Selection))
            {
                return None;
            }
            locations.push(location);
        }
        if locations.is_empty() {
            return None;
        }
        let title = match item.get("title") {
            Some(_) => {
                let title = text_field(item, "title")?;
                if has_input_reference(&title) {
                    return None;
                }
                Some(title)
            }
            None => None,
        };
        Some(Self {
            target,
            locations,
            title,
            when: When::parse(item)?,
        })
    }
}

impl Button {
    pub(super) fn parse(item: &Json) -> Option<Self> {
        let title = text_field(item, "title")?;
        if has_input_reference(&title) {
            return None;
        }
        Some(Self {
            target: KeybindingTarget::parse_command(item)?,
            location: match item.get("where")?.as_str()? {
                "tabBar" => ButtonLocation::TabBar,
                "statusBar" => ButtonLocation::StatusBar,
                _ => return None,
            },
            title,
            icon: match item.get("icon") {
                Some(value) => {
                    let path = relative_path(value.as_str()?)?;
                    if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
                        return None;
                    }
                    Some(path.to_path_buf())
                }
                None => None,
            },
            when: When::parse(item)?,
        })
    }
}
