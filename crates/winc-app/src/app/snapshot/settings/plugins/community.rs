//! 社区插件列表解析、状态展示、已安装标记、模块关闭保护与社区插件启用确认测试。

use std::sync::Arc;

use winc_config::plugin::Permission;
use winc_i18n::t;
use winit::event::Ime;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::plugins::{
    CommunityError, CommunityOutcome, CommunityPlugin, MAX_DESCRIPTION_CHARS, MAX_RESPONSE_BYTES,
    PluginCatalog, parse_search_response,
};
use crate::layout::{CommunityView, PluginStarter, Setting};

#[test]
fn community_search_response_parser_validates_and_sanitizes() {
    let long = "a".repeat(MAX_DESCRIPTION_CHARS + 40);
    let body = format!(
        r#"{{
            "items": [
                {{
                    "full_name": "acme/winc-zig",
                    "description": "Zig tools for Winc",
                    "stargazers_count": 42,
                    "pushed_at": "2026-11-20T12:34:56Z",
                    "html_url": "https://github.com/acme/winc-zig",
                    "clone_url": "https://github.com/acme/winc-zig.git"
                }},
                {{
                    "full_name": "minimal/theme",
                    "description": null,
                    "html_url": "https://github.com/minimal/theme",
                    "clone_url": "https://github.com/minimal/theme.git"
                }},
                {{
                    "full_name": "evil/\u0007repo\u001b\nname",
                    "description": "line1\n\tline2\u0000\u001b[31m\u202eend",
                    "stargazers_count": 7,
                    "pushed_at": "invalid-date",
                    "html_url": "https://github.com/evil/repo",
                    "clone_url": "https://github.com/evil/repo.git"
                }},
                {{
                    "full_name": "long/desc",
                    "description": "{long}",
                    "stargazers_count": 1,
                    "pushed_at": "2026-01-02T00:00:00Z",
                    "html_url": "https://github.com/long/desc",
                    "clone_url": "https://github.com/long/desc.git"
                }},
                {{
                    "full_name": "missing/clone",
                    "html_url": "https://github.com/missing/clone"
                }},
                {{
                    "full_name": "bad/url",
                    "html_url": "http://github.com/bad/url",
                    "clone_url": "https://user:token@github.com/bad/url.git"
                }}
            ]
        }}"#
    );
    let parsed = parse_search_response(body.as_bytes()).unwrap();
    assert_eq!(parsed.len(), 4);
    assert_eq!(
        parsed[0],
        CommunityPlugin {
            full_name: "acme/winc-zig".into(),
            description: "Zig tools for Winc".into(),
            stars: 42,
            pushed_at: "2026-11-20".into(),
            html_url: "https://github.com/acme/winc-zig".into(),
            clone_url: "https://github.com/acme/winc-zig.git".into(),
        }
    );
    assert_eq!(parsed[1].full_name, "minimal/theme");
    assert_eq!(parsed[1].description, "");
    assert_eq!(parsed[1].stars, 0);
    assert_eq!(parsed[1].pushed_at, "");

    assert_eq!(parsed[2].full_name, "evil/repo name");
    assert_eq!(parsed[2].description, "line1 line2[31mend");
    assert!(!parsed[2].full_name.chars().any(char::is_control));
    assert!(!parsed[2].description.chars().any(char::is_control));
    assert_eq!(parsed[2].pushed_at, "");

    assert!(parsed[3].description.ends_with('…'));
    assert_eq!(
        parsed[3].description.chars().count(),
        MAX_DESCRIPTION_CHARS + 1
    );

    // 非列表响应必须报错。
    assert!(parse_search_response(b"{}").is_err());
    assert!(parse_search_response(br#"{"items":"not-an-array"}"#).is_err());
    assert!(parse_search_response(b"[]").is_err());
    assert!(parse_search_response(b"{").is_err());

    // 超出 2 MiB 上限的响应体必须拒绝。
    let oversized = vec![b' '; MAX_RESPONSE_BYTES + 1];
    assert!(parse_search_response(&oversized).is_err());
}

const COMMUNITY_SAMPLE: &[u8] = br#"{
    "items": [
        {
            "full_name": "acme/winc-zig",
            "description": "Zig language server, formatter and dark theme for Winc.",
            "stargazers_count": 128,
            "pushed_at": "2026-11-20T09:15:00Z",
            "html_url": "https://github.com/acme/winc-zig",
            "clone_url": "https://github.com/acme/winc-zig.git"
        },
        {
            "full_name": "nord/winc-nord",
            "description": "Arctic color palette and syntax theme.",
            "stargazers_count": 64,
            "pushed_at": "2026-10-05T18:00:00Z",
            "html_url": "https://github.com/nord/winc-nord",
            "clone_url": "https://github.com/nord/winc-nord.git"
        }
    ]
}"#;

#[test]
fn community_list_inline_consent_installed_and_snapshots() {
    let dir = search_folder("settings-plugins-community");
    let root = dir.join("plugins");
    let mut app = app_with(&dir, false);

    // 插件模块关闭时刷新列表不得触发请求或弹出确认框。
    app.refresh_community_plugins();
    assert!(app.plugins.is_none());
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.community_fetch_count_for_test(), 0);

    app.config.plugins_enabled = Some(true);
    manifest(
        &root,
        "acme.zig",
        r#"{"id":"acme.zig","name":"Zig Tools","version":"1.0.0","winc":">=0.2.0"}"#,
    );
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app.state.set_plugin_source(
        "acme.zig",
        "https://github.com/acme/winc-zig.git",
        "0123456789abcdef",
        None,
    );
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    assert_eq!(app.community_fetch_count_for_test(), 0);
    assert!(app.overlays.alert.is_none());
    assert!(matches!(
        app.settings.listed.community,
        CommunityView::NotLoaded
    ));
    assert!(app.settings_layout().row(Setting::CommunityLoad).is_some());
    shoot_if_asked(&mut app, "settings-plugins-community-load");

    // 确认前不得请求列表，取消后保留加载入口。
    click_part(&mut app, SettingsPart::Action(Setting::CommunityLoad));
    assert!(app.overlays.alert.is_some());
    assert_eq!(app.community_fetch_count_for_test(), 0);
    shoot_if_asked(&mut app, "settings-plugins-community-network-consent");
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.community_fetch_count_for_test(), 0);
    assert!(app.settings_layout().row(Setting::CommunityLoad).is_some());

    click_part(&mut app, SettingsPart::Action(Setting::CommunityLoad));
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.overlays.alert.is_none());
    assert!(app.community_loading());
    assert_eq!(app.community_fetch_count_for_test(), 1);
    assert!(matches!(
        app.settings.listed.community,
        CommunityView::Loading
    ));

    app.load_community_body_for_test(COMMUNITY_SAMPLE);
    assert!(!app.community_loading());
    // 从仓库根目录安装过的条目显示插件名称，仓库全名移到星标之前。
    let rows = |app: &App| match &app.settings.listed.community {
        CommunityView::Loaded(rows) => rows.clone(),
        _ => Vec::new(),
    };
    let listed = rows(&app);
    assert_eq!(listed[0].title, "Zig Tools");
    assert_eq!(listed[0].installed, Some(0));
    assert!(listed[0].meta.starts_with("acme/winc-zig · "));
    assert_eq!(listed[1].title, "nord/winc-nord");
    assert_eq!(listed[1].installed, None);
    assert!(!listed[1].meta.contains("nord/winc-nord"));
    assert_eq!(
        app.community_plugin_menu_entries(0),
        vec![
            MenuEntry::Item(MenuCommand::InstallCommunityPlugin, false),
            MenuEntry::Item(MenuCommand::OpenCommunityPluginUrl, true),
            MenuEntry::Item(MenuCommand::ViewCommunityReadme, true),
            MenuEntry::Item(MenuCommand::ViewCommunityOverview, true),
        ]
    );
    assert_eq!(
        app.community_plugin_menu_entries(1),
        vec![
            MenuEntry::Item(MenuCommand::InstallCommunityPlugin, true),
            MenuEntry::Item(MenuCommand::OpenCommunityPluginUrl, true),
            MenuEntry::Item(MenuCommand::ViewCommunityReadme, true),
            MenuEntry::Item(MenuCommand::ViewCommunityOverview, true),
        ]
    );
    let layout = app.settings_layout();
    assert!(layout.row(Setting::Plugin(0)).is_some());
    assert!(layout.row(Setting::CommunityLoad).is_none());
    assert!(layout.row(Setting::CommunityRefresh).is_some());
    assert!(layout.row(Setting::CommunityPlugin(0)).is_some());
    assert!(layout.row(Setting::CommunityPlugin(1)).is_some());
    paint(&mut app);
    shoot_if_asked(&mut app, "settings-plugins-community-list");

    // 已安装条目触发安装时不会打开 Git 安装对话框。
    app.install_community_plugin(0);
    assert!(app.overlays.form_dialog.is_none());

    // 已安装条目的按钮打开插件设置页，有可用更新时改为更新。
    click_part(&mut app, SettingsPart::Action(Setting::CommunityPlugin(0)));
    assert_eq!(app.settings.listed.plugin_page, Some(0));
    assert!(app.overlays.form_dialog.is_none());
    app.close_plugin_settings();
    assert!(!rows(&app)[0].update);
    app.state
        .record_plugin_update("acme.zig", Ok("89abcdef0123456789abcdef0123456789abcdef"));
    app.refresh_plugins();
    assert!(rows(&app)[0].update);
    assert!(!rows(&app)[1].update);

    // 离开插件页后重新进入时沿用内存缓存，手动刷新再次请求。
    app.settings_show_page(SettingsPage::Editor);
    assert!(
        app.settings_layout()
            .row(Setting::CommunityPlugin(0))
            .is_none()
    );
    app.settings_show_page(SettingsPage::Plugins);
    assert!(
        app.settings_layout()
            .row(Setting::CommunityPlugin(0))
            .is_some()
    );
    assert_eq!(app.community_fetch_count_for_test(), 1);
    click_part(&mut app, SettingsPart::Action(Setting::CommunityRefresh));
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.community_fetch_count_for_test(), 2);

    app.fail_community_for_test(CommunityError::RateLimited {
        without_token: false,
    });
    let CommunityView::Error(message) = &app.settings.listed.community else {
        panic!("expected error view");
    };
    assert_eq!(message, t!("settings-plugin-community-rate-limited"));
    assert!(app.settings_layout().row(Setting::CommunityRetry).is_some());
    shoot_if_asked(&mut app, "settings-plugins-community-error");

    app.refresh_community_plugins();
    app.fail_community_for_test(CommunityError::RateLimited {
        without_token: true,
    });
    assert_eq!(
        app.settings.listed.community,
        CommunityView::Error(t!("settings-plugin-community-rate-limited-hint").to_owned())
    );
    app.refresh_community_plugins();
    app.fail_community_for_test(CommunityError::Offline);
    assert_eq!(
        app.settings.listed.community,
        CommunityView::Error(t!("settings-plugin-community-offline").to_owned())
    );
    app.refresh_community_plugins();
    let pending = app.community_fetch_count_for_test();
    app.settings_toggle(Setting::PluginsModule);
    app.community_plugins_loaded(pending, CommunityOutcome::Failed(CommunityError::Offline));
    assert!(app.plugins.is_none());
    assert!(matches!(
        app.settings.listed.community,
        CommunityView::NotLoaded
    ));
    assert!(
        app.settings_layout()
            .row(Setting::CommunityRefresh)
            .is_none()
    );

    delete_for_test(&dir).unwrap();
}

#[test]
fn plugins_page_filters_installed_and_community_rows() {
    let dir = search_folder("settings-plugins-filter");
    let root = dir.join("plugins");
    manifest(
        &root,
        "forge.zig",
        r#"{"id":"forge.zig","name":"Forge Helpers","version":"1.0.0","winc":">=0.2.0",
            "description":"Build formatter"}"#,
    );
    manifest(
        &root,
        "palette",
        r#"{"id":"palette","name":"Nord Theme","version":"1.0.0","winc":">=0.2.0"}"#,
    );
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    app.load_community_body_for_test(COMMUNITY_SAMPLE);
    let installed = [Setting::Plugin(0), Setting::Plugin(1)];
    let community = [Setting::CommunityPlugin(0), Setting::CommunityPlugin(1)];
    let rows = [installed[0], installed[1], community[0], community[1]];
    let visible = |app: &App| {
        let layout = app.settings_layout();
        rows.into_iter()
            .filter(|setting| layout.row(*setting).is_some())
            .collect::<Vec<_>>()
    };
    assert_eq!(visible(&app), rows);
    let installed_heading = |app: &App, shown: Option<usize>| {
        let label = match shown {
            None => t!("settings-plugin-installed-count", count = 2),
            Some(shown) => t!(
                "settings-plugin-installed-filtered",
                shown = shown,
                total = 2
            ),
        };
        app.settings_layout()
            .headings
            .iter()
            .any(|(_, heading)| heading.as_ref() == label)
    };
    assert!(installed_heading(&app, None));
    click_part(&mut app, SettingsPart::PluginSearch);
    assert_eq!(app.focus, Focus::PluginSearch);
    assert!(app.settings_named_key(NamedKey::Tab));
    assert_eq!(app.settings.selected, Setting::InstallPlugin);
    assert!(app.settings_named_key(NamedKey::ArrowDown));
    assert_eq!(app.settings.selected, installed[0]);
    assert!(app.settings_named_key(NamedKey::ArrowUp));
    assert_eq!(app.settings.selected, Setting::InstallPlugin);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.settings_named_key(NamedKey::Tab));
    assert_eq!(app.focus, Focus::PluginSearch);
    app.pointer.modifiers = ModifiersState::empty();

    for (query, index) in [("ZiG", 0), ("ForMaTtEr", 0), ("nOrD", 1)] {
        app.on_ime(Ime::Commit(query.into()));
        assert_eq!(visible(&app), [installed[index], community[index]]);
        assert!(installed_heading(&app, Some(1)));
        assert!(!app.settings_layout().searching);
        assert!(app.settings.search.text().is_empty());
        if query == "ZiG" {
            shoot_if_asked(&mut app, "settings-plugins-filter");
        }
        assert!(app.settings_named_key(NamedKey::Escape));
        assert!(app.settings.open);
        assert_eq!(app.focus, Focus::PluginSearch);
        assert_eq!(visible(&app), rows);
    }

    app.on_ime(Ime::Commit("no-such-plugin".into()));
    let layout = app.settings_layout();
    assert!(visible(&app).is_empty());
    assert!(installed_heading(&app, Some(0)));
    assert!(layout.row(Setting::PluginsEmpty).is_some());
    assert!(layout.row(Setting::CommunityStatus).is_some());
    assert!(layout.row(Setting::PluginCheckUpdates).is_some());
    assert!(layout.row(Setting::GithubToken).is_some());
    shoot_if_asked(&mut app, "settings-plugins-filter-empty");

    click_part(&mut app, SettingsPart::SearchField);
    app.on_ime(Ime::Commit("Nord Theme".into()));
    let layout = app.settings_layout();
    assert!(layout.searching);
    assert!(layout.row(Setting::Plugin(1)).is_some());
    delete_for_test(&dir).unwrap();
}

#[test]
fn community_plugin_consent_modal_lifecycle_and_snapshots() {
    let dir = search_folder("settings-plugins-consent");
    let root = dir.join("plugins");
    let dev = dir.join("dev");
    manifest(
        &root,
        "acme.theme",
        r#"{
            "id":"acme.theme","name":"Nord Theme","version":"1.0.0","winc":">=0.2.0",
            "description":"A community theme without permissions"
        }"#,
    );
    manifest(
        &root,
        "acme.tools",
        r#"{
            "id":"acme.tools","name":"Zig Tools","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process", {"kind":"process","command":"zls"}]
        }"#,
    );
    manifest(
        &dev,
        "acme.dev",
        r#"{
            "id":"acme.dev","name":"Local Dev","version":"1.0.0","winc":">=0.2.0"
        }"#,
    );

    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.state.set_plugin_source(
        "acme.theme",
        "https://github.com/acme/nord-theme.git",
        "1111111111111111",
        None,
    );
    app.state.set_plugin_source(
        "acme.tools",
        "https://github.com/acme/zig-tools.git",
        "2222222222222222",
        None,
    );
    let dev_folder = dev.join("acme.dev");
    let reload = |app: &mut App| {
        app.receive_plugins(Some(Arc::new(PluginCatalog::load(
            root.clone(),
            std::slice::from_ref(&dev_folder),
            || true,
        ))));
    };
    reload(&mut app);
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);

    // 排序按 id：0 = acme.dev，1 = acme.theme，2 = acme.tools。
    assert_eq!(app.plugin_row(0).unwrap().0, "Local Dev");
    assert_eq!(app.plugin_row(1).unwrap().0, "Nord Theme");
    assert_eq!(app.plugin_row(2).unwrap().0, "Zig Tools");

    // 开发插件无权限时不弹出社区插件确认对话框，直接开启。
    app.settings_toggle(Setting::Plugin(0));
    assert!(app.overlays.alert.is_none());
    assert!(app.plugin_on(0));

    // 启动程序的社区插件开启时弹出应用内确认框，列出来源和程序，未勾选前主按钮禁用且忽略回车。
    let declared = vec![Permission::Process, Permission::Program("zls".into())];
    app.settings_toggle(Setting::Plugin(2));
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.suppression.is_some());
    assert!(alert.require_checked);
    assert!(!alert.checked);
    assert!(!alert.button_enabled(0));
    assert!(alert.detail.starts_with(t!("settings-plugin-consent-body")));
    assert!(
        alert
            .detail
            .contains("https://github.com/acme/zig-tools.git")
    );
    assert!(
        alert
            .detail
            .contains(t!("settings-plugin-permission-any-program"))
    );
    assert!(
        alert
            .detail
            .contains(&t!("settings-plugin-consent-program", program = "zls"))
    );
    shoot_if_asked(&mut app, "settings-plugins-consent-unchecked");

    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.overlays.alert.is_some());
    assert!(!app.plugin_on(2));
    assert!(
        app.state
            .plugin_grants("acme.tools", "1.0.0", &declared)
            .is_none()
    );

    // 直接点击禁用的开启按钮也不生效。
    paint(&mut app);
    let btn0 = app.overlays.alert.as_ref().unwrap().parts.buttons[0];
    app.pointer.mouse = (btn0.x + btn0.w / 2.0, btn0.y + btn0.h / 2.0);
    assert!(app.alert_mouse_down());
    assert!(app.overlays.alert.is_some());
    assert!(!app.plugin_on(2));

    // 取消后状态和批准记录均不变。
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(app.overlays.alert.is_none());
    assert!(!app.plugin_on(2));
    assert!(
        app.state
            .plugin_grants("acme.tools", "1.0.0", &declared)
            .is_none()
    );

    // 再次开启并勾选确认框后，开启按钮启用，回车确认即开启并记录批准。
    app.settings_toggle(Setting::Plugin(2));
    assert!(app.alert_key(&Key::Named(NamedKey::Space), false));
    assert!(app.overlays.alert.as_ref().unwrap().checked);
    assert!(app.overlays.alert.as_ref().unwrap().button_enabled(0));
    shoot_if_asked(&mut app, "settings-plugins-consent-checked");

    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.overlays.alert.is_none());
    assert!(app.plugin_on(2));
    assert_eq!(
        app.state.plugin_grants("acme.tools", "1.0.0", &declared),
        Some(declared.as_slice())
    );

    // 确认后撤销单项权限保留同意记录。
    app.change_plugin_permission(&root.join("acme.tools"), 0, false);
    assert_eq!(
        app.state.plugin_grants("acme.tools", "1.0.0", &declared),
        Some(&[Permission::Program("zls".into())][..])
    );
    assert!(app.plugin_on(2));

    // 不启动程序的社区插件仍弹出确认框说明来源和内容，但没有勾选框，回车即开启并记录批准。
    app.settings_toggle(Setting::Plugin(1));
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.suppression.is_none());
    assert!(!alert.require_checked);
    assert!(alert.button_enabled(0));
    assert!(
        alert
            .detail
            .starts_with(t!("settings-plugin-consent-declarative"))
    );
    assert!(
        alert
            .detail
            .contains("https://github.com/acme/nord-theme.git")
    );
    assert!(
        alert
            .detail
            .contains(t!("settings-plugin-provides-no-programs"))
    );
    shoot_if_asked(&mut app, "settings-plugins-consent-declarative");

    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.overlays.alert.is_none());
    assert!(app.plugin_on(1));
    assert_eq!(
        app.state.plugin_grants("acme.theme", "1.0.0", &[]),
        Some(&[][..])
    );

    // 同一版本关闭再开启时不再重复弹出确认框。
    app.settings_toggle(Setting::Plugin(1));
    assert!(!app.plugin_on(1));
    app.settings_toggle(Setting::Plugin(1));
    assert!(app.overlays.alert.is_none());
    assert!(app.plugin_on(1));

    // 新版本开始启动程序时插件关闭，重新开启时弹出须勾选的社区插件确认框。
    manifest(
        &root,
        "acme.theme",
        r#"{
            "id":"acme.theme","name":"Nord Theme","version":"1.1.0","winc":">=0.2.0",
            "description":"Updated version","permissions":["process"]
        }"#,
    );
    reload(&mut app);
    assert!(!app.plugin_on(1));
    app.settings_toggle(Setting::Plugin(1));
    assert!(app.overlays.alert.is_some());
    assert!(app.overlays.alert.as_ref().unwrap().require_checked);
    assert!(!app.overlays.alert.as_ref().unwrap().checked);

    delete_for_test(&dir).unwrap();
}

#[test]
fn an_empty_plugin_list_offers_official_and_community_plugins() {
    let dir = search_folder("settings-plugins-empty");
    let root = dir.join("plugins");
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    let official = Setting::PluginStarter(PluginStarter::Official);
    let community = Setting::PluginStarter(PluginStarter::Community);
    let layout = app.settings_layout();
    assert!(layout.row(Setting::PluginsEmpty).is_some());
    assert!(layout.row(official).is_some() && layout.row(community).is_some());
    shoot_if_asked(&mut app, "settings-plugins-empty");

    // 浏览社区插件时先征得同意，并选中社区插件一组的加载按钮。
    click_part(&mut app, SettingsPart::Action(community));
    assert!(app.overlays.alert.is_some());
    assert_eq!(app.settings.selected, Setting::CommunityLoad);
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));

    // 筛选没有结果时只显示没有匹配的说明。
    app.focus = Focus::PluginSearch;
    app.on_ime(Ime::Commit("zig".into()));
    let layout = app.settings_layout();
    assert!(layout.row(Setting::PluginsEmpty).is_some());
    assert!(layout.row(official).is_none() && layout.row(community).is_none());
    delete_for_test(&dir).unwrap();
}
