//! 插件声明的设置及其默认值。

use std::collections::BTreeMap;

use crate::Json;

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
}

impl Setting {
    pub(super) fn parse(item: &Json) -> Option<Self> {
        let key = text_field(item, "key").filter(|key| valid_key(key))?;
        let title = text_field(item, "title")?;
        let description = match item.get("description") {
            Some(value) => crate::run::text(value)?,
            None => String::new(),
        };
        let kind = match item.get("type")?.as_str()? {
            "string" => SettingType::String,
            "boolean" => SettingType::Boolean,
            "number" => SettingType::Number,
            "choice" => SettingType::Choice,
            _ => return None,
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
            default: item.get("default")?.clone(),
            options,
            option_labels,
        };
        setting.accepts(&setting.default).then_some(setting)
    }

    /// 值是否符合设置声明。
    pub fn accepts(&self, value: &Json) -> bool {
        match self.kind {
            SettingType::String => value.as_str().is_some_and(|s| !s.contains('\0')),
            SettingType::Boolean => value.as_bool().is_some(),
            SettingType::Number => value.as_number().is_some_and(f64::is_finite),
            SettingType::Choice => value
                .as_str()
                .is_some_and(|value| self.options.iter().any(|option| option == value)),
        }
    }

    /// 返回有效的用户值，缺少或无效时采用默认值。
    pub fn value<'a>(&'a self, settings: Option<&'a BTreeMap<String, Json>>) -> &'a Json {
        settings
            .and_then(|values| values.get(&self.key))
            .filter(|value| self.accepts(value))
            .unwrap_or(&self.default)
    }

    /// 读取输入框中的文本。
    pub fn from_input(&self, text: &str) -> Option<Json> {
        let value = match self.kind {
            SettingType::String => Json::String(text.to_owned()),
            SettingType::Number => Json::Number(text.trim().parse().ok()?),
            _ => return None,
        };
        self.accepts(&value).then_some(value)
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

/// 返回传给程序的设置文字。
pub fn setting_text(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        Json::Number(number) => number.to_string(),
        other => other.compact(),
    }
}
