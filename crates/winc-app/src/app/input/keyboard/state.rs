use std::time::Instant;

use winit::event::KeyEvent;
use winit::keyboard::Key;

use crate::keymap::Stroke;

/// 文件树键入跳转的重置间隔（毫秒，取自调参）。
///
/// 两次键入相隔超过该值时，重新从第一个字符开始匹配。该间隔足以连续键入文件名的前几个字符，
/// 停顿后的新一次查找也不会接在旧字符之后。
pub(crate) const TYPE_RESET: std::time::Duration = std::time::Duration::from_millis(800);

/// 两段组合键的第一段按下后等待第二段的最长时间（5 秒）。
///
/// 超过后等待作废，按键恢复原来的含义：否则离开键盘一段时间后的第一次按键会被当作第二段
/// 吞掉。取自调参：长于看一眼状态栏提示再按第二段所需的时间。
const CHORD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// 等待第二段的两段组合键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PendingChord {
    /// 已按下的第一段。
    pub(crate) first: Stroke,
    /// 等待作废的时刻。
    pub(crate) until: Instant,
}

impl PendingChord {
    /// 创建从现在起等待第二段的组合键，第一段为 `first`。
    pub(crate) fn new(first: Stroke) -> Self {
        let until = Instant::now() + CHORD_TIMEOUT;
        Self { first, until }
    }
}

#[derive(Default)]
pub struct ImeState {
    /// 编辑区中输入法正在组字的文字。
    pub preedit: String,
    /// 输入框中输入法正在组字的文字。
    pub field_preedit: String,
    /// 输入法在组字文字中的光标（字节偏移），报告的是一段范围时取其终点；输入法要求隐藏光标时
    /// 为 `None`。
    pub(crate) preedit_cursor: Option<usize>,
    /// 输入法候选框应出现的位置。
    pub(crate) cursor: Option<cpui_render::Rect>,
    pub(in crate::app) last_area: Option<cpui_render::Rect>,
    /// 上一次告知窗口的输入法是否启用；尚未告知时为 `None`。
    pub(in crate::app) allowed: Option<bool>,
}

/// 交给编辑区的一次按键：键、键入的文字，以及是否为按住不放时的重复。
///
/// 键位表中等同于方向键、删除键的命令（见 [`App::press_editor_key`]）也以这种形式交给编辑区。
pub(in crate::app) struct EditorKey<'a> {
    pub key: &'a Key,
    pub text: Option<&'a str>,
    pub repeat: bool,
}

impl<'a> EditorKey<'a> {
    /// 返回窗口送来的按键 `event` 对应的编辑区按键。
    pub(in crate::app) fn of(event: &'a KeyEvent) -> Self {
        EditorKey {
            key: &event.logical_key,
            text: event.text.as_deref(),
            repeat: event.repeat,
        }
    }
}
