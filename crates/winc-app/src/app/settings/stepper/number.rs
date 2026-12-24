//! 数值设置的纯数值规则，包括合法的键入形式、取值范围、解析校验、显示文字和逐档步进。
//! 解析和键入规则供允许直接编辑的步进设置使用；读取、显示和步进规则适用于所有步进设置。
//!
//! 本模块不读取 `App` 状态，也不修改配置；读取当前值、应用运行时效果和保存配置由父模块负责。

use std::ops::RangeInclusive;

use winc_config::Config;
use winc_i18n::t;
use winc_layout::Setting;

/// 设置页中背景图片不透明度每次调整的量（百分比）。
const OPACITY_STEP: f32 = 5.0;

/// 设置页中字重每次调整的量。
const FONT_WEIGHT_STEP: u16 = 100;

/// 设置页中行高与字号之比每 1 倍分成的档数：每档 0.1 倍，12 号字下约 1 像素。
const LINE_HEIGHT_DIVISIONS: f32 = 10.0;

/// 设置页中鼠标滚轮速度每 1 倍分成的档数：每档 0.25 倍。
const WHEEL_SPEED_DIVISIONS: f32 = 4.0;

/// 设置页中等待模型响应的时间每次调整的量（秒）：取自调参，逐秒调整过细。
const AI_TIMEOUT_STEP: u64 = 10;

/// 设置页中行尾追溯悬浮延迟每次调整的量（毫秒）。
const BLAME_HOVER_DELAY_STEP: u64 = 100;

/// `lsp.initializeTimeout` 每次调整的量（秒）。
const LSP_INITIALIZE_TIMEOUT_STEP: u64 = 5;

/// 数值设置在配置中的保存形式，也决定键入时接受整数还是小数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NumberKind {
    /// 配置以 `f32` 保存、界面按整数显示的字号和背景不透明度。
    ///
    /// 界面只接受整数输入，但配置里已有的小数（如旧版本写入的 13.5）在读取和步进时保留。
    Float,
    /// 配置以整数保存的字重、数量和超时。
    Integer,
    /// 行高和鼠标滚轮速度。配置以 `f32` 保存，但键入和步进都按百分之一的定点值计算，
    /// 最多保留两位小数。
    Hundredths,
}

/// 一个数值设置项允许的输入形式与合法范围。
#[derive(Debug, Clone)]
pub(super) struct NumberSpec {
    pub(super) kind: NumberKind,
    pub(super) range: RangeInclusive<f32>,
}

/// 按照设置规则解析得到，或从配置中读出的数值。
///
/// 三种变体与 [`NumberSpec::kind`] 一一对应。写回配置时直接按变体取出对应类型的值，
/// 因此精确整数和行高不必先转换成 `f32` 再转换回来。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum NumberValue {
    /// 以 `f32` 保存的整数值，可能带有配置中原有的小数。
    Float(f32),
    /// 不经过 `f32` 转换的精确整数。
    Integer(u64),
    /// 行高或鼠标滚轮速度的百分之一，例如 `155` 表示 `1.55`。
    Hundredths(u64),
}

/// 键入的数值不符合要求的具体原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NumberError {
    /// 不是数字，或为空。
    Invalid,
    /// 小数位数超过两位。
    TooPrecise,
    /// 超出可用范围。
    OutOfRange,
}

/// 返回设置页相关设置项的数值规则（值类型，取值范围），
/// 若在 `Setting` 枚举中未匹配到则返回 `None`。
pub(super) fn number_spec(setting: Setting) -> Option<NumberSpec> {
    let (kind, range) = match setting {
        Setting::EditorSize | Setting::TerminalSize | Setting::MarkdownSize => {
            (NumberKind::Float, Config::EDITOR_SIZE_RANGE)
        }
        Setting::EditorLineHeight | Setting::TerminalLineHeight => {
            (NumberKind::Hundredths, Config::LINE_HEIGHT_RANGE)
        }
        Setting::MouseWheelSpeed => (NumberKind::Hundredths, Config::WHEEL_SPEED_RANGE),
        Setting::UiSize => (NumberKind::Float, Config::UI_SIZE_RANGE),
        Setting::FontWeight | Setting::EditorFontWeight | Setting::TerminalFontWeight => {
            (NumberKind::Integer, Config::FONT_WEIGHT_RANGE)
        }
        Setting::BackgroundOpacity => (NumberKind::Float, Config::BACKGROUND_OPACITY_RANGE),
        Setting::TabWidth => (NumberKind::Integer, Config::TAB_WIDTH_RANGE),
        Setting::MaxTabs => (NumberKind::Integer, Config::MAX_TABS_RANGE),
        Setting::GitScanDepth => (NumberKind::Integer, Config::REPOSITORY_SCAN_DEPTH_RANGE),
        Setting::GitInlineBlameHoverDelay => (
            NumberKind::Integer,
            Config::GIT_INLINE_BLAME_HOVER_DELAY_RANGE,
        ),
        Setting::LspInitializeTimeout => {
            (NumberKind::Integer, Config::LSP_INITIALIZE_TIMEOUT_RANGE)
        }
        Setting::AiTimeout => (NumberKind::Integer, Config::AI_TIMEOUT_RANGE),
        _ => return None,
    };
    Some(NumberSpec { kind, range })
}

impl NumberValue {
    /// 把配置中的小数四舍五入到最近的一百分之一，并转换为定点值。
    pub(super) fn from_decimal(value: f32) -> Self {
        Self::Hundredths((value * 100.0).round() as u64)
    }

    /// 返回设置项 `setting` 用于显示和编辑的文字。
    ///
    /// 返回的文字不带千分位，可以直接放进输入框。行高保留一位或两位小数；鼠标滚轮速度在
    /// 小数部分全为 0 时只显示整数，其他情况省去末尾多余的 0。
    pub(super) fn text(self, setting: Setting) -> String {
        match self {
            Self::Float(value) => format!("{value:.0}"),
            Self::Integer(value) => value.to_string(),
            Self::Hundredths(value) if setting == Setting::MouseWheelSpeed => {
                wheel_speed_text(value)
            }
            Self::Hundredths(value) => hundredths_text(value),
        }
    }

    /// 返回该值是否已经到达 `range` 的下限和上限。
    ///
    /// 返回的两个布尔值依次表示“已到下限”和“已到上限”，供界面把到达界限一侧的按钮变淡。
    pub(super) fn at_limits(self, range: &RangeInclusive<f32>) -> (bool, bool) {
        match self {
            Self::Float(value) => (value <= *range.start(), value >= *range.end()),
            Self::Integer(value) => {
                let min = *range.start() as u64;
                let max = *range.end() as u64;
                (value <= min, value >= max)
            }
            Self::Hundredths(value) => {
                let min = (*range.start() * 100.0).round() as u64;
                let max = (*range.end() * 100.0).round() as u64;
                (value <= min, value >= max)
            }
        }
    }
}

/// 返回鼠标滚轮速度的显示文字：最多保留两位小数并省去末尾的零（`0.25`、`1`、`1.5`）。
fn wheel_speed_text(value: u64) -> String {
    let whole = value / 100;
    let fraction = value % 100;
    if fraction == 0 {
        whole.to_string()
    } else if fraction.is_multiple_of(10) {
        format!("{whole}.{}", fraction / 10)
    } else {
        format!("{whole}.{fraction:02}")
    }
}

/// 返回以百分之一为单位的行高值对应的显示文字。
///
/// 小数部分保留一位或两位：末位为 0 时只显示一位（`1.6`、`2.0`），否则显示两位（`1.55`）。
fn hundredths_text(value: u64) -> String {
    let whole = value / 100;
    let fraction = value % 100;
    if fraction.is_multiple_of(10) {
        format!("{whole}.{}", fraction / 10)
    } else {
        format!("{whole}.{fraction:02}")
    }
}

/// 把 `value` 加 1（`up` 为 `true`）或减 1，结果限制在 `range` 之内。
pub(in crate::app) fn step(value: f32, up: bool, range: RangeInclusive<f32>) -> f32 {
    let next = if up { value + 1.0 } else { value - 1.0 };
    next.clamp(*range.start(), *range.end())
}

/// 把整数 `value` 加 1（`up` 为 `true`）或减 1，结果限制在 `range` 之内。
fn step_integer(value: u64, up: bool, range: &RangeInclusive<f32>) -> u64 {
    let next = if up {
        value.saturating_add(1)
    } else {
        value.saturating_sub(1)
    };
    next.clamp(*range.start() as u64, *range.end() as u64)
}

/// 把字重 `current` 增加 [`FONT_WEIGHT_STEP`]（`up` 为 `true`）或减少同样的量，限制在 `range` 内。
///
/// 不在整百档位上的键入值会保留个位尾数，例如 `450` 调粗一档得到 `550`、调细一档得到 `350`。
fn step_weight(current: u16, up: bool, range: RangeInclusive<f32>) -> u16 {
    let next = if up {
        current.saturating_add(FONT_WEIGHT_STEP)
    } else {
        current.saturating_sub(FONT_WEIGHT_STEP)
    };
    next.clamp(*range.start() as u16, *range.end() as u16)
}

/// 按 `1 / divisions` 一档把 `current` 调大（`up` 为 `true`）或调小一档，限制在 `range` 内。
///
/// 不在档位上的值移到该方向上最近的一档；按档位序号计算，避免浮点累加误差。
fn step_fraction(current: f32, divisions: f32, up: bool, range: RangeInclusive<f32>) -> f32 {
    // 序号的浮点误差在 0.001 档以内时视为已在档位上。
    let index = current * divisions;
    let next = if up {
        (index + 1e-3).floor() + 1.0
    } else {
        (index - 1e-3).ceil() - 1.0
    };
    (next / divisions).clamp(*range.start(), *range.end())
}

/// 把行高与字号之比 `current` 调大（`up` 为 `true`）或调小一档，限制在
/// [`Config::LINE_HEIGHT_RANGE`] 内。
///
/// 不在档位上的值（默认的 20/13、配置中写的 1.55）移到该方向上最近的一档。
fn step_line_height(current: f32, up: bool) -> f32 {
    step_fraction(
        current,
        LINE_HEIGHT_DIVISIONS,
        up,
        Config::LINE_HEIGHT_RANGE,
    )
}

/// `up` 为 `true` 时把整数 `current` 增加 `amount`，否则减少 `amount`；结果限制在 `range` 内。
fn step_u64(current: u64, amount: u64, range: &RangeInclusive<f32>, up: bool) -> u64 {
    let next = if up {
        current.saturating_add(amount)
    } else {
        current.saturating_sub(amount)
    };
    next.clamp(*range.start() as u64, *range.end() as u64)
}

/// 按设置项各自的步长和取整规则，把当前值 `current` 调大（`up` 为 `true`）或调小一档。
///
/// 字重保留键入值相对整百档位的偏移，每次只增减 100。行高和鼠标滚轮速度会把不在档位上的值移到
/// 调整方向上最近的一档，其余设置项在当前值上增减对应的步长。调整结果都限制在允许范围内。
/// `current` 必须是该设置规定的数值形式，否则说明调用有误，此时返回 `None`。
pub(super) fn step_number(setting: Setting, current: NumberValue, up: bool) -> Option<NumberValue> {
    let spec = number_spec(setting)?;
    Some(match (setting, current) {
        (
            Setting::EditorLineHeight | Setting::TerminalLineHeight,
            NumberValue::Hundredths(value),
        ) => {
            let next = step_line_height(value as f32 / 100.0, up);
            NumberValue::Hundredths((next * 100.0).round() as u64)
        }
        (Setting::MouseWheelSpeed, NumberValue::Hundredths(value)) => {
            let next = step_fraction(value as f32 / 100.0, WHEEL_SPEED_DIVISIONS, up, spec.range);
            NumberValue::Hundredths((next * 100.0).round() as u64)
        }
        (
            Setting::FontWeight | Setting::EditorFontWeight | Setting::TerminalFontWeight,
            NumberValue::Integer(value),
        ) => {
            let weight = u16::try_from(value).ok()?;
            NumberValue::Integer(u64::from(step_weight(weight, up, spec.range)))
        }
        (Setting::BackgroundOpacity, NumberValue::Float(value)) => {
            let next = value + if up { OPACITY_STEP } else { -OPACITY_STEP };
            NumberValue::Float(next.clamp(*spec.range.start(), *spec.range.end()))
        }
        (Setting::GitInlineBlameHoverDelay, NumberValue::Integer(value)) => {
            NumberValue::Integer(step_u64(value, BLAME_HOVER_DELAY_STEP, &spec.range, up))
        }
        (Setting::LspInitializeTimeout, NumberValue::Integer(value)) => NumberValue::Integer(
            step_u64(value, LSP_INITIALIZE_TIMEOUT_STEP, &spec.range, up),
        ),
        (Setting::AiTimeout, NumberValue::Integer(value)) => {
            NumberValue::Integer(step_u64(value, AI_TIMEOUT_STEP, &spec.range, up))
        }
        (_, NumberValue::Float(value)) if spec.kind == NumberKind::Float => {
            NumberValue::Float(step(value, up, spec.range))
        }
        (_, NumberValue::Integer(value)) if spec.kind == NumberKind::Integer => {
            NumberValue::Integer(step_integer(value, up, &spec.range))
        }
        _ => return None,
    })
}

/// 把全角数字转换成 ASCII 数字，并把全角句点和日文句号转换成小数点 `.`。
///
/// 这样中文输入法提交的全角数字和小数点也能直接用于数值输入。
fn normalize_input(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '．' | '。' => '.',
            _ => c,
        })
        .collect()
}

fn accept_integer(c: char) -> bool {
    c.is_ascii_digit()
}

fn accept_hundredths(c: char) -> bool {
    c.is_ascii_digit() || c == '.'
}

/// 返回判断某个字符能否键入数值输入框的过滤函数；若 `setting` 不是步进设置，则返回 `None`。
pub(super) fn number_filter(setting: Setting) -> Option<fn(char) -> bool> {
    number_spec(setting).map(|spec| match spec.kind {
        NumberKind::Float | NumberKind::Integer => accept_integer as fn(char) -> bool,
        NumberKind::Hundredths => accept_hundredths,
    })
}

/// 返回可以插入数值设置 `setting` 的输入框中的文字。
///
/// 返回前会先去掉首尾空白，并把全角数字和小数点转换成 ASCII 字符。剩余部分必须全部由该设置
/// 允许的字符组成，否则返回 `None`。例如把 `1.5` 粘贴到整数项时，不能只删去小数点而把它
/// 当成 `15`。
pub(in crate::app) fn number_insert_text(setting: Setting, text: &str) -> Option<String> {
    let normalized = normalize_input(text);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }
    let spec = number_spec(setting)?;
    let valid = trimmed.chars().all(match spec.kind {
        NumberKind::Float | NumberKind::Integer => accept_integer,
        NumberKind::Hundredths => accept_hundredths,
    });
    valid.then(|| trimmed.to_owned())
}

/// 解析无符号十进制整数。
///
/// 文字为空或含有非数字字符时返回 [`NumberError::Invalid`]；超出 `u64` 表示范围时返回
/// [`NumberError::OutOfRange`]。
fn parse_whole(text: &str) -> Result<u64, NumberError> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NumberError::Invalid);
    }
    text.parse().map_err(|_| NumberError::OutOfRange)
}

/// 解析以百分之一为单位的行高草稿，并检查它是否落在 `range` 内。
///
/// 草稿最多允许两位小数，多余的位数返回 [`NumberError::TooPrecise`]；格式不合法或超出范围时
/// 分别返回 [`NumberError::Invalid`] 和 [`NumberError::OutOfRange`]。
fn parse_hundredths(text: &str, range: &RangeInclusive<f32>) -> Result<u64, NumberError> {
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (text, ""),
    };
    if whole.is_empty() && fraction.is_empty() {
        return Err(NumberError::Invalid);
    }
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(fraction) {
        return Err(NumberError::Invalid);
    }
    if fraction.len() > 2 {
        return Err(NumberError::TooPrecise);
    }
    let whole = if whole.is_empty() {
        0
    } else {
        parse_whole(whole)?
    };
    let scaled = whole.checked_mul(100).ok_or(NumberError::OutOfRange)?;
    let fraction = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<u64>().map_err(|_| NumberError::Invalid)? * 10,
        _ => fraction.parse().map_err(|_| NumberError::Invalid)?,
    };
    let scaled = scaled
        .checked_add(fraction)
        .ok_or(NumberError::OutOfRange)?;
    let min = (*range.start() * 100.0).round() as u64;
    let max = (*range.end() * 100.0).round() as u64;
    if !(min..=max).contains(&scaled) {
        return Err(NumberError::OutOfRange);
    }
    Ok(scaled)
}

/// 解析并校验设置项 `setting` 的输入文字 `text`，返回对应形式的数值。
///
/// 按整数键入的设置项只接受十进制整数。行高最多接受两位小数，并直接按百分之一的整数比较范围，
/// 避免浮点舍入把边界值误判为越界。
pub(super) fn parse_number(setting: Setting, text: &str) -> Result<NumberValue, NumberError> {
    let spec = number_spec(setting).ok_or(NumberError::Invalid)?;
    let text = text.trim();
    if text.is_empty() {
        return Err(NumberError::Invalid);
    }
    match spec.kind {
        NumberKind::Float | NumberKind::Integer => {
            let value = parse_whole(text)?;
            let min = *spec.range.start() as u64;
            let max = *spec.range.end() as u64;
            if !(min..=max).contains(&value) {
                return Err(NumberError::OutOfRange);
            }
            Ok(match spec.kind {
                NumberKind::Float => NumberValue::Float(value as f32),
                _ => NumberValue::Integer(value),
            })
        }
        NumberKind::Hundredths => parse_hundredths(text, &spec.range).map(NumberValue::Hundredths),
    }
}

/// 返回键入的数值不符合要求时，显示在该设置项所在行的原因。
pub(super) fn number_error_message(setting: Setting, error: NumberError) -> String {
    match error {
        NumberError::Invalid => t!("settings-stepper-invalid").to_owned(),
        NumberError::TooPrecise => t!("settings-stepper-precision").to_owned(),
        NumberError::OutOfRange => {
            let spec = number_spec(setting).expect("只有数值设置会报告键入错误");
            let bound = |value: f32| match spec.kind {
                NumberKind::Hundredths => NumberValue::from_decimal(value).text(setting),
                NumberKind::Float | NumberKind::Integer => format!("{value:.0}"),
            };
            let min = bound(*spec.range.start());
            let max = bound(*spec.range.end());
            t!("settings-stepper-range", min = min, max = max).to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_number_forms_parse_to_their_configured_types_and_check_range() {
        assert_eq!(
            parse_number(Setting::FontWeight, "450"),
            Ok(NumberValue::Integer(450))
        );
        assert_eq!(
            parse_number(Setting::EditorSize, "18"),
            Ok(NumberValue::Float(18.0))
        );
        assert_eq!(
            parse_number(Setting::EditorSize, "8"),
            Ok(NumberValue::Float(8.0))
        );
        assert_eq!(
            parse_number(Setting::EditorSize, "32"),
            Ok(NumberValue::Float(32.0))
        );
        for (setting, text, error) in [
            (Setting::FontWeight, "99", NumberError::OutOfRange),
            (Setting::FontWeight, "901", NumberError::OutOfRange),
            (Setting::FontWeight, "400.0", NumberError::Invalid),
            (Setting::FontWeight, "1e2", NumberError::Invalid),
            (Setting::FontWeight, "-400", NumberError::Invalid),
            (Setting::FontWeight, "abc", NumberError::Invalid),
            (
                Setting::FontWeight,
                "99999999999999999999999",
                NumberError::OutOfRange,
            ),
            (Setting::TabWidth, "0", NumberError::OutOfRange),
            (Setting::TabWidth, "17", NumberError::OutOfRange),
            (Setting::MaxTabs, "100", NumberError::OutOfRange),
            (Setting::AiTimeout, "601", NumberError::OutOfRange),
        ] {
            assert_eq!(
                parse_number(setting, text),
                Err(error),
                "{setting:?} {text:?}"
            );
        }
        assert_eq!(
            parse_number(Setting::TabWidth, "16"),
            Ok(NumberValue::Integer(16))
        );
        assert_eq!(
            parse_number(Setting::MaxTabs, "0"),
            Ok(NumberValue::Integer(0))
        );
        assert_eq!(
            parse_number(Setting::AiTimeout, "600"),
            Ok(NumberValue::Integer(600))
        );
    }

    #[test]
    fn line_heights_are_parsed_as_exact_hundredths() {
        for (text, expected) in [
            ("1.2", 120),
            ("1.55", 155),
            ("1.5", 150),
            ("2", 200),
            ("2.0", 200),
            ("2.", 200),
            (" 1.54 ", 154),
        ] {
            assert_eq!(
                parse_number(Setting::EditorLineHeight, text),
                Ok(NumberValue::Hundredths(expected)),
                "{text:?}"
            );
        }
        for text in ["1.19", "2.01", ".5", "99999999999999999999999.0"] {
            assert_eq!(
                parse_number(Setting::EditorLineHeight, text),
                Err(NumberError::OutOfRange),
                "{text:?}"
            );
        }
        for text in ["1.555", "2.000"] {
            assert_eq!(
                parse_number(Setting::EditorLineHeight, text),
                Err(NumberError::TooPrecise),
                "{text:?}"
            );
        }
        for text in [
            "", ".", "1..2", "1.2.3", "1,2", "1.2a", "abc", "-1.5", "+1.5",
        ] {
            assert_eq!(
                parse_number(Setting::EditorLineHeight, text),
                Err(NumberError::Invalid),
                "{text:?}"
            );
        }
        let line_height = Setting::EditorLineHeight;
        assert_eq!(
            NumberValue::Hundredths(160).text(line_height),
            "1.6",
            "小数末尾多余的 0 应省略"
        );
        assert_eq!(NumberValue::Hundredths(155).text(line_height), "1.55");
        assert_eq!(NumberValue::Hundredths(200).text(line_height), "2.0");
        assert_eq!(NumberValue::Hundredths(105).text(line_height), "1.05");
        assert_eq!(NumberValue::Float(14.5).text(Setting::EditorSize), "14");
        assert_eq!(NumberValue::Integer(0).text(Setting::MaxTabs), "0");

        for (text, expected) in [
            ("0.25", 25),
            ("0.5", 50),
            ("1", 100),
            ("1.50", 150),
            ("5", 500),
        ] {
            assert_eq!(
                parse_number(Setting::MouseWheelSpeed, text),
                Ok(NumberValue::Hundredths(expected)),
                "{text:?}"
            );
        }
        for (value, text) in [
            (25, "0.25"),
            (50, "0.5"),
            (100, "1"),
            (150, "1.5"),
            (500, "5"),
        ] {
            assert_eq!(
                NumberValue::Hundredths(value).text(Setting::MouseWheelSpeed),
                text
            );
        }
        for text in ["0.24", "5.01", "0", ""] {
            assert!(
                parse_number(Setting::MouseWheelSpeed, text).is_err(),
                "{text:?}"
            );
        }
        assert_eq!(
            parse_number(Setting::MouseWheelSpeed, "1.255"),
            Err(NumberError::TooPrecise)
        );
    }

    #[test]
    fn normalization_accepts_fullwidth_input_but_rejects_mixed_paste() {
        assert_eq!(normalize_input("４００"), "400");
        assert_eq!(normalize_input("１２．５"), "12.5");
        assert_eq!(normalize_input("１。５"), "1.5");
        assert_eq!(
            number_insert_text(Setting::FontWeight, " ４００ "),
            Some("400".to_owned())
        );
        assert_eq!(
            number_insert_text(Setting::EditorLineHeight, "１．５５"),
            Some("1.55".to_owned())
        );
        // 整段文字不合法时不应插入任何内容，例如把 1.5 粘贴到整数项时不能变成 15。
        for (setting, text) in [
            (Setting::FontWeight, "1.5"),
            (Setting::FontWeight, "4 00"),
            (Setting::FontWeight, "abc"),
            (Setting::FontWeight, ""),
            (Setting::EditorLineHeight, "1,5"),
            (Setting::EditorLineHeight, ""),
            (Setting::UiFont, "12"),
        ] {
            assert_eq!(
                number_insert_text(setting, text),
                None,
                "{setting:?} {text:?}"
            );
        }
        let integer = number_filter(Setting::FontWeight).expect("整数项有字符过滤");
        assert!(integer('4') && !integer('.') && !integer('７') && !integer('a'));
        let decimal = number_filter(Setting::EditorLineHeight).expect("行高有字符过滤");
        assert!(decimal('4') && decimal('.') && !decimal('７') && !decimal('a'));
        assert!(number_filter(Setting::UiFont).is_none());
    }

    #[test]
    fn stepping_uses_the_configured_value_type_and_each_settings_step_rule() {
        let float = NumberValue::Float;
        let int = NumberValue::Integer;
        assert_eq!(
            step_number(Setting::EditorSize, float(13.5), true),
            Some(float(14.5)),
            "步进时应保留配置中原有的小数"
        );
        assert_eq!(
            step_number(
                Setting::EditorLineHeight,
                NumberValue::Hundredths(155),
                true
            ),
            Some(NumberValue::Hundredths(160))
        );
        assert_eq!(
            step_number(
                Setting::EditorLineHeight,
                NumberValue::Hundredths(155),
                false
            ),
            Some(NumberValue::Hundredths(150))
        );
        assert_eq!(
            step_number(Setting::FontWeight, int(450), true),
            Some(int(550)),
            "字重保留键入值相对整百档位的偏移"
        );
        assert_eq!(
            step_number(Setting::FontWeight, int(450), false),
            Some(int(350))
        );
        assert_eq!(
            step_number(Setting::FontWeight, int(850), true),
            Some(int(900))
        );
        assert_eq!(
            step_number(Setting::FontWeight, int(900), true),
            Some(int(900))
        );
        assert_eq!(
            step_number(Setting::MouseWheelSpeed, NumberValue::Hundredths(100), true),
            Some(NumberValue::Hundredths(125))
        );
        assert_eq!(
            step_number(
                Setting::MouseWheelSpeed,
                NumberValue::Hundredths(100),
                false
            ),
            Some(NumberValue::Hundredths(75))
        );
        assert_eq!(
            step_number(Setting::MouseWheelSpeed, NumberValue::Hundredths(130), true),
            Some(NumberValue::Hundredths(150))
        );
        assert_eq!(
            step_number(
                Setting::MouseWheelSpeed,
                NumberValue::Hundredths(130),
                false
            ),
            Some(NumberValue::Hundredths(125))
        );
        assert_eq!(
            step_number(Setting::BackgroundOpacity, float(98.0), true),
            Some(float(100.0))
        );
        assert_eq!(
            step_number(Setting::BackgroundOpacity, float(2.0), false),
            Some(float(0.0))
        );
        assert_eq!(
            step_number(Setting::AiTimeout, int(595), true),
            Some(int(600))
        );
        assert_eq!(
            step_number(Setting::AiTimeout, int(595), false),
            Some(int(585))
        );
        assert_eq!(
            step_number(Setting::LspInitializeTimeout, int(7), true),
            Some(int(12))
        );
        assert_eq!(
            step_number(Setting::GitInlineBlameHoverDelay, int(150), true),
            Some(int(250))
        );
        assert_eq!(
            step_number(Setting::GitInlineBlameHoverDelay, int(50), false),
            Some(int(0))
        );
        assert_eq!(step_number(Setting::TabWidth, int(16), true), Some(int(16)));
        assert_eq!(
            step_number(Setting::FontWeight, float(400.0), true),
            None,
            "数值形式与设置不一致时不应步进"
        );
        assert_eq!(step_number(Setting::UiFont, int(12), true), None);
    }
}
