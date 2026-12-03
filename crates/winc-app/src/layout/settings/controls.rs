//! 设置各行控件的几何：控件在行中的位置、步进器的各部分、主题缩略图。

use super::*;

impl Setting {
    /// 是否为填写的文本（程序路径、列表、接口地址、模型名、密钥）：没有可选的菜单，始终绘制为
    /// 输入框。
    pub fn is_text_field(self) -> bool {
        matches!(
            self,
            Setting::GitPath | Setting::LatexPath | Setting::EditorRulers | Setting::FilesExclude
        ) || self.is_ai_text()
    }

    /// 是否为调用模型的一项文本设置：接口地址、模型名或密钥。
    pub fn is_ai_text(self) -> bool {
        matches!(
            self,
            Setting::AiBaseUrl | Setting::AiModel | Setting::AiApiKey
        )
    }
}

/// 设置项右边的控件种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingControl {
    /// 字体名输入框。
    Font,
    /// 加减数值。
    Stepper,
    /// 外观（跟随系统、浅色、深色）的缩略图，在名称右边。
    Themes,
    /// 一排主题缩略图，在名称下面。
    ThemeList,
    /// 开关。
    Switch,
    /// 格式化工具、默认 shell：点击后弹出菜单的值；选择「自定义命令…」时换成比字体名输入框
    /// 更宽的输入框。
    Command,
    /// 组下方的文字按钮（「添加语言…」）。
    Action,
    /// 点击后弹出菜单的值，显示当前选择（如「语言」「排除的语言」）。
    Choice,
    /// 「快捷键」页的搜索框；不按设置行排列，整页单独布局（[`KeysLayout`]）。
    Search,
    /// 「关于」页顶部的产品信息：图标、名称和版本号，水平居中，没有左侧的名称；点击版本号复制
    /// （见 [`ProductParts`]）。
    Product,
    /// 只读的主题配色预览。
    Preview,
    /// 右侧一段链接文字，后跟外链箭头；点击后在浏览器中打开。
    Link,
    /// 右侧的按钮（「检查更新」）。
    Button,
}

/// 返回字体输入框 `control` 右端下拉按钮的位置。
pub(crate) fn font_menu_button(control: Rect) -> Rect {
    const WIDTH: f32 = 26.0;
    Rect::new(control.right() - WIDTH, control.y, WIDTH, control.h)
}

/// 返回模式分段控件的宽度：各段加上段间距和底槽的内边距。
pub(super) fn segmented_width() -> f32 {
    let n = SETTINGS_SEGMENT_W.len() as f32;
    let w: f32 = SETTINGS_SEGMENT_W.iter().sum();
    w + (n - 1.0) * SEGMENT_SPACING + 4.0
}

/// 返回一行中控件的位置：靠右、垂直居中；主题缩略图占满控件区的高度。
pub(super) fn control_rect(setting: Setting, row: Rect, editing: bool) -> Rect {
    let (w, h) = match setting.control() {
        // 整行都可点击。
        SettingControl::Action | SettingControl::Search => return row,
        // 与「外观」页同一组的模式分段控件同宽。
        SettingControl::Font => (segmented_width(), SETTINGS_CONTROL_H),
        SettingControl::Choice if setting == Setting::Language => {
            (segmented_width(), SETTINGS_CONTROL_H)
        }
        // 格式化命令带参数，编辑时换成更宽的输入框；其余命令编辑时宽度不变。
        SettingControl::Command
            if editing
                && matches!(
                    setting,
                    Setting::FormatCommand(_) | Setting::FixCommand(_) | Setting::LspCommand(_)
                ) =>
        {
            (SETTINGS_COMMAND_W, SETTINGS_CONTROL_H)
        }
        SettingControl::Command | SettingControl::Choice | SettingControl::Link => {
            (SETTINGS_CHOICE_W, SETTINGS_CONTROL_H)
        }
        // 产品信息铺满整行。
        SettingControl::Product | SettingControl::Preview => return row,
        SettingControl::Button => (SETTINGS_BUTTON_W, SETTINGS_CONTROL_H),
        SettingControl::Switch => (SETTINGS_SWITCH_W, SETTINGS_SWITCH_H),
        SettingControl::Stepper => (SETTINGS_STEP_W * 2.0 + SETTINGS_VALUE_W, SETTINGS_CONTROL_H),
        // 没有名称（组标题就是名称），缩略图排满整行。
        SettingControl::ThemeList => {
            return row.inset(SETTINGS_INSET, THEME_GRID_PAD);
        }
        SettingControl::Themes => (segmented_width(), SETTINGS_CONTROL_H),
    };
    // 控件宽度不超过行宽减去左右内边距，并给左侧名称至少留出 80 像素。
    let w = w.min((row.w - SETTINGS_INSET * 2.0 - 80.0).max(0.0));
    // 可见内容的右缘对齐组内分隔线的右端：文字、图标类控件的底色向外多出内边距。
    let pad = match setting.control() {
        SettingControl::Choice | SettingControl::Link | SettingControl::Stepper => {
            SETTINGS_GLYPH_PAD
        }
        SettingControl::Font | SettingControl::Command if !editing => SETTINGS_GLYPH_PAD,
        _ => 0.0,
    };
    Rect::new(
        row.right() - SETTINGS_INSET + pad - w,
        row.y + (row.h - h) / 2.0,
        w,
        h,
    )
}

/// 加减控件：左右两个按钮，中间是数值。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepperParts {
    /// 左侧的减号按钮。
    pub minus: Rect,
    /// 中间显示数值的区域。
    pub value: Rect,
    /// 右侧的加号按钮。
    pub plus: Rect,
}

impl StepperParts {
    /// 根据控件的矩形 `control` 计算减号、数值和加号的位置。
    pub fn new(control: Rect) -> StepperParts {
        let minus = Rect::new(control.x, control.y, SETTINGS_STEP_W, control.h);
        let plus = Rect::new(
            control.right() - SETTINGS_STEP_W,
            control.y,
            SETTINGS_STEP_W,
            control.h,
        );
        let value = Rect::new(
            minus.right(),
            control.y,
            (plus.x - minus.right()).max(0.0),
            control.h,
        );
        StepperParts { minus, value, plus }
    }
}

/// 主题缩略图每排几张。
///
/// 浅色、深色两组用同一个格子，上下两组的缩略图对齐。
pub const THEME_COLUMNS: usize = 4;
/// 主题缩略图之间横竖的间距（逻辑像素）：留出能分清两张缩略图的缝，同时保证一行
/// 装得下 `THEME_COLUMNS` 张。
pub(super) const THEME_GRID_GAP: f32 = 14.0;
/// 主题缩略图和组上下边的距离（逻辑像素）：与行内控件的 `SETTINGS_INSET` 相仿，组的上沿不贴
/// 住缩略图。
pub(super) const THEME_GRID_PAD: f32 = 14.0;
/// 缩略图下面一行名称的高度（逻辑像素，含与缩略图之间的空）：够放下一行说明文字。
const THEME_NAME_H: f32 = 24.0;

/// 宽 `width` 的格子里一张主题缩略图（连同下方的名称）的宽和高；缩略图是 16∶10。
pub(super) fn theme_tile_size(width: f32) -> (f32, f32) {
    let columns = THEME_COLUMNS as f32;
    let w = ((width - (columns - 1.0) * THEME_GRID_GAP) / columns).floor();
    (w, (w * 0.625).round() + THEME_NAME_H)
}

/// 宽 `width` 的格子排下 `count` 张主题缩略图时整组的高度（逻辑像素），含上下的留白。
pub(super) fn theme_grid_height(count: usize, width: f32) -> f32 {
    let rows = count.div_ceil(THEME_COLUMNS) as f32;
    let tile = theme_tile_size(width);
    rows * tile.1 + (rows - 1.0) * THEME_GRID_GAP + THEME_GRID_PAD * 2.0
}

/// 返回主题一行中 `(x, y)` 处的缩略图。
pub(super) fn theme_part(
    row: &SettingRow,
    themes: &Themes,
    x: f32,
    y: f32,
) -> Option<SettingsPart> {
    let dark = row.setting == Setting::DarkTheme;
    (0..themes.list(dark).len())
        .find(|&i| theme_tile(row.control, i).contains(x, y))
        .map(|i| SettingsPart::NamedTheme(dark, i))
}

/// 返回主题格子 `control` 里第 `index` 张缩略图（从 0 起，连同下方一行名称）占的区域。
pub fn theme_tile(control: Rect, index: usize) -> Rect {
    let (w, h) = theme_tile_size(control.w);
    let col = (index % THEME_COLUMNS) as f32;
    let row = (index / THEME_COLUMNS) as f32;
    Rect::new(
        control.x + col * (w + THEME_GRID_GAP),
        control.y + row * (h + THEME_GRID_GAP),
        w,
        h,
    )
}

/// 返回缩略图本身（不含名称）的区域，位于 `tile` 的上部。
pub fn theme_thumb(tile: Rect) -> Rect {
    Rect::new(tile.x, tile.y, tile.w, tile.h - THEME_NAME_H)
}

/// 返回「模式」分段控件 `control` 里第 `index` 段的区域；底槽四周留 2 像素，相邻两段隔
/// `SEGMENT_SPACING`。
///
/// # Panics
///
/// `index` 不小于 3（即超出 `SETTINGS_SEGMENT_W` 的长度）时 panic。
pub fn theme_segment(control: Rect, index: usize) -> Rect {
    let before: f32 = SETTINGS_SEGMENT_W[..index].iter().sum();
    Rect::new(
        control.x + 2.0 + before + index as f32 * SEGMENT_SPACING,
        control.y + 2.0,
        SETTINGS_SEGMENT_W[index],
        control.h - 4.0,
    )
}

/// 返回一行中说明文字可用的宽度（逻辑像素）：从名称的左缘到控件左侧，留出 16 的间隔。
pub fn description_room(row: Rect, control: Rect) -> f32 {
    (control.x - row.x - SETTINGS_INSET - 16.0).max(0.0)
}

/// 把 `setting` 的说明 `text` 按宽度 `room` 折成多行，最多 [`SETTINGS_DESC_LINES`] 行。
/// 放不下时最后一行是剩下的全部文字，由绘制时在末尾截短。
///
/// 「软件更新」一行下方是单行的更新状态，不折行。
pub fn description_lines<'a>(
    setting: Setting,
    text: &'a str,
    room: f32,
    measure: &mut dyn FnMut(&str) -> f32,
) -> Vec<&'a str> {
    if setting == Setting::Updates {
        return vec![text];
    }
    let mut lines = crate::layout::wrap_text(text, room, measure);
    if lines.len() > SETTINGS_DESC_LINES {
        // 各行都是 `text` 的子串：最后一行从它在 `text` 中的位置一直取到末尾。
        let start = lines[SETTINGS_DESC_LINES - 1].as_ptr() as usize - text.as_ptr() as usize;
        lines.truncate(SETTINGS_DESC_LINES - 1);
        lines.push(&text[start..]);
    }
    lines
}
