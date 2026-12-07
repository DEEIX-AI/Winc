//! 语言条目中的编辑器默认值（`editor`）。

use std::ops::RangeInclusive;

use crate::{Config, Json};

use crate::plugin::keys::EDITOR_FIELDS;

/// `tabWidth` 的取值范围。
const TAB_WIDTH_RANGE: RangeInclusive<usize> = 1..=16;
/// `rulers` 中每一项的取值范围。
const RULER_RANGE: RangeInclusive<usize> = 1..=400;
/// `rulers` 最多的项数。
const MAX_RULERS: usize = 4;

/// 插件为一种语言给出的编辑器默认值，未给出的项为 `None`。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditorDefaults {
    /// 制表符的显示宽度（`tabWidth`）。
    pub tab_width: Option<usize>,
    /// 语言没有指定缩进单位时，缩进是否使用空格（`insertSpaces`）。
    pub insert_spaces: Option<bool>,
    /// 是否自动换行（`wordWrap`）。
    pub word_wrap: Option<bool>,
    /// 长行参考线所在的列，严格递增（`rulers`）。
    pub rulers: Option<Vec<usize>>,
    /// 保存时是否先格式化（`formatOnSave`）。
    pub format_on_save: Option<bool>,
}

impl EditorDefaults {
    /// 解析 `editor` 对象。含有未知的键或取值不符合要求时返回 `None`。
    pub(in crate::plugin) fn parse(value: &Json) -> Option<Self> {
        let mut out = Self::default();
        let fields = value.as_object()?;
        if fields
            .keys()
            .any(|key| !EDITOR_FIELDS.contains(&key.as_str()))
        {
            return None;
        }
        for (key, value) in fields {
            match key.as_str() {
                "tabWidth" => out.tab_width = Some(integer(value, TAB_WIDTH_RANGE)?),
                "insertSpaces" => out.insert_spaces = Some(value.as_bool()?),
                "wordWrap" => out.word_wrap = Some(value.as_bool()?),
                "rulers" => {
                    let items = value.as_array()?;
                    if items.len() > MAX_RULERS {
                        return None;
                    }
                    let columns = items
                        .iter()
                        .map(|item| integer(item, RULER_RANGE))
                        .collect::<Option<Vec<_>>>()?;
                    if !columns.is_sorted_by(|a, b| a < b) {
                        return None;
                    }
                    out.rulers = Some(columns);
                }
                "formatOnSave" => out.format_on_save = Some(value.as_bool()?),
                _ => return None,
            }
        }
        Some(out)
    }

    /// 是否没有给出任何一项。
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// 返回给出了值的各项在清单中的键名，按固定顺序排列。
    pub fn keys(&self) -> impl Iterator<Item = &'static str> {
        [
            ("tabWidth", self.tab_width.is_some()),
            ("insertSpaces", self.insert_spaces.is_some()),
            ("wordWrap", self.word_wrap.is_some()),
            ("rulers", self.rulers.is_some()),
            ("formatOnSave", self.format_on_save.is_some()),
        ]
        .into_iter()
        .filter_map(|(key, given)| given.then_some(key))
    }

    /// 用 `other` 中给出的项补上本对象未给出的项，返回 `other` 中因本对象已给出而未采用的键名。
    pub fn merge(&mut self, other: &Self) -> Vec<&'static str> {
        let mut taken = Vec::new();
        macro_rules! fill {
            ($field:ident, $key:literal) => {
                if let Some(value) = &other.$field {
                    if self.$field.is_some() {
                        taken.push($key);
                    } else {
                        self.$field = Some(value.clone());
                    }
                }
            };
        }
        fill!(tab_width, "tabWidth");
        fill!(insert_spaces, "insertSpaces");
        fill!(word_wrap, "wordWrap");
        fill!(rulers, "rulers");
        fill!(format_on_save, "formatOnSave");
        taken
    }

    /// 返回去掉用户已在 `config` 中设置的项之后的默认值。
    ///
    /// `config` 中的 `tab_width`、`word_wrap`、`format_on_save` 为 `None` 表示用户没有设置。
    /// `editor_rulers` 不是可选值，为空表示没有设置：读取配置时空数组得到同样的结果，写回
    /// 配置时空数组也不写出，因此空数组与没有写这一项无法区分。`insertSpaces` 没有对应的用户
    /// 设置，总是保留。
    pub fn unset_in(&self, config: &Config) -> Self {
        Self {
            tab_width: self.tab_width.filter(|_| config.tab_width.is_none()),
            insert_spaces: self.insert_spaces,
            word_wrap: self.word_wrap.filter(|_| config.word_wrap.is_none()),
            rulers: (self.rulers.clone()).filter(|_| config.editor_rulers.is_empty()),
            format_on_save: self
                .format_on_save
                .filter(|_| config.format_on_save.is_none()),
        }
    }
}

/// 读取 `range` 范围内的整数。带小数部分的数不算整数。
fn integer(value: &Json, range: RangeInclusive<usize>) -> Option<usize> {
    let number = value.as_number()?;
    let valid =
        number.fract() == 0.0 && number >= *range.start() as f64 && number <= *range.end() as f64;
    valid.then_some(number as usize)
}
