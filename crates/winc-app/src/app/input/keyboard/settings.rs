//! 设置浮层的按键处理。

use super::*;

impl App {
    /// 处理设置浮层打开时的全部按键。
    ///
    /// - 在字体输入框里：`↩` 提交（名字不对时停留在输入框），`Esc` 放弃这次改动（不关闭浮层），
    ///   `Tab` 离开输入框并跳到下一项（名字不对时退回原值），其余交给输入框。
    /// - 不在输入框里：`↑` `↓`（`Tab` / `⇧Tab`）在设置项之间移动，`←` `→` 改值，`↩` 或空格激活，
    ///   `Esc`、`⌘,` 或 `⌘W` 关闭浮层。
    pub(super) fn on_key_settings(&mut self, event: &KeyEvent, base: &str, cmd: bool) {
        let shift = self.pointer.modifiers.shift_key();

        // 修改快捷键时，按键都记作新键。
        if self.settings.key_edit.is_some() {
            let location = event.location;
            if let Some(stroke) =
                self.stroke_of(&event.logical_key, base, event.physical_key, location)
            {
                self.key_edit_stroke(stroke);
            }
            return;
        }

        if self.focus == Focus::KeySearch {
            self.on_key_search_keys(event, base, cmd);
            return;
        }
        if self.focus == Focus::SettingsSearch {
            self.on_key_settings_search(event, base, cmd);
            return;
        }

        if cmd && matches!(base, "," | "w") {
            self.close_settings();
            return;
        }

        if self.focus == Focus::Setting {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => self.settings_commit_field(),
                Key::Named(NamedKey::Escape) => self.settings_cancel_field(),
                Key::Named(NamedKey::Tab) => self.settings_move(!shift),
                // 粘贴通过 `paste` 处理，其他文本操作交给输入框。
                _ if cmd && base == "v" => self.paste(),
                _ => self.on_key_field(event, base, cmd),
            }
            return;
        }

        // 「快捷键」页没有设置行：按键交给页内的搜索框。
        if self.settings.selected.page() == crate::layout::SettingsPage::Keys
            && !self.settings_searching()
        {
            self.focus = Focus::KeySearch;
            self.on_key_search_keys(event, base, cmd);
            return;
        }

        match &event.logical_key {
            Key::Named(NamedKey::Escape) if self.community_open() && !self.settings_searching() => {
                self.close_community_plugins();
            }
            Key::Named(NamedKey::Escape) => self.close_settings(),
            Key::Named(NamedKey::ArrowDown) => self.settings_move(true),
            Key::Named(NamedKey::ArrowUp) => self.settings_move(false),
            Key::Named(NamedKey::Tab) => self.settings_move(!shift),
            Key::Named(NamedKey::ArrowLeft) => self.settings_step(false),
            Key::Named(NamedKey::ArrowRight) => self.settings_step(true),
            Key::Named(NamedKey::Enter | NamedKey::Space) => self.settings_activate(),
            _ if cmd && base == "f" => self.focus_settings_search(),
            // 直接打字即开始搜索：焦点移到搜索框，这个字写进去。
            Key::Character(_) if !cmd && !self.pointer.modifiers.control_key() => {
                self.focus = Focus::SettingsSearch;
                self.on_key_field(event, base, cmd);
            }
            _ => {}
        }
    }

    /// 处理设置分类栏顶部搜索框中的按键：`↓`、`↩`、`Tab` 进入搜索结果，`Esc` 先清空搜索框，
    /// 搜索框为空时关闭设置，其余交给输入框。
    fn on_key_settings_search(&mut self, event: &KeyEvent, base: &str, cmd: bool) {
        match &event.logical_key {
            Key::Named(NamedKey::ArrowDown | NamedKey::Enter | NamedKey::Tab) => {
                self.settings_enter_results();
            }
            Key::Named(NamedKey::Escape) if self.settings.search.text().is_empty() => {
                self.close_settings();
            }
            Key::Named(NamedKey::Escape) => self.edit_field(|f| {
                f.set_text("");
                true
            }),
            _ if cmd && matches!(base, "," | "w") => self.close_settings(),
            _ if cmd && base == "v" => self.paste(),
            _ => self.on_key_field(event, base, cmd),
        }
    }
}
