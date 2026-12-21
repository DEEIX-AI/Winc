//! 「AI」页的请求头：每个请求头一行，右侧填写值；末尾的「添加请求头…」按「名称: 值」添加。

use super::*;
use winc_layout::kept;

impl App {
    /// Remove a header and its stored credential.
    pub(in crate::app) fn clear_ai_header(&mut self, name: &str) {
        self.settings_cancel_field();
        let stored = self
            .config
            .ai_keychain_headers
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name));
        self.config
            .ai_headers
            .retain(|n, _| !n.eq_ignore_ascii_case(name));
        self.config
            .ai_keychain_headers
            .retain(|n| !n.eq_ignore_ascii_case(name));
        if stored {
            crate::credentials::forget_ai_header(&self.config, name);
        }
        self.save_config();
        self.refresh_ai_header_rows();
        self.refresh_changed_settings();
        self.request_redraw();
    }

    /// Refresh names from both legacy configuration and the credential store.
    pub(in crate::app) fn refresh_ai_header_rows(&mut self) {
        let mut names: Vec<_> = self
            .config
            .ai_keychain_headers
            .iter()
            .chain(self.config.ai_headers.keys())
            .collect();
        names.sort_by_key(|name| name.to_ascii_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        self.settings.listed.ai_headers = names.into_iter().map(|name| kept(name)).collect();
    }

    /// 开始编辑时输入框中的内容：请求头的值；「添加请求头…」为空。
    pub(super) fn ai_header_value(&self, setting: Setting) -> Option<String> {
        match setting {
            Setting::AiHeader(name) => {
                if self
                    .config
                    .ai_keychain_headers
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(name))
                {
                    crate::credentials::find_ai_header(&self.config, name)
                } else {
                    self.config.ai_headers.get(name).cloned()
                }
            }
            _ => None,
        }
    }

    /// 提交请求头一行的值 `value`，清空即移除这一项；「添加请求头…」在第一个冒号处分开名称和
    /// 值，与已有的一项只差大小写时代替该项。
    ///
    /// 无法发送时留在输入框中并说明原因，配置不变。
    pub(super) fn settings_commit_ai_header(&mut self, setting: Setting, value: Option<String>) {
        let (name, value) = match (setting, value) {
            (Setting::AiHeader(name), value) => (name.to_owned(), value),
            (_, None) => return self.settings_cancel_field(),
            (_, Some(line)) => match line.split_once(':') {
                Some((name, value)) => (name.trim().to_owned(), Some(value.trim().to_owned())),
                None => (line, Some(String::new())),
            },
        };
        if let Some(value) = &value
            && !Config::ai_header_valid(&name, value)
        {
            let message = t!("settings-ai-header-invalid").to_owned();
            self.settings.error = Some((setting, message));
            self.request_redraw();
            return;
        }
        if let Some(value) = &value
            && !crate::credentials::save_ai_header(&self.config, &name, value)
        {
            self.settings.error =
                Some((setting, t!("settings-plugin-secret-unavailable").to_owned()));
            self.request_redraw();
            return;
        }
        // An inaccessible credential must never be removed just by leaving its field.
        if value.is_none() && self.settings.editing_original.is_none() {
            return self.settings_cancel_field();
        }
        self.settings_cancel_field();

        let index =
            (self.settings.listed.ai_headers.iter()).position(|&n| n.eq_ignore_ascii_case(&name));
        let removed = value.is_none();
        self.config
            .ai_headers
            .retain(|n, _| !n.eq_ignore_ascii_case(&name));
        self.config
            .ai_keychain_headers
            .retain(|n| !n.eq_ignore_ascii_case(&name));
        if removed {
            crate::credentials::forget_ai_header(&self.config, &name);
        } else {
            self.config.ai_keychain_headers.push(name.clone());
        }
        self.save_config();
        self.refresh_ai_header_rows();
        self.refresh_changed_settings();
        // 移除后选中原位置上的下一行，没有了就选中「添加请求头…」。
        let listed = &self.settings.listed.ai_headers;
        self.settings.selected = if removed {
            (index.and_then(|index| listed.get(index).or(listed.last())))
                .map_or(Setting::AddAiHeader, |&next| Setting::AiHeader(next))
        } else {
            Setting::AiHeader(kept(&name))
        };
        self.settings_scroll_into_view();
        self.request_redraw();
    }
}
