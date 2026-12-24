//! 设置页数值设置的界面逻辑：显示值、按钮与方向键的逐档调整，以及直接键入的编辑流程。
//!
//! 数值形式、解析校验、格式化和每档步长等纯规则见 `number` 子模块。本模块负责读取当前配置，
//! 写回新值，并应用字体、终端、Git、Markdown 等运行时效果。

use super::*;

mod number;
pub(in crate::app) use number::number_insert_text;
pub(super) use number::step;
use number::{
    NumberValue, number_error_message, number_filter, number_spec, parse_number, step_number,
};

impl App {
    /// 返回设置项 `setting` 当前生效的数值；若它不是步进设置，则返回 `None`。
    fn setting_number(&self, setting: Setting) -> Option<NumberValue> {
        Some(match setting {
            Setting::EditorSize => NumberValue::Float(self.config.editor_size.unwrap_or(CODE_FONT)),
            Setting::EditorLineHeight => NumberValue::from_decimal(
                self.config.editor_line_height.unwrap_or(LINE_HEIGHT_RATIO),
            ),
            Setting::MouseWheelSpeed => {
                NumberValue::from_decimal(self.config.mouse_wheel_scroll_sensitivity.unwrap_or(1.0))
            }
            Setting::UiSize => NumberValue::Float(self.config.ui_size.unwrap_or(UI_FONT)),
            Setting::FontWeight => NumberValue::Integer(ui_font_weight(&self.config).into()),
            Setting::EditorFontWeight => {
                NumberValue::Integer(editor_font_weight(&self.config).into())
            }
            Setting::BackgroundOpacity => NumberValue::Float(
                self.config
                    .ui_background_opacity
                    .unwrap_or(Config::BACKGROUND_OPACITY),
            ),
            Setting::TerminalSize => NumberValue::Float(ViewFonts::of(&self.config).terminal),
            Setting::TerminalLineHeight => NumberValue::from_decimal(
                self.config
                    .terminal_line_height
                    .unwrap_or(LINE_HEIGHT_RATIO),
            ),
            Setting::TerminalFontWeight => {
                NumberValue::Integer(terminal_font_weight(&self.config).into())
            }
            Setting::MarkdownSize => {
                NumberValue::Float(crate::app::preview::markdown::laid::body_size(self))
            }
            Setting::TabWidth => {
                NumberValue::Integer(self.config.tab_width.unwrap_or(self.editor.tab_width) as u64)
            }
            Setting::MaxTabs => NumberValue::Integer(self.config.max_tabs.unwrap_or(0) as u64),
            Setting::GitScanDepth => NumberValue::Integer(self.repository_scan_depth() as u64),
            Setting::GitInlineBlameHoverDelay => NumberValue::Integer(
                self.config
                    .git_inline_blame_hover_delay
                    .unwrap_or(Config::GIT_INLINE_BLAME_HOVER_DELAY),
            ),
            Setting::LspInitializeTimeout => NumberValue::Integer(
                self.config
                    .lsp_initialize_timeout
                    .unwrap_or(Config::LSP_INITIALIZE_TIMEOUT),
            ),
            Setting::AiTimeout => {
                NumberValue::Integer(self.config.ai_timeout.unwrap_or(Config::AI_TIMEOUT))
            }
            _ => return None,
        })
    }

    /// 返回数值设置当前的显示值，以及是否已到范围的下限、上限（到限的一侧按钮变淡）。
    pub(crate) fn setting_value(&self, setting: Setting) -> (String, bool, bool) {
        let Some(value) = self.setting_number(setting) else {
            return (String::new(), true, true);
        };
        let spec = number_spec(setting).expect("步进设置应有对应的数值规则");
        let text = match (setting, value) {
            (Setting::MaxTabs, NumberValue::Integer(0)) => {
                t!("settings-max-tabs-unlimited").to_owned()
            }
            _ => value.text(setting),
        };
        let (at_min, at_max) = value.at_limits(&spec.range);
        (text, at_min, at_max)
    }

    /// 返回进入编辑状态时输入框中的初始文字。
    ///
    /// 初始文字与平时的显示文字可能不同：标签数上限为 0 时平时显示「不限制」，进入编辑后显示 `0`。
    fn setting_edit_text(&self, setting: Setting) -> Option<String> {
        self.setting_number(setting)
            .map(|value| value.text(setting))
    }

    /// 进入数值设置 `setting` 的直接键入状态：输入框显示当前值并全选，直接键入即可替换。
    ///
    /// 键入期间不修改配置。只有按 `↩`、离开输入框，或在编辑中按 `↑`、`↓` 步进时，才会解析
    /// 并校验草稿；校验通过时写回配置。
    pub(in crate::app) fn settings_start_number_edit(&mut self, setting: Setting) {
        if !setting.control().allows_direct_edit() {
            return;
        }
        if matches!(&self.settings.editing, Some((s, _)) if *s == setting) {
            self.set_focus(Focus::Setting);
            return;
        }

        self.settings_leave_field();

        let Some(text) = self.setting_edit_text(setting) else {
            return;
        };
        let Some(filter) = number_filter(setting) else {
            return;
        };
        let mut field = TextField::with_filter(filter);
        field.set_text(&text);

        self.settings.selected = setting;
        self.settings.editing = Some((setting, field));
        self.settings.error = None;
        self.set_focus(Focus::Setting);
        self.reset_blink();
        self.request_redraw();
    }

    /// 提交正在编辑的数值设置 `setting`。
    ///
    /// 输入合法时，把新值写入配置、让它立即生效并退出编辑状态；输入不合法时，保留输入框中的草稿，
    /// 并在该设置所在的行说明原因。离开输入框时如何退回原值，由调用方处理。
    pub(in crate::app) fn settings_commit_number(&mut self, setting: Setting) {
        let Some((_, field)) = self.settings.editing.as_ref() else {
            return;
        };
        let text = field.text().to_owned();
        match parse_number(setting, &text) {
            Ok(value) => {
                self.settings_write_number(setting, value);
                self.settings.editing = None;
                self.settings.error = None;
                self.set_focus(Focus::Settings);
                self.save_config();
            }
            Err(error) => {
                let message = number_error_message(setting, error);
                self.settings.error = Some((setting, message));
            }
        }
        self.request_redraw();
    }

    /// 在编辑数值时响应 `↑`（`up` 为 `true`）或 `↓`。
    ///
    /// 当前草稿是有效数值时，按该设置的步长向上或向下调整一档，把结果写回配置，并替换输入框中的
    /// 文字。草稿无效时不做任何修改。
    pub(in crate::app) fn settings_step_number_edit(&mut self, up: bool) {
        let Some((setting, field)) = self.settings.editing.as_ref() else {
            return;
        };
        let setting = *setting;
        let Ok(value) = parse_number(setting, field.text()) else {
            return;
        };
        let Some(next) = step_number(setting, value, up) else {
            return;
        };
        self.settings_write_number(setting, next);
        let text = next.text(setting);
        if let Some((_, field)) = self.settings.editing.as_mut() {
            field.set_text(&text);
        }
        self.settings.error = None;
        self.reset_blink();
        self.save_config();
        self.request_redraw();
    }

    /// 按该设置的步长，把设置项 `setting` 的当前值调大（`up` 为 `true`）或调小一档，并写回配置。
    pub(in crate::app) fn settings_adjust(&mut self, setting: Setting, up: bool) {
        let Some(current) = self.setting_number(setting) else {
            return;
        };
        let Some(next) = step_number(setting, current, up) else {
            return;
        };
        self.settings_write_number(setting, next);
        self.save_config();
        self.request_redraw();
    }

    /// 把数值设置 `setting` 设为 `value`，更新配置中的对应字段并应用运行时效果。
    ///
    /// `value` 的数值形式必须与 [`App::setting_number`] 读出的结果一致；如果两者不一致，会落入本函数
    /// 末尾的 `unreachable!` 分支，说明读取、步进或写回规则中有一处遗漏了对应分支。
    ///
    /// 以整数保存的设置项在写入时直接使用精确的整数值，不经过 `f32`。行高和鼠标滚轮速度则以
    /// 百分之一的整数完成读取、解析和步进，只在写入配置字段时转换成 `f32`。
    ///
    /// 本方法不写配置文件。按钮步进、方向键步进和输入框提交在调用本方法后分别保存配置。
    fn settings_write_number(&mut self, setting: Setting, value: NumberValue) {
        match (setting, value) {
            (Setting::EditorSize, NumberValue::Float(value)) => {
                self.config.editor_size = Some(value);
                self.apply_fonts().ok();
            }
            // 只改行高，无需重新加载字体。
            (Setting::EditorLineHeight, NumberValue::Hundredths(value)) => {
                self.config.editor_line_height = Some(value as f32 / 100.0);
                self.apply_font_sizes();
            }
            (Setting::MouseWheelSpeed, NumberValue::Hundredths(value)) => {
                self.config.mouse_wheel_scroll_sensitivity = Some(value as f32 / 100.0);
            }
            (Setting::UiSize, NumberValue::Float(value)) => {
                self.config.ui_size = Some(value);
                self.apply_fonts().ok();
            }
            (Setting::FontWeight, NumberValue::Integer(value)) => {
                let weight = u16::try_from(value).expect("字重已限定在 100–900");
                self.config.ui_font_weight = (weight != Config::FONT_WEIGHT).then_some(weight);
                self.apply_fonts().ok();
            }
            (Setting::EditorFontWeight, NumberValue::Integer(value)) => {
                let weight = u16::try_from(value).expect("字重已限定在 100–900");
                self.config.editor_font_weight = (weight != Config::FONT_WEIGHT).then_some(weight);
                self.apply_fonts().ok();
            }
            // 与终端字号一样，调整后总是写入配置，不再随编辑区字重变化；即使设回 400 也保留在配置中。
            (Setting::TerminalFontWeight, NumberValue::Integer(value)) => {
                let weight = u16::try_from(value).expect("字重已限定在 100–900");
                self.config.terminal_font_weight = Some(weight);
                self.apply_fonts().ok();
            }
            (Setting::BackgroundOpacity, NumberValue::Float(value)) => {
                self.config.ui_background_opacity = Some(value);
            }
            // 只改字号，无需重新加载字体。
            (Setting::TerminalSize, NumberValue::Float(value)) => {
                self.config.terminal_size = Some(value);
                self.apply_font_sizes();
            }
            (Setting::TerminalLineHeight, NumberValue::Hundredths(value)) => {
                self.config.terminal_line_height = Some(value as f32 / 100.0);
                self.apply_font_sizes();
            }
            // 调回随编辑区变化的字号时清除设置，之后继续随编辑区字号变化。
            (Setting::MarkdownSize, NumberValue::Float(value)) => {
                use crate::app::preview::markdown::laid::scaled_body_size;
                self.config.markdown_size = (value != scaled_body_size(self)).then_some(value);
                self.request_redraw();
            }
            (Setting::TabWidth, NumberValue::Integer(value)) => {
                let width = usize::try_from(value).expect("制表符宽度已限定在 1–16");
                self.config.tab_width = Some(width);
                self.editor.tab_width = width;
                self.editor
                    .set_indent_defaults(self.config.insert_spaces, self.config.tab_width);
                self.refresh_language_defaults();
                self.ensure_caret_visible();
            }
            (Setting::MaxTabs, NumberValue::Integer(value)) => {
                self.config.max_tabs =
                    Some(usize::try_from(value).expect("标签数上限已限定在 0–99"));
            }
            // 加深后查找新增的层；减少层数不移除已列出的仓库。
            (Setting::GitScanDepth, NumberValue::Integer(value)) => {
                self.config.repository_scan_depth =
                    Some(usize::try_from(value).expect("查找层数已限定在 1–8"));
                self.git_scan_repositories();
            }
            (Setting::GitInlineBlameHoverDelay, NumberValue::Integer(value)) => {
                self.config.git_inline_blame_hover_delay = Some(value);
            }
            (Setting::LspInitializeTimeout, NumberValue::Integer(value)) => {
                self.config.lsp_initialize_timeout = Some(value);
            }
            (Setting::AiTimeout, NumberValue::Integer(value)) => {
                self.config.ai_timeout = Some(value);
            }
            _ => unreachable!("写回时的数值形式应与读取时一致：{setting:?} {value:?}"),
        }
    }
}
