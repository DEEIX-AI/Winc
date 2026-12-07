//! 插件声明的模态对话框及其字段与底部按钮的解析。

use std::collections::BTreeSet;

use winc_i18n::t;

use crate::Json;

use super::inputs::Input;
use super::keys::{
    DIALOG_BUTTON_ROW_FIELDS, DIALOG_FIELDS, DIALOG_FOOTER_ACTIONS, DIALOG_FOOTER_BUTTON_FIELDS,
    DIALOG_FOOTER_FIELDS, DIALOG_KEY_ROW_FIELDS,
};
use super::platforms::Platforms;
use super::settings::Setting;
use super::variables::has_input_reference;
use super::{When, text_field, valid_local_id};

/// 单个插件最多声明的对话框数。
pub const MAX_DIALOGS: usize = 16;

/// 单个对话框中最多声明的字段行数。
pub const MAX_DIALOG_FIELDS: usize = 32;

/// 单个对话框底部右侧最多声明的按钮数。
pub const MAX_DIALOG_FOOTER_RIGHT: usize = 6;

/// 对话框内容区中的命令按钮行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogButtonRow {
    /// 左侧显示的标题。
    pub title: String,
    /// 可选的说明文字。
    pub description: String,
    /// 右侧按钮文字。
    pub label: String,
    /// 点击后执行的命令标识。
    pub command: String,
    /// 显示这一行的条件。
    pub when: When,
}

/// 对话框内容区的一行声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogField {
    /// 引用本插件声明的全局设置项及显示条件。
    Setting(String, When),
    /// 引用本插件声明的运行时输入项及显示条件。
    Input(String, When),
    /// 执行命令的按钮行。
    Button(DialogButtonRow),
}

impl DialogField {
    /// 返回这一行的显示条件。
    #[must_use]
    pub fn when(&self) -> &When {
        match self {
            Self::Setting(_, when) | Self::Input(_, when) => when,
            Self::Button(row) => &row.when,
        }
    }
}

/// 对话框底部的自定义按钮。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogFooterButton {
    /// 内置应用按钮，未指定标题时使用默认文案。
    Apply {
        /// 可选的自定义按钮标题。
        title: Option<String>,
    },
    /// 应用当前值、关闭对话框并执行命令的按钮。
    Command {
        /// 按钮标题。
        title: String,
        /// 执行的命令标识。
        command: String,
    },
}

/// 对话框底部按钮配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogFooter {
    /// 紧跟在关闭按钮右侧的可选按钮。
    pub left: Option<DialogFooterButton>,
    /// 靠右顺序排列的按钮列表，最后一项为主按钮。
    pub right: Vec<DialogFooterButton>,
}

/// 插件声明的一个模态对话框。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialog {
    /// 插件内的对话框标识。
    pub id: String,
    /// 对话框标题，同时用于命令面板。
    pub title: String,
    /// 可选的说明文字，显示在标题下方。
    pub description: String,
    /// 内容区各行，按声明顺序排列。
    pub fields: Vec<DialogField>,
    /// 底部按钮配置。
    pub footer: DialogFooter,
    /// 对话框适用的系统。
    pub platforms: Platforms,
}

/// 对话框条目的解析失败原因。
enum DialogParseError {
    /// 字段缺失、类型不符、键未知或约束不满足。
    Invalid,
    /// 字段行数量超出上限。
    FieldLimit,
    /// 底部右侧按钮数量超出上限。
    ButtonLimit,
}

/// 解析 `contributes.dialogs`，把无效条目与超限条目写入问题列表。
pub(super) fn parse_all(
    contributes: &Json,
    settings: &[Setting],
    inputs: &[Input],
    default_platforms: Platforms,
    problems: &mut Vec<String>,
) -> Vec<Dialog> {
    let Some(value) = contributes.get("dialogs") else {
        return Vec::new();
    };
    let Some(entries) = value.as_array() else {
        problems.push(t!("config-plugin-invalid", field = "dialogs"));
        return Vec::new();
    };
    let mut ids = BTreeSet::new();
    let mut dialogs = Vec::new();
    for (index, item) in entries.iter().enumerate() {
        let index = index + 1;
        if dialogs.len() >= MAX_DIALOGS {
            problems.push(t!(
                "config-plugin-dialog-limit",
                field = "dialogs",
                index = index,
                limit = MAX_DIALOGS
            ));
            continue;
        }
        let problem = match Dialog::parse(item, settings, inputs, default_platforms) {
            Ok(dialog) if ids.insert(dialog.id.clone()) => {
                dialogs.push(dialog);
                continue;
            }
            Ok(_) | Err(DialogParseError::Invalid) => {
                t!(
                    "config-plugin-invalid-entry",
                    field = "dialogs",
                    index = index
                )
            }
            Err(DialogParseError::FieldLimit) => t!(
                "config-plugin-dialog-field-limit",
                field = "dialogs",
                index = index,
                limit = MAX_DIALOG_FIELDS
            ),
            Err(DialogParseError::ButtonLimit) => t!(
                "config-plugin-dialog-button-limit",
                field = "dialogs",
                index = index,
                limit = MAX_DIALOG_FOOTER_RIGHT
            ),
        };
        problems.push(problem);
    }
    dialogs
}

impl Dialog {
    fn parse(
        item: &Json,
        settings: &[Setting],
        inputs: &[Input],
        default_platforms: Platforms,
    ) -> Result<Self, DialogParseError> {
        let object = item.as_object().ok_or(DialogParseError::Invalid)?;
        if object
            .keys()
            .any(|field| !DIALOG_FIELDS.contains(&field.as_str()))
        {
            return Err(DialogParseError::Invalid);
        }
        let id = text_field(item, "id")
            .filter(|id| valid_local_id(id))
            .ok_or(DialogParseError::Invalid)?;
        let title = text_field(item, "title").ok_or(DialogParseError::Invalid)?;
        let description = match item.get("description") {
            Some(value) => crate::run::text(value).ok_or(DialogParseError::Invalid)?,
            None => String::new(),
        };
        let platforms =
            Platforms::read(item, default_platforms).ok_or(DialogParseError::Invalid)?;
        let fields = parse_fields(item, settings, inputs)?;
        let footer = parse_footer(item)?;
        let has_command = fields
            .iter()
            .any(|field| matches!(field, DialogField::Button(_)))
            || footer
                .left
                .iter()
                .chain(footer.right.iter())
                .any(|button| matches!(button, DialogFooterButton::Command { .. }));
        if fields.is_empty() && !has_command {
            return Err(DialogParseError::Invalid);
        }
        Ok(Self {
            id,
            title,
            description,
            fields,
            footer,
            platforms,
        })
    }
}

fn parse_fields(
    item: &Json,
    settings: &[Setting],
    inputs: &[Input],
) -> Result<Vec<DialogField>, DialogParseError> {
    let Some(value) = item.get("fields") else {
        return Ok(Vec::new());
    };
    let entries = value.as_array().ok_or(DialogParseError::Invalid)?;
    if entries.len() > MAX_DIALOG_FIELDS {
        return Err(DialogParseError::FieldLimit);
    }
    let mut seen_keys = BTreeSet::new();
    let mut fields = Vec::with_capacity(entries.len());
    for entry in entries {
        let keyed = match entry {
            Json::String(key) => Some((key.as_str(), When::default())),
            _ if entry.get("key").is_some() => {
                let object = entry.as_object().ok_or(DialogParseError::Invalid)?;
                if object
                    .keys()
                    .any(|field| !DIALOG_KEY_ROW_FIELDS.contains(&field.as_str()))
                {
                    return Err(DialogParseError::Invalid);
                }
                let key = entry.get("key").and_then(Json::as_str);
                let when = When::parse_row(entry);
                Some(key.zip(when).ok_or(DialogParseError::Invalid)?)
            }
            _ => None,
        };
        if let Some((key, when)) = keyed {
            let field = if settings.iter().any(|setting| setting.key == key) {
                DialogField::Setting(key.to_owned(), when)
            } else if inputs.iter().any(|input| input.key == key) {
                DialogField::Input(key.to_owned(), when)
            } else {
                return Err(DialogParseError::Invalid);
            };
            if !seen_keys.insert(key.to_owned()) {
                return Err(DialogParseError::Invalid);
            }
            fields.push(field);
        } else {
            let row = parse_button_row(entry).ok_or(DialogParseError::Invalid)?;
            fields.push(DialogField::Button(row));
        }
    }
    let shown_settings: Vec<&Setting> = settings
        .iter()
        .filter(|setting| seen_keys.contains(&setting.key))
        .collect();
    let shown_inputs: Vec<&Input> = inputs
        .iter()
        .filter(|input| seen_keys.contains(&input.key))
        .collect();
    let valid = fields.iter().all(|field| {
        let when = field.when();
        when.settings_valid(settings) && when.values_valid(&shown_settings, &shown_inputs)
    });
    if !valid {
        return Err(DialogParseError::Invalid);
    }
    Ok(fields)
}

fn parse_button_row(item: &Json) -> Option<DialogButtonRow> {
    let object = item.as_object()?;
    if object
        .keys()
        .any(|field| !DIALOG_BUTTON_ROW_FIELDS.contains(&field.as_str()))
    {
        return None;
    }
    let title = text_field(item, "title")?;
    let description = match item.get("description") {
        Some(value) => crate::run::text(value)?,
        None => String::new(),
    };
    let label = text_field(item, "label")?;
    let command = parse_dialog_command(item)?;
    Some(DialogButtonRow {
        title,
        description,
        label,
        command,
        when: When::parse_row(item)?,
    })
}

fn parse_footer(item: &Json) -> Result<DialogFooter, DialogParseError> {
    let Some(value) = item.get("footer") else {
        return Ok(DialogFooter {
            left: None,
            right: vec![DialogFooterButton::Apply { title: None }],
        });
    };
    let object = value.as_object().ok_or(DialogParseError::Invalid)?;
    if object
        .keys()
        .any(|field| !DIALOG_FOOTER_FIELDS.contains(&field.as_str()))
    {
        return Err(DialogParseError::Invalid);
    }
    let left = match value.get("left") {
        Some(button) => Some(parse_footer_button(button).ok_or(DialogParseError::Invalid)?),
        None => None,
    };
    let right = match value.get("right") {
        Some(list) => {
            let entries = list.as_array().ok_or(DialogParseError::Invalid)?;
            if entries.len() > MAX_DIALOG_FOOTER_RIGHT {
                return Err(DialogParseError::ButtonLimit);
            }
            let mut buttons = Vec::with_capacity(entries.len());
            for entry in entries {
                buttons.push(parse_footer_button(entry).ok_or(DialogParseError::Invalid)?);
            }
            buttons
        }
        None => vec![DialogFooterButton::Apply { title: None }],
    };
    let apply_count = left
        .iter()
        .chain(right.iter())
        .filter(|button| matches!(button, DialogFooterButton::Apply { .. }))
        .count();
    if apply_count > 1 {
        return Err(DialogParseError::Invalid);
    }
    Ok(DialogFooter { left, right })
}

fn parse_footer_button(item: &Json) -> Option<DialogFooterButton> {
    let object = item.as_object()?;
    if object
        .keys()
        .any(|field| !DIALOG_FOOTER_BUTTON_FIELDS.contains(&field.as_str()))
    {
        return None;
    }
    match (item.get("action"), item.get("command")) {
        (Some(action), None) => {
            if !action
                .as_str()
                .is_some_and(|action| DIALOG_FOOTER_ACTIONS.contains(&action))
            {
                return None;
            }
            let title = match item.get("title") {
                Some(_) => Some(text_field(item, "title")?),
                None => None,
            };
            Some(DialogFooterButton::Apply { title })
        }
        (None, Some(_)) => {
            let title = text_field(item, "title")?;
            let command = parse_dialog_command(item)?;
            Some(DialogFooterButton::Command { title, command })
        }
        _ => None,
    }
}

fn parse_dialog_command(item: &Json) -> Option<String> {
    let command = text_field(item, "command")?;
    if has_input_reference(&command)
        || command.starts_with("snippet:")
        || command.starts_with("dialog:")
    {
        return None;
    }
    Some(command)
}
