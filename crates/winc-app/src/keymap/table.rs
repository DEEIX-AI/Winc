//! 键位表中的一条绑定。

use super::*;

/// 一条绑定：在 `when` 范围内按下该键（或该组合键）执行 `action`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    /// 要执行的命令。
    pub action: Action,
    /// 第一段按键。
    pub first: Stroke,
    /// 组合键的第二段；单按即可触发时为 `None`。
    pub second: Option<Stroke>,
    /// 生效范围。
    pub when: When,
}

impl Binding {
    /// 是否为连按两下同一个修饰键（如连按两下 Shift）。单按修饰键不发送给终端里的程序，这类
    /// 绑定在终端中不与程序争用按键。
    pub fn double_tap(&self) -> bool {
        self.first.key == KeyCode::Tap && self.second == Some(self.first)
    }

    /// 焦点在终端里时是否执行这条绑定，不考虑终端专用的绑定占用同一个键（见 [`lookup_allowed`]）。
    ///
    /// 终端专用的绑定和在所有区域生效的绑定执行；全局绑定只在按键不交给终端里的程序、且命令作用
    /// 于终端时执行。鼠标的侧键不交给程序。
    ///
    /// 运行、停止配置用带修饰键的功能键（`Ctrl+F5`、`Shift+F10` 等）时同样执行：终端里的程序
    /// 很少用这类键，在终端里看输出时也要能重新运行。用 `Ctrl` 加字母的（macOS 上 IDEA 方案的
    /// `Ctrl+R`）仍交给程序，不占用 shell 的历史搜索。
    pub fn runs_in_terminal(&self) -> bool {
        let side = matches!(self.first.key, KeyCode::MouseBack | KeyCode::MouseForward);
        let run = matches!(
            self.action,
            Action::RunConfiguration | Action::StopConfiguration
        ) && matches!(self.first.key, KeyCode::F(_))
            && self.first.mods != Mods::NONE;
        self.when.covers(Context::Terminal)
            && (self.when != When::Global
                || (self.double_tap() || side || run || kept_from_terminal(self.first.mods))
                    && self.action.reaches_terminal())
    }

    /// 改由绑定 `new` 使用同一个键时，这条绑定是否让出该键：两者抢同一个键，且这条绑定会在 `new`
    /// 生效的区域里挡住它。
    ///
    /// 终端专用的绑定只在终端里生效，并在终端里优先于其他范围的同一个键（见 [`lookup_allowed`]）。
    /// 因此终端专用的绑定与其他范围的绑定互不让出：焦点在终端里时执行终端专用的绑定，在终端以外
    /// 执行其他范围的绑定。
    pub fn yields_to(&self, new: &Binding) -> bool {
        let clash = clashes((self.first, self.second), (new.first, new.second));
        clash
            && match (self.when == When::Terminal, new.when == When::Terminal) {
                (true, true) => true,
                (false, false) => self.when.overlaps(new.when),
                _ => false,
            }
    }

    /// 返回绑定在 `os` 上的显示文字；两段组合键的两段之间用空格连接。
    pub fn label(&self, os: Os) -> String {
        match self.second {
            // 连按两下同一个修饰键：macOS 上写作 `⇧⇧`，其他系统上写作 `Shift Shift`。
            Some(second) if os == Os::Mac && self.first.key == KeyCode::Tap => {
                self.first.label(os) + &second.label(os)
            }
            Some(second) => format!("{} {}", self.first.label(os), second.label(os)),
            None => self.first.label(os),
        }
    }
}
