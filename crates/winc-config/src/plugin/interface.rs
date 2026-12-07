//! 解析插件提供的菜单项和按钮。

use std::path::PathBuf;

use super::keys::{BUTTON_LOCATIONS, MENU_LOCATIONS};
use super::variables::has_input_reference;
use super::{Json, KeybindingTarget, When, relative_path, text_field};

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
    /// 项目菜单。
    Project,
}

impl MenuLocation {
    /// 插件菜单位置的数量。
    pub const COUNT: usize = Self::Project as usize + 1;

    fn parse(text: &str) -> Option<Self> {
        if !MENU_LOCATIONS.contains(&text) {
            return None;
        }
        Some(match text {
            "file" => Self::File,
            "folder" => Self::Folder,
            "tab" => Self::Tab,
            "editor" => Self::Editor,
            "selection" => Self::Selection,
            "project" => Self::Project,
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
    /// 标签栏下方的插件工具栏。
    Toolbar,
}

impl ButtonLocation {
    /// 插件按钮栏的数量。
    pub const COUNT: usize = Self::Toolbar as usize + 1;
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
            location: match item
                .get("where")?
                .as_str()
                .filter(|name| BUTTON_LOCATIONS.contains(name))?
            {
                "tabBar" => ButtonLocation::TabBar,
                "statusBar" => ButtonLocation::StatusBar,
                "toolbar" => ButtonLocation::Toolbar,
                _ => return None,
            },
            title,
            icon: match item.get("icon") {
                Some(value) => {
                    let path = relative_path(value.as_str()?)?;
                    if !path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
                    {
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
