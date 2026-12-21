//! Winc AI panel interaction and window context.

use ::winc_ai::{Message, history::Thread};

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};

#[test]
fn conversation_picker_and_new_windows_keep_the_selected_thread() {
    let dir = sample_folder("winc-ai-conversations");
    let mut app = blank_app(false);
    app.store.state_path = Some(dir.join("state.json"));
    let mut thread = Thread::new("test-model").unwrap();
    thread.push(Message::user("Explain the project"));
    thread.push(Message::assistant("Project overview"));
    thread.save(app.winc_ai_store().unwrap()).unwrap();

    app.show_winc_ai();
    let empty = app.winc_ai_parts();
    assert_eq!(empty.body.h, 0.0);
    paint(&mut app);
    click(&mut app, (empty.new.x + 14.0, empty.new.y + 14.0));
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert!(matches!(menu.target, MenuTarget::WincAiConversations));
    assert!(menu.entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Item(MenuCommand::OpenWincAiConversation(0), true)
    )));
    let label = app.menu_label(MenuCommand::OpenWincAiConversation(0));
    assert_eq!(label.title, "Explain the project");
    assert!(label.subtitle.unwrap().contains("test-model"));
    app.run_menu_command(MenuCommand::OpenWincAiConversation(0));
    assert!(app.winc_ai_parts().input.h < empty.input.h);
    assert_eq!(app.winc_ai.messages().len(), 2);

    let mut restored = blank_app(false);
    restored.store.state_path = Some(dir.join("state.json"));
    restored.state = State::load_from(restored.store.state_path.as_deref().unwrap());
    restored.frame.bench = Bench::off();
    restored.restore_winc_ai();
    assert!(restored.winc_ai_shown());
    assert_eq!(restored.winc_ai.messages(), app.winc_ai.messages());
    assert!(
        State::load_from(restored.store.state_path.as_deref().unwrap())
            .ai_panel
            .unwrap()
            .visible
    );

    app.toggle_right_panel();
    assert!(!app.winc_ai_shown());
    let mut window = blank_app(false);
    window.inherit_winc_ai(app.winc_ai_context());
    assert!(!window.winc_ai_shown());
    assert_eq!(window.winc_ai.messages().len(), 2);
    app.toggle_right_panel();
    window.inherit_winc_ai(app.winc_ai_context());
    assert!(window.winc_ai_shown());
    assert_eq!(window.winc_ai.messages(), app.winc_ai.messages());
    window.skip_setup_for_new_window();
    assert!(!window.setup_shown());

    paint(&mut app);
    let plus = app.winc_ai_parts().new;
    click(&mut app, (plus.x + 14.0, plus.y + 14.0));
    app.run_menu_command(MenuCommand::NewWincAiConversation);
    assert!(app.winc_ai.messages().is_empty());
    assert_eq!(app.winc_ai_parts().body.h, 0.0);
    assert_eq!(window.winc_ai.messages().len(), 2);
    drop((app, window, restored));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unavailable_provider_credentials_preserve_the_draft() {
    let dir = sample_folder("winc-ai-missing-credentials");
    let mut app = blank_app(false);
    app.store.state_path = Some(dir.join("state.json"));
    app.config.ai_model = Some("test-model".into());
    app.config.ai_keychain_api_key = true;
    app.show_winc_ai();
    app.winc_ai
        .composer
        .textarea
        .field
        .set_text("Keep this draft");
    app.send_winc_ai();
    assert!(app.winc_ai.error.is_some());
    assert!(app.winc_ai.thread.is_none());
    assert_eq!(
        app.winc_ai.composer.textarea.field.text(),
        "Keep this draft"
    );
    assert!(!app.winc_ai.busy());
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ai_header_settings_store_values_in_credentials() {
    let dir = sample_folder("winc-ai-header-credentials");
    let config_path = dir.join("config.json");
    let mut app = blank_app(false);
    app.store.config_path = Some(config_path.clone());
    app.config.ai_model = Some("test-model".into());
    app.settings_start_editing(Setting::AddAiHeader);
    app.settings
        .editing
        .as_mut()
        .unwrap()
        .1
        .set_text("X-Winc-Test-Token: private-token");
    app.settings_commit_field();
    let (saved, _) = Config::load_from(&config_path);
    assert_eq!(saved.ai_keychain_headers, ["X-Winc-Test-Token"]);
    assert!(saved.ai_headers.is_empty());
    assert!(
        !std::fs::read_to_string(&config_path)
            .unwrap()
            .contains("private-token")
    );
    let endpoint = crate::web::ai::resolve_endpoint(&app.config)
        .unwrap()
        .unwrap();
    assert_eq!(endpoint.headers["X-Winc-Test-Token"], "private-token");
    app.config.ai_base_url = Some("https://other.example/v1".into());
    assert!(crate::web::ai::resolve_endpoint(&app.config).is_err());
    app.config.ai_base_url = None;

    app.settings_reset(Setting::AiHeader("X-Winc-Test-Token"));
    assert!(app.config.ai_keychain_headers.is_empty());
    assert!(crate::credentials::find_ai_header(&app.config, "X-Winc-Test-Token").is_none());
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ai_api_keys_are_resolved_from_credentials_and_can_be_reset() {
    let dir = sample_folder("winc-ai-api-key");
    let config_path = dir.join("config.json");
    let mut app = blank_app(false);
    app.store.config_path = Some(config_path.clone());
    app.config.ai_model = Some("test-model".into());
    app.settings_start_editing(Setting::AiApiKey);
    app.settings
        .editing
        .as_mut()
        .unwrap()
        .1
        .set_text("private-api-key");
    app.settings_commit_field();
    assert!(app.setting_is_set(Setting::AiApiKey));
    assert!(app.config.ai_api_key.is_none());
    assert_eq!(
        crate::web::ai::resolve_endpoint(&app.config)
            .unwrap()
            .unwrap()
            .api_key
            .as_deref(),
        Some("private-api-key")
    );
    app.config.ai_base_url = Some("https://other.example/v1".into());
    assert!(crate::web::ai::resolve_endpoint(&app.config).is_err());
    app.config.ai_base_url = Some("https://api.openai.com/v1/".into());
    assert_eq!(
        crate::web::ai::resolve_endpoint(&app.config)
            .unwrap()
            .unwrap()
            .api_key
            .as_deref(),
        Some("private-api-key")
    );
    if let Ok(config) = std::fs::read_to_string(&config_path) {
        assert!(!config.contains("private-api-key"));
    }
    app.settings_reset(Setting::AiApiKey);
    assert!(!app.setting_is_set(Setting::AiApiKey));
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}
