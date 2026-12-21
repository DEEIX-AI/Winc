//! Store AI provider keys in the operating system's credential store.

use super::*;

impl App {
    pub(in crate::app) fn commit_ai_key(&mut self, value: Option<String>) {
        let Some(key) = value else {
            self.settings_cancel_field();
            return;
        };
        if !crate::credentials::save_ai_key(&self.config, &key) {
            self.settings.error = Some((
                Setting::AiApiKey,
                t!("settings-plugin-secret-unavailable").to_owned(),
            ));
            self.request_redraw();
            return;
        }
        self.settings_cancel_field();
        // Remove a legacy key only after the credential store accepted the new one.
        let legacy = self.config.ai_api_key.take().is_some();
        let reference = !self.config.ai_keychain_api_key;
        self.config.ai_keychain_api_key = true;
        if legacy || reference {
            self.save_config();
        }
        self.refresh_changed_settings();
        self.request_redraw();
    }

    pub(in crate::app) fn clear_ai_key(&mut self) {
        self.settings_cancel_field();
        crate::credentials::forget_ai_key(&self.config);
        let legacy = self.config.ai_api_key.take().is_some();
        let reference = self.config.ai_keychain_api_key;
        self.config.ai_keychain_api_key = false;
        if legacy || reference {
            self.save_config();
        }
        self.refresh_changed_settings();
        self.request_redraw();
    }
}
