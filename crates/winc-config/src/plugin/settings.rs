//! 插件声明的设置及其默认值。

use std::collections::BTreeMap;

use crate::Json;

use super::constraints::{Constraints, Violation, check_global_path};
use super::inputs::parse_extensions;
use super::keys::SETTING_TYPES;
use super::text_field;

pub(crate) fn valid_key(key: &str) -> bool {
    key.as_bytes().split_first().is_some_and(|(first, rest)| {
        first.is_ascii_alphabetic()
            && rest
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(byte))
    })
}

/// 设置所用的控件和值类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingType {
    /// 字符串。
    String,
    /// 开关。
    Boolean,
    /// 有限数值。
    Number,
    /// 从固定选项中选择字符串。
    Choice,
    /// 文件路径，绝对路径或以 `~/` 开头。
    File,
    /// 文件夹路径，绝对路径或以 `~/` 开头。
    Folder,
    /// 只保存在系统凭据存储中的机密文本。
    Secret,
}

/// 一个插件声明的设置。
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    /// 插件内的设置标识。
    pub key: String,
    /// 设置标题。
    pub title: String,
    /// 设置说明。
    pub description: String,
    /// 设置类型。
    pub kind: SettingType,
    /// 初始值。
    pub default: Json,
    /// 可选的字符串，按清单中的顺序排列。
    pub options: Vec<String>,
    /// 与 `options` 对应的可选显示标签，未提供时为空。
    pub option_labels: Vec<String>,
    /// 文本、路径与机密字段的占位提示。
    pub placeholder: String,
    /// 数值与文本的取值约束。
    pub constraints: Constraints,
    /// 文本设置是否使用多行输入框。
    pub multiline: bool,
    /// 文件设置允许的扩展名，均为不含点号的小写字符串。
    pub extensions: Vec<String>,
}

impl Setting {
    pub(super) fn parse(item: &Json) -> Option<Self> {
        let key = text_field(item, "key").filter(|key| valid_key(key))?;
        let title = text_field(item, "title")?;
        let description = match item.get("description") {
            Some(value) => crate::run::text(value)?,
            None => String::new(),
        };
        let kind = match item
            .get("type")?
            .as_str()
            .filter(|name| SETTING_TYPES.contains(name))?
        {
            "string" => SettingType::String,
            "boolean" => SettingType::Boolean,
            "number" => SettingType::Number,
            "choice" => SettingType::Choice,
            "file" => SettingType::File,
            "folder" => SettingType::Folder,
            "secret" => SettingType::Secret,
            _ => return None,
        };
        let textual = matches!(kind, SettingType::String | SettingType::Secret);
        let constraints = Constraints::parse(item, kind == SettingType::Number, textual)?;
        let placeholder = match item.get("placeholder") {
            Some(_) if !textual && !matches!(kind, SettingType::File | SettingType::Folder) => {
                return None;
            }
            Some(value) => crate::run::text(value)?,
            None => String::new(),
        };
        let multiline = match item.get("multiline") {
            Some(_) if kind != SettingType::String => return None,
            Some(value) => value.as_bool()?,
            None => false,
        };
        let extensions = match item.get("extensions") {
            Some(_) if kind != SettingType::File => return None,
            Some(value) => parse_extensions(value)?,
            None => Vec::new(),
        };
        let default = match (kind, item.get("default")) {
            (SettingType::Secret, None) => Json::String(String::new()),
            (SettingType::Secret, Some(_)) | (_, None) => return None,
            (_, Some(value)) => value.clone(),
        };
        let (options, option_labels) = if kind == SettingType::Choice {
            let values = item.get("options")?.as_array()?;
            if values.is_empty() {
                return None;
            }
            let mut options = Vec::with_capacity(values.len());
            for value in values {
                let value = crate::run::text(value)?;
                if options.contains(&value) {
                    return None;
                }
                options.push(value);
            }
            let option_labels = parse_option_labels(item, options.len())?;
            (options, option_labels)
        } else if item.get("options").is_some() || item.get("optionLabels").is_some() {
            return None;
        } else {
            (Vec::new(), Vec::new())
        };
        let setting = Self {
            key,
            title,
            description,
            kind,
            default,
            options,
            option_labels,
            placeholder,
            constraints,
            multiline,
            extensions,
        };
        (setting.is_secret() || setting.accepts(&setting.default)).then_some(setting)
    }

    /// 值的类型是否与设置声明一致。
    pub fn accepts_type(&self, value: &Json) -> bool {
        match self.kind {
            SettingType::Boolean => value.as_bool().is_some(),
            SettingType::Number => value.as_number().is_some_and(f64::is_finite),
            _ => value.as_str().is_some_and(|s| !s.contains('\0')),
        }
    }

    /// 返回类型相符的值不满足的约束。
    pub fn violation(&self, value: &Json) -> Option<Violation> {
        match self.kind {
            SettingType::Number => self.constraints.check_number(value.as_number()?),
            SettingType::String | SettingType::Secret => {
                self.constraints.check_text(value.as_str()?)
            }
            SettingType::File | SettingType::Folder => check_global_path(value.as_str()?),
            SettingType::Boolean | SettingType::Choice => None,
        }
    }

    /// 值是否符合设置声明。
    pub fn accepts(&self, value: &Json) -> bool {
        if !self.accepts_type(value) {
            return false;
        }
        match self.kind {
            SettingType::Choice => value
                .as_str()
                .is_some_and(|value| self.options.iter().any(|option| option == value)),
            SettingType::File => {
                self.violation(value).is_none()
                    && value
                        .as_str()
                        .is_some_and(|path| path.is_empty() || self.matches_extension(path))
            }
            _ => self.violation(value).is_none(),
        }
    }

    /// 返回是否为机密设置。
    pub fn is_secret(&self) -> bool {
        self.kind == SettingType::Secret
    }

    /// 返回设置值是否为路径。
    pub fn is_path(&self) -> bool {
        matches!(self.kind, SettingType::File | SettingType::Folder)
    }

    /// 返回已保存但不满足声明的值。机密设置不读取配置中的值。
    pub fn rejected<'a>(&self, settings: Option<&'a BTreeMap<String, Json>>) -> Option<&'a Json> {
        if self.is_secret() {
            return None;
        }
        settings
            .and_then(|values| values.get(&self.key))
            .filter(|value| !self.accepts(value))
    }

    /// 返回有效的用户值，缺少或无效时采用默认值。机密设置总是返回空文字。
    pub fn value<'a>(&'a self, settings: Option<&'a BTreeMap<String, Json>>) -> &'a Json {
        if self.is_secret() {
            return &self.default;
        }
        settings
            .and_then(|values| values.get(&self.key))
            .filter(|value| self.accepts(value))
            .unwrap_or(&self.default)
    }

    /// 读取输入框中的文本，返回符合声明的值。
    ///
    /// # Errors
    ///
    /// 文本不满足约束时返回该约束，类型不符或扩展名不符时返回 `None`。
    pub fn parse_input(&self, text: &str) -> Result<Json, Option<Violation>> {
        let value = match self.kind {
            SettingType::Number => Json::Number(text.trim().parse().map_err(|_| None)?),
            SettingType::File | SettingType::Folder => Json::String(text.trim().to_owned()),
            SettingType::String | SettingType::Secret => Json::String(text.to_owned()),
            SettingType::Boolean | SettingType::Choice => return Err(None),
        };
        if let Some(violation) = self.violation(&value) {
            return Err(Some(violation));
        }
        self.accepts(&value).then_some(value).ok_or(None)
    }

    /// 读取输入框中的文本。
    pub fn from_input(&self, text: &str) -> Option<Json> {
        self.parse_input(text).ok()
    }

    /// 检查文件路径是否满足扩展名限制，未声明扩展名时始终通过。
    pub fn matches_extension(&self, path: &str) -> bool {
        super::inputs::matches_extension(&self.extensions, path)
    }

    /// 返回第 `index` 个选项显示的标签，未提供 `optionLabels` 时返回选项值。
    pub fn option_label(&self, index: usize) -> Option<&str> {
        self.option_labels
            .get(index)
            .or_else(|| self.options.get(index))
            .map(String::as_str)
    }

    /// 返回选项值 `value` 对应的显示标签，未提供 `optionLabels` 或未匹配时返回 `value`。
    pub fn label_for<'a>(&'a self, value: &'a str) -> &'a str {
        self.options
            .iter()
            .position(|option| option == value)
            .and_then(|index| self.option_labels.get(index))
            .map_or(value, String::as_str)
    }
}

pub(super) fn parse_option_labels(item: &Json, len: usize) -> Option<Vec<String>> {
    let Some(value) = item.get("optionLabels") else {
        return Some(Vec::new());
    };
    let values = value.as_array()?;
    if values.len() != len {
        return None;
    }
    values.iter().map(crate::run::text).collect()
}

/// 把以 `~/` 开头的路径设置展开到 `home` 之下，其他文字保持不变。
pub fn expand_home(text: &str, home: &str) -> String {
    match text.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", home.trim_end_matches(['/', '\\'])),
        None => text.to_owned(),
    }
}

/// 返回传给程序的设置文字。
pub fn setting_text(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        Json::Number(number) => number.to_string(),
        other => other.compact(),
    }
}
