//! 插件运行时输入对话框的几何布局。

use super::*;

/// 插件输入对话框的默认宽度（逻辑像素）。
const PLUGIN_INPUT_W: f32 = 580.0;
/// 字段标题列的宽度（逻辑像素）。
const PLUGIN_INPUT_LABEL_W: f32 = 148.0;
/// 路径输入框右侧浏览按钮的宽度（逻辑像素）。
const PLUGIN_INPUT_BROWSE_W: f32 = 72.0;
/// 路径输入框与浏览按钮的间距（逻辑像素）。
const PLUGIN_INPUT_BROWSE_GAP: f32 = 8.0;
/// 副标题行和字段下方说明或错误行的高度（逻辑像素）。
const PLUGIN_INPUT_SUB_H: f32 = 18.0;
/// 对话框一次最多显示的输入字段行数，超出时字段区可滚动。
pub const PLUGIN_INPUT_MAX_VISIBLE: usize = 8;

/// 插件输入对话框中可交互的部件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginInputPart {
    /// 右上角关闭按钮。
    Close,
    /// 第 `usize` 个字段的主控件。
    Field(usize),
    /// 第 `usize` 个路径字段右侧的浏览按钮。
    Browse(usize),
    /// 底部左下角记住勾选框。
    Remember,
    /// 底部取消按钮。
    Cancel,
    /// 底部主按钮（运行或保存）。
    Confirm,
}

/// 单个字段在内容区中的几何信息。
#[derive(Debug, Clone, PartialEq)]
pub struct PluginInputRowLayout {
    /// 整行在滚动后的窗口坐标中的边界。
    pub bounds: Rect,
    /// 左侧标题矩形。
    pub label: Rect,
    /// 右侧主控件矩形。
    pub control: Rect,
    /// 路径字段右侧的浏览按钮矩形。
    pub browse: Option<Rect>,
    /// 控件下方的错误文字矩形。
    pub error: Option<Rect>,
    /// 行下方的说明文字矩形。
    pub description: Option<Rect>,
}

/// 计算单行高度所需的只读描述。
#[derive(Debug, Clone, Copy)]
pub struct PluginInputRowSpec {
    /// 是否显示右侧浏览按钮。
    pub browse: bool,
    /// 是否有说明文字。
    pub has_description: bool,
    /// 是否有校验错误文字。
    pub has_error: bool,
}

/// 插件运行时输入对话框的整套几何。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PluginInputLayout {
    /// 卡片外框。
    pub card: Rect,
    /// 顶部标题矩形。
    pub title: Rect,
    /// 标题下方的插件名副标题矩形。
    pub subtitle: Rect,
    /// 右上角关闭按钮。
    pub close: Rect,
    /// 字段滚动视口。
    pub viewport: Rect,
    /// 字段区内容总高度。
    pub content_height: f32,
    /// 字段区最大可滚动距离。
    pub max_scroll: f32,
    /// 每一行字段的几何（已应用滚动偏移）。
    pub rows: Vec<PluginInputRowLayout>,
    /// 底部记住勾选框区域，无记住项时为 `None`。
    pub remember: Option<Rect>,
    /// 底部取消按钮。
    pub cancel: Rect,
    /// 底部主按钮。
    pub confirm: Rect,
}

impl PluginInputLayout {
    /// 根据窗口矩形、字段行规格、记住项开关和滚动位置计算对话框布局。
    pub fn compute(
        window: Rect,
        specs: &[PluginInputRowSpec],
        can_remember: bool,
        scroll: f32,
    ) -> Self {
        let w = PLUGIN_INPUT_W
            .min(window.w - SETTINGS_MARGIN * 2.0)
            .max(0.0);
        let inner = (w - SETTINGS_PAD * 2.0).max(0.0);
        let x = SETTINGS_PAD;
        let label_w = PLUGIN_INPUT_LABEL_W.min((inner * 0.36).max(80.0));
        let cx = x + label_w + DIALOG_LABEL_GAP;
        let cw = (inner - label_w - DIALOG_LABEL_GAP).max(0.0);

        let header_h = SETTINGS_HEADER + 14.0;
        let close = Rect::new(
            w - 12.0 - BUTTON,
            (SETTINGS_HEADER - BUTTON) / 2.0,
            BUTTON,
            BUTTON,
        );
        let title_w = (close.x - 8.0 - x).max(0.0);
        let title = Rect::new(x, 12.0, title_w, 22.0);
        let subtitle = Rect::new(x, title.bottom() + 2.0, title_w, PLUGIN_INPUT_SUB_H);

        let mut content_y = 0.0f32;
        let mut raw_rows = Vec::with_capacity(specs.len());
        let mut visible_cap_h = 0.0f32;
        for (i, spec) in specs.iter().enumerate() {
            if i > 0 {
                content_y += DIALOG_GAP;
            }
            let row_top = content_y;
            let label = Rect::new(0.0, row_top, label_w, DIALOG_FIELD_H);
            let (control, browse) = if spec.browse && cw > PLUGIN_INPUT_BROWSE_W + 48.0 {
                let field_w = (cw - PLUGIN_INPUT_BROWSE_W - PLUGIN_INPUT_BROWSE_GAP).max(0.0);
                let field = Rect::new(cx - x, row_top, field_w, DIALOG_FIELD_H);
                let button = Rect::new(
                    field.right() + PLUGIN_INPUT_BROWSE_GAP,
                    row_top,
                    PLUGIN_INPUT_BROWSE_W,
                    DIALOG_FIELD_H,
                );
                (field, Some(button))
            } else {
                (Rect::new(cx - x, row_top, cw, DIALOG_FIELD_H), None)
            };
            let mut sub_y = row_top + DIALOG_FIELD_H;
            let error = spec.has_error.then(|| {
                let rect = Rect::new(cx - x, sub_y + 2.0, cw, PLUGIN_INPUT_SUB_H);
                sub_y = rect.bottom();
                rect
            });
            let description = spec.has_description.then(|| {
                let rect = Rect::new(0.0, sub_y + 2.0, inner, PLUGIN_INPUT_SUB_H);
                sub_y = rect.bottom();
                rect
            });
            content_y = sub_y;
            if i < PLUGIN_INPUT_MAX_VISIBLE {
                visible_cap_h = content_y;
            }
            raw_rows.push((
                Rect::new(0.0, row_top, inner, content_y - row_top),
                label,
                control,
                browse,
                error,
                description,
            ));
        }
        let content_height = content_y;
        let footer_top_gap = 16.0;
        let footer_h = footer_top_gap + SETTINGS_CONTROL_H + SETTINGS_PAD;
        let max_card_h = (window.h - SETTINGS_MARGIN * 2.0).max(header_h + footer_h);
        let max_viewport_h = (max_card_h - header_h - 4.0 - footer_h).max(0.0);
        let viewport_h = if specs.len() > PLUGIN_INPUT_MAX_VISIBLE {
            visible_cap_h.min(max_viewport_h)
        } else {
            content_height.min(max_viewport_h)
        };
        let max_scroll = (content_height - viewport_h).max(0.0);
        let scroll = scroll.clamp(0.0, max_scroll);
        let viewport_local = Rect::new(x, header_h + 4.0, inner, viewport_h);

        let footer_y = viewport_local.bottom() + footer_top_gap;
        let confirm = Rect::new(
            x + inner - DIALOG_BUTTON_W,
            footer_y,
            DIALOG_BUTTON_W,
            SETTINGS_CONTROL_H,
        );
        let cancel = Rect::new(
            confirm.x - 8.0 - DIALOG_BUTTON_W,
            footer_y,
            DIALOG_BUTTON_W,
            SETTINGS_CONTROL_H,
        );
        let remember = can_remember.then(|| {
            Rect::new(
                x,
                footer_y,
                (cancel.x - 12.0 - x).max(0.0),
                SETTINGS_CONTROL_H,
            )
        });
        let h = confirm.bottom() + SETTINGS_PAD;

        let room = (window.h - h).max(0.0);
        let (dx, dy) = (
            (window.x + (window.w - w) / 2.0).round(),
            (window.y + room * 0.42).round(),
        );
        let at = |r: Rect| Rect::new(r.x + dx, r.y + dy, r.w, r.h);
        let viewport = at(viewport_local);
        let row_at = |r: Rect| Rect::new(viewport.x + r.x, viewport.y + r.y - scroll, r.w, r.h);
        let rows = raw_rows
            .into_iter()
            .map(
                |(bounds, label, control, browse, error, description)| PluginInputRowLayout {
                    bounds: row_at(bounds),
                    label: row_at(label),
                    control: row_at(control),
                    browse: browse.map(row_at),
                    error: error.map(row_at),
                    description: description.map(row_at),
                },
            )
            .collect();

        Self {
            card: at(Rect::new(0.0, 0.0, w, h)),
            title: at(title),
            subtitle: at(subtitle),
            close: at(close),
            viewport,
            content_height,
            max_scroll,
            rows,
            remember: remember.map(at),
            cancel: at(cancel),
            confirm: at(confirm),
        }
    }

    /// 返回 `(x, y)` 命中的交互部件。
    pub fn part_at(&self, x: f32, y: f32) -> Option<PluginInputPart> {
        if self.close.contains(x, y) {
            return Some(PluginInputPart::Close);
        }
        if self.cancel.contains(x, y) {
            return Some(PluginInputPart::Cancel);
        }
        if self.confirm.contains(x, y) {
            return Some(PluginInputPart::Confirm);
        }
        if self.remember.is_some_and(|rect| rect.contains(x, y)) {
            return Some(PluginInputPart::Remember);
        }
        if self.viewport.contains(x, y) {
            for (index, row) in self.rows.iter().enumerate() {
                if row.browse.is_some_and(|rect| rect.contains(x, y)) {
                    return Some(PluginInputPart::Browse(index));
                }
                if row.control.contains(x, y) {
                    return Some(PluginInputPart::Field(index));
                }
            }
        }
        None
    }
}
