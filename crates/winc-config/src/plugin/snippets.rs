//! 解析插件声明的代码片段来源和快捷键。

use std::path::PathBuf;

use super::keys::SNIPPET_ANY_LANGUAGE;
use super::variables::has_input_reference;
use super::{Json, When, relative_path, text_field, valid_id};

/// 插件中的一份片段文件及其适用语言。
#[derive(Debug, Clone)]
pub struct SnippetFile {
    /// 语言标识或表示所有语言的星号。
    pub language: String,
    /// 相对于插件目录的文件路径。
    pub path: PathBuf,
}

impl SnippetFile {
    pub(super) fn parse(item: &Json) -> Option<Self> {
        Some(Self {
            language: text_field(item, "language")
                .filter(|id| SNIPPET_ANY_LANGUAGE.contains(&id.as_str()) || valid_id(id))?,
            path: relative_path(item.get("path")?.as_str()?)?.to_path_buf(),
        })
    }
}

/// 插件声明的快捷键。
#[derive(Debug, Clone)]
pub struct Keybinding {
    /// 按键或组合键。
    pub key: String,
    /// 适用语言，未指定时适用于所有语言。
    pub languages: Option<Vec<String>>,
    /// 按键执行的操作。
    pub target: KeybindingTarget,
    /// 快捷键适用的本机系统。
    pub platforms: super::Platforms,
    /// 按当前文档和当前项目判断的生效条件，与 `languages` 须同时成立。
    pub when: When,
}

/// 插件快捷键执行的操作。
#[derive(Debug, Clone)]
pub enum KeybindingTarget {
    /// 编辑器命令或插件命令标识。
    Command(String),
    /// 带 `snippet:` 前缀的完整片段标识。
    NamedSnippet(String),
    /// 直接声明的片段正文。
    InlineSnippet(String),
    /// 带 `dialog:` 前缀的完整对话框标识。
    Dialog(String),
}

impl KeybindingTarget {
    /// 返回目标的标识文字。
    pub fn id(&self) -> &str {
        match self {
            Self::Command(id)
            | Self::NamedSnippet(id)
            | Self::InlineSnippet(id)
            | Self::Dialog(id) => id,
        }
    }

    pub(super) fn parse_command(item: &Json) -> Option<Self> {
        let command = text_field(item, "command")?;
        if has_input_reference(&command) {
            return None;
        }
        if let Some(id) = command.strip_prefix("snippet:") {
            if !id
                .match_indices('.')
                .any(|(at, _)| valid_id(&id[..at]) && at + 1 < id.len())
            {
                return None;
            }
            Some(Self::NamedSnippet(command))
        } else if let Some(id) = command.strip_prefix("dialog:") {
            if !id
                .match_indices('.')
                .any(|(at, _)| valid_id(&id[..at]) && valid_id(&id[at + 1..]))
            {
                return None;
            }
            Some(Self::Dialog(command))
        } else {
            Some(Self::Command(command))
        }
    }
}

impl Keybinding {
    pub(super) fn parse(item: &Json, default: super::Platforms) -> Option<Self> {
        let target = match (item.get("command"), item.get("snippet")) {
            (Some(_), None) => KeybindingTarget::parse_command(item)?,
            (None, Some(body)) => {
                let text = string_list(body)?.join("\n");
                if text.is_empty() || has_input_reference(&text) {
                    return None;
                }
                KeybindingTarget::InlineSnippet(text)
            }
            _ => return None,
        };
        let languages = if let Some(value) = item.get("language") {
            let languages = string_list(value)?;
            if languages.is_empty() || !languages.iter().all(|id| valid_id(id)) {
                return None;
            }
            Some(languages)
        } else {
            None
        };
        let key = text_field(item, "key")?;
        if has_input_reference(&key) {
            return None;
        }
        Some(Self {
            key,
            languages,
            target,
            platforms: super::Platforms::read(item, default)?,
            when: When::parse(item)?,
        })
    }
}

/// 片段文件中的一项。
#[derive(Debug, PartialEq, Eq)]
pub struct SnippetSpec {
    /// 片段名称。
    pub name: String,
    /// 用于补全的前缀。
    pub prefixes: Vec<String>,
    /// 片段正文。
    pub body: String,
    /// 片段说明。
    pub description: String,
    /// 在文件语言范围内进一步限定的语言标识。
    pub scope: Vec<String>,
}

impl SnippetSpec {
    fn parse(name: String, item: &Json) -> Option<Self> {
        let prefixes = string_list(item.get("prefix")?)?;
        if prefixes.is_empty() || prefixes.iter().any(|prefix| prefix.trim().is_empty()) {
            return None;
        }
        let body = string_list(item.get("body")?)?.join("\n");
        if body.is_empty() {
            return None;
        }
        let description = match item.get("description") {
            Some(value) => string_list(value)?.join("\n"),
            None => String::new(),
        };
        let scope = match item.get("scope") {
            Some(value) => value
                .as_str()?
                .split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect(),
            None => Vec::new(),
        };
        Some(Self {
            name,
            prefixes,
            body,
            description,
            scope,
        })
    }
}

fn string_list(value: &Json) -> Option<Vec<String>> {
    match value {
        Json::String(text) => Some(vec![text.clone()]),
        value => value
            .as_array()?
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect(),
    }
}

/// 解析 JSONC 片段文件，逐项返回合法片段或无效条目的名称。
///
/// # Errors
///
/// 文件不是合法的 JSONC 对象时返回行号。
pub fn parse_snippets(text: &str) -> Result<Vec<Result<SnippetSpec, String>>, usize> {
    let (json, _) = Json::parse_jsonc_with_line(text)?;
    let Json::Object(items) = json else {
        return Err(1);
    };
    Ok(items
        .into_iter()
        .map(|(name, item)| SnippetSpec::parse(name.clone(), &item).ok_or(name))
        .collect())
}
