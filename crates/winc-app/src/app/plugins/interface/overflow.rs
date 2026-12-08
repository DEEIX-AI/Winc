//! 插件工具栏放不下的按钮：排布时收进最左端的「更多」按钮，点击它弹出列出这些按钮的菜单。

use cpui_render::Rect;

use super::*;
use crate::app::input::context_menu::{MenuButton, MenuTarget, menu_below};
use crate::theme::{BUTTON, TAB_GAP};

/// 工具栏「更多」按钮在按钮区域中使用的序号，不与任何按钮的序号相同。
pub(crate) const MORE_BUTTON: usize = usize::MAX;

/// 菜单中按钮图标的边长（逻辑像素）。
const MENU_ICON_EDGE: f32 = 12.0;

/// 工具栏按钮的排布：显示的按钮及其区域，「更多」按钮的区域以 [`MORE_BUTTON`] 为序号，
/// 以及收进「更多」菜单的按钮。
#[derive(Debug, Default, PartialEq)]
pub(super) struct ToolbarPlacement {
    pub(super) rects: Vec<(Rect, usize)>,
    pub(super) folded: Vec<usize>,
}

/// 在 `area` 中从右向左按顺序排布工具栏按钮 `buttons`（序号与宽度），按钮高 `height`。
///
/// 全部按钮不超过 [`BAR_BUTTONS`] 个且放得下时依次排布。否则在右侧依次放下至多
/// [`BAR_BUTTONS`] 个按钮，遇到第一个放不下的按钮即停止，左侧留出「更多」按钮，其余按钮收进
/// 「更多」菜单。按钮只从左端收起，因此宽度变化时右侧已显示的按钮位置不变。
pub(super) fn place_toolbar(area: Rect, height: f32, buttons: &[(usize, f32)]) -> ToolbarPlacement {
    let mut placement = ToolbarPlacement::default();
    if height <= 0.0 || buttons.is_empty() {
        return placement;
    }
    let total: f32 = buttons
        .iter()
        .map(|&(_, width)| width + TAB_GAP)
        .sum::<f32>()
        - TAB_GAP;
    let fits = buttons.len() <= BAR_BUTTONS && total <= area.w;
    let y = area.y + (area.h - height) / 2.0;
    let mut right = area.right();
    let mut room = if fits {
        area.w + TAB_GAP
    } else {
        area.w - BUTTON
    };
    let mut shown = 0;
    for &(index, width) in buttons {
        if shown == BAR_BUTTONS || room < width + TAB_GAP {
            break;
        }
        placement
            .rects
            .push((Rect::new(right - width, y, width, height), index));
        right -= width + TAB_GAP;
        room -= width + TAB_GAP;
        shown += 1;
    }
    if shown < buttons.len() && area.w >= BUTTON {
        placement
            .rects
            .push((Rect::new(right - BUTTON, y, BUTTON, height), MORE_BUTTON));
        placement.folded = buttons[shown..].iter().map(|&(index, _)| index).collect();
    }
    placement
}

impl App {
    /// 返回收进工具栏「更多」菜单的按钮在工具栏按钮中的序号。
    pub(in crate::app) fn folded_plugin_buttons(&self) -> &[usize] {
        if self.showing_background_pane() {
            return &[];
        }
        self.plugins
            .as_ref()
            .map_or(&[], |plugins| plugins.interface.toolbar_folded.as_slice())
    }

    /// 在工具栏「更多」按钮下方弹出列出收起按钮的菜单。
    pub(in crate::app) fn open_plugin_overflow_menu(&mut self) {
        let rects = self.plugin_button_rects(ButtonLocation::Toolbar);
        let Some(&(rect, _)) = rects.iter().find(|&&(_, index)| index == MORE_BUTTON) else {
            return;
        };
        self.open_button_menu(
            MenuButton::PluginOverflow,
            MenuTarget::PluginOverflow,
            menu_below(rect),
        );
    }

    /// 返回工具栏「更多」菜单的各项：每个收起的按钮一项，顺序与工具栏相同。
    pub(in crate::app) fn plugin_overflow_menu_entries(&self) -> Vec<MenuEntry> {
        (self.folded_plugin_buttons().iter())
            .map(|&index| MenuEntry::Item(MenuCommand::PluginButton(index), true))
            .collect()
    }

    /// 返回工具栏第 `index` 个按钮的标题，按钮已不显示时为空串。
    pub(in crate::app) fn plugin_button_title(&self, index: usize) -> &str {
        (self.visible_plugin_buttons(ButtonLocation::Toolbar).iter())
            .find(|button| button.index == index)
            .map_or("", |button| button.title.as_str())
    }

    /// 工具栏第 `index` 个按钮是否有已读取的图标，可在菜单中显示。
    pub(in crate::app) fn plugin_button_has_icon(&self, index: usize) -> bool {
        (self.visible_plugin_buttons(ButtonLocation::Toolbar).iter())
            .any(|button| button.index == index && button.pixels.is_some())
    }

    /// 在 `slot`（菜单项的图标位）中居中绘制工具栏第 `index` 个按钮的图标，颜色与菜单中的其他
    /// 图标相同。
    pub(crate) fn draw_plugin_button_icon(
        &self,
        frame: &mut cpui_render::Frame<'_>,
        index: usize,
        slot: Rect,
        clip: Rect,
    ) {
        let Some(pixels) = (self.visible_plugin_buttons(ButtonLocation::Toolbar).iter())
            .find(|button| button.index == index)
            .and_then(|button| button.pixels.as_ref())
        else {
            return;
        };
        let pixels = &pixels[0];
        let scale = MENU_ICON_EDGE / pixels.width.max(pixels.height).max(1) as f32;
        let (w, h) = (pixels.width as f32 * scale, pixels.height as f32 * scale);
        let x = slot.x + (slot.w - w) / 2.0;
        let y = slot.y + (slot.h - h) / 2.0;
        let icon = Rect::new(x, y, w, h);
        frame.pixels_scaled(icon, pixels.width, pixels.height, &pixels.rgba, clip);
    }
}
