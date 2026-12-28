//! 读取与构造 JSON 字段的简写。

use winc_config::Json;

/// 对象的字符串字段 `key`；缺失、为 `null` 或不是字符串时为 `None`。
pub(crate) fn text<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

/// 对象的非负整数字段 `key`；缺失或不是整数时为 `None`。
pub(crate) fn count(value: &Json, key: &str) -> Option<u64> {
    let number = value.get(key)?.as_number()?;
    (number.is_finite() && number >= 0.0 && number.fract() == 0.0).then_some(number as u64)
}

/// 对象的数组字段 `key`；缺失或不是数组时为空。
pub(crate) fn list<'a>(value: &'a Json, key: &str) -> &'a [Json] {
    value.get(key).and_then(Json::as_array).unwrap_or(&[])
}

/// 字符串值。
pub(crate) fn string(text: impl Into<String>) -> Json {
    Json::String(text.into())
}

/// 把一条命令行拆成各个词。
pub(crate) fn words(line: &str) -> Vec<String> {
    winc_config::split_tool_command(line, None).unwrap_or_default()
}
