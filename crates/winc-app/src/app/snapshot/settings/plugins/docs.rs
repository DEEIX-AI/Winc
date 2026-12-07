//! 插件的说明文件与更新日志：菜单与插件设置页中的入口、只读的阅读标签、相对地址的限制、
//! 替换确认中的更新日志，以及社区插件仓库的说明。

use winc_editor::Reading;
use winc_i18n::t;

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::plugins::{
    CommunityError, MAX_DOC_BYTES, MAX_README_BYTES, confined_path, parse_readme, readme_url,
};
use crate::layout::PluginDoc;

const DOCS: &str = r#"{"id":"acme.docs","name":"Docs","version":"1.0.0","winc":">=0.2.0"}"#;
const BARE: &str = r#"{"id":"acme.bare","name":"Bare","version":"1.0.0","winc":">=0.2.0"}"#;
const SQUARE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="red"/></svg>"#;

/// 等待预览的解析和图片读取完成，并绘制一帧。
fn settle(app: &mut App) {
    for _ in 0..4 {
        app.wait_for_markdown();
        paint(app);
    }
}

fn plugin_app(dir: &Path) -> App {
    let mut app = app_with(dir, false);
    app.config.plugins_enabled = Some(true);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        dir.join("plugins"),
        &[],
        || true,
    ))));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    app
}

fn active_text(app: &App) -> String {
    match &app.editor.active().unwrap().reading {
        Some(Reading::Ready(text)) => text.to_string(),
        other => panic!("not a loaded reading tab: {other:?}"),
    }
}

/// 只有不超过 1 MiB 的普通文件出现在菜单中。说明在阅读标签中打开，再次打开时切换到同一个
/// 标签。其中的本地图片和链接只在插件目录之内解析：离开目录的地址解析为空，经过符号链接的
/// 图片不读取。
#[test]
fn plugin_readme_opens_once_and_stays_inside_the_folder() {
    let dir = sample_folder("settings-plugin-docs");
    let root = dir.join("plugins");
    manifest(&root, "acme.bare", BARE);
    manifest(&root, "acme.docs", DOCS);
    let folder = root.join("acme.docs");
    std::fs::create_dir_all(folder.join("img")).unwrap();
    std::fs::write(folder.join("img/in.svg"), SQUARE).unwrap();
    std::fs::write(root.join("outside.svg"), SQUARE).unwrap();
    let readme = "# Docs\n\n![in](img/in.svg)\n\n![out](../outside.svg)\n\n![up](%2e%2e/outside.svg)\n\n\
                  ![link](linked/secret.svg)\n";
    std::fs::write(folder.join("readme"), readme).unwrap();
    std::fs::write(
        folder.join("CHANGELOG.md"),
        vec![b'#'; MAX_DOC_BYTES as usize + 1],
    )
    .unwrap();
    #[cfg(unix)]
    {
        std::fs::create_dir_all(dir.join("secret")).unwrap();
        std::fs::write(dir.join("secret/secret.svg"), SQUARE).unwrap();
        std::os::unix::fs::symlink(dir.join("secret"), folder.join("linked")).unwrap();
        std::os::unix::fs::symlink(folder.join("readme"), root.join("acme.bare/README.md"))
            .unwrap();
    }
    let mut app = plugin_app(&dir);

    // 排序按 id：0 = acme.bare（只有指向别处的符号链接），1 = acme.docs。
    let readme_item = MenuEntry::Item(MenuCommand::ViewPluginReadme, true);
    let docs_menu = app.plugin_menu_entries(&folder);
    assert!(docs_menu.contains(&readme_item));
    assert!(
        !docs_menu
            .iter()
            .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::ViewPluginChangelog, _)))
    );
    assert!(
        !app.plugin_menu_entries(&root.join("acme.bare"))
            .contains(&readme_item)
    );
    assert!(app.settings.listed.plugin_details_page[0].docs.is_empty());
    assert_eq!(
        app.settings.listed.plugin_details_page[1].docs,
        [PluginDoc::Readme]
    );

    app.open_plugin_doc(&folder, PluginDoc::Readme);
    assert!(!app.settings.open);
    let doc = app.editor.active().unwrap();
    let tab = doc.id;
    assert_eq!(
        doc.name(),
        t!("settings-plugin-readme-title", name = "Docs")
    );
    assert!(doc.readonly && doc.path.is_none() && !doc.can_preview());
    assert_eq!(active_text(&app), readme);

    let base = app.plugin_doc_root().unwrap();
    assert_eq!(base, folder);
    assert_eq!(confined_path(&base, "../outside.svg"), None);
    assert_eq!(confined_path(&base, "%2e%2e/outside.svg"), None);
    assert_eq!(confined_path(&base, "/etc/hosts"), None);
    assert_eq!(confined_path(&base, "C:/Windows/win.ini"), None);
    assert_eq!(confined_path(&base, "img\\..\\..\\outside.svg"), None);
    assert_eq!(
        confined_path(&base, "./img/../img/in.svg#top"),
        Some(folder.join("img").join("in.svg"))
    );
    settle(&mut app);
    let images = &app.preview.markdown.images;
    assert!(images.keys().all(|path| path.starts_with(&folder)));
    assert!(matches!(
        images.get(&folder.join("img").join("in.svg")),
        Some(crate::app::preview::markdown::ImageSlot::Ready { .. })
    ));
    #[cfg(unix)]
    assert!(matches!(
        images.get(&folder.join("linked").join("secret.svg")),
        Some(crate::app::preview::markdown::ImageSlot::Failed)
    ));
    let tabs = app.editor.documents.len();
    app.open_link("../acme.bare/plugin.json");
    app.open_link("linked/secret.svg");
    assert_eq!(app.editor.documents.len(), tabs);
    assert_eq!(app.editor.active().unwrap().id, tab);

    // 切换到另一个标签后再次打开：切换回原来的标签，不新开标签。
    app.open_release_notes(crate::release_notes::Scope::All);
    assert_eq!(app.editor.documents.len(), tabs + 1);
    app.open_settings();
    app.open_plugin_doc(&folder, PluginDoc::Readme);
    assert!(!app.settings.open);
    assert_eq!(app.editor.documents.len(), tabs + 1);
    assert_eq!(app.editor.active().unwrap().id, tab);
    delete_for_test(&dir).unwrap();
}

/// 插件设置页的标题行有说明和更新日志两个按钮。替换确认中「查看更新日志」打开新版本已读入
/// 内存的更新日志，不替换已安装的版本。
#[test]
fn plugin_page_and_replace_confirmation_offer_the_changelog() {
    let dir = sample_folder("settings-plugin-page-docs");
    let root = dir.join("plugins");
    manifest(&root, "acme.docs", DOCS);
    let folder = root.join("acme.docs");
    std::fs::write(folder.join("README.md"), "# Docs\n").unwrap();
    std::fs::write(folder.join("CHANGELOG.md"), "## 1.0.0\n\n- First\n").unwrap();
    let mut app = plugin_app(&dir);
    app.open_plugin_settings(0);
    assert_eq!(
        app.settings.listed.plugin_details_page[0].docs,
        [PluginDoc::Readme, PluginDoc::Changelog]
    );
    shoot_if_asked(&mut app, "settings-plugin-page-docs");
    click_part(&mut app, SettingsPart::PluginDoc(0, PluginDoc::Changelog));
    assert!(!app.settings.open);
    let changelog = t!("settings-plugin-changelog-title", name = "Docs");
    assert_eq!(app.editor.active().unwrap().name(), changelog);
    assert_eq!(active_text(&app), "## 1.0.0\n\n- First\n");

    let newer = dir.join("newer");
    manifest(&newer, "acme.docs", &DOCS.replace("\"1.0.0\"", "\"2.0.0\""));
    std::fs::write(
        newer.join("acme.docs/CHANGELOG.md"),
        "## 2.0.0\n\n- Second\n",
    )
    .unwrap();
    app.prepare_plugin(newer.join("acme.docs"), false);
    let alert = app.overlays.alert.as_ref().unwrap();
    let titles: Vec<_> = alert.buttons.iter().map(|b| b.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            t!("cmd-replace"),
            t!("settings-plugin-view-changelog"),
            t!("common-cancel")
        ]
    );
    paint(&mut app);
    let button = app.overlays.alert.as_ref().unwrap().parts.buttons[1];
    app.pointer.mouse = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    assert!(app.alert_mouse_down());
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.editor.active().unwrap().name(), changelog);
    assert_eq!(active_text(&app), "## 2.0.0\n\n- Second\n");
    assert_eq!(app.plugin_doc_root(), None);
    let installed = std::fs::read_to_string(folder.join("plugin.json")).unwrap();
    assert!(installed.contains("\"1.0.0\""));
    delete_for_test(&dir).unwrap();
}

/// 社区插件的「说明」在阅读标签中打开，原文到达前显示正在读取，测试中不联网。说明中的相对
/// 图片不读取。未能取回时标签中说明，提示与社区插件列表相同的原因。
#[test]
fn community_readme_opens_in_a_reading_tab() {
    let dir = sample_folder("settings-plugin-community-readme");
    std::fs::write(dir.join("logo.svg"), SQUARE).unwrap();
    let mut app = plugin_app(&dir);
    app.open_community_plugins();
    app.load_community_body_for_test(
        br#"{"items":[{"full_name":"acme/winc-zig","html_url":"https://github.com/acme/winc-zig",
        "clone_url":"https://github.com/acme/winc-zig.git"}]}"#,
    );
    assert_eq!(
        readme_url("acme/winc-zig").as_deref(),
        Some("https://api.github.com/repos/acme/winc-zig/readme")
    );
    assert_eq!(readme_url("acme/../x"), None);
    assert_eq!(readme_url("acme/a?b"), None);

    let tabs = app.editor.documents.len();
    app.open_community_readme(0);
    assert!(!app.settings.open);
    let doc = app.editor.active().unwrap();
    let tab = doc.id;
    let title = t!(
        "settings-plugin-community-readme-title",
        repo = "acme/winc-zig"
    );
    assert_eq!(doc.name(), title);
    assert_eq!(doc.reading, Some(Reading::Loading));
    assert_eq!(app.editor.documents.len(), tabs + 1);

    let text = "# Zig\n\n![logo](logo.svg)\n\n![abs](/etc/logo.svg)\n";
    app.community_readme_loaded(tab, parse_readme(text.as_bytes().to_vec()));
    assert_eq!(active_text(&app), text);
    settle(&mut app);
    assert!(app.preview.markdown.images.is_empty());
    app.open_community_readme(0);
    assert_eq!(app.editor.documents.len(), tabs + 1);
    assert_eq!(app.editor.active().unwrap().id, tab);

    assert!(parse_readme(vec![b'#'; MAX_README_BYTES as usize + 1]).is_err());
    assert!(parse_readme(vec![0xff, 0xfe]).is_err());
    let limited = CommunityError::RateLimited {
        without_token: false,
    };
    app.community_readme_loaded(tab, Err(limited));
    assert_eq!(app.editor.active().unwrap().reading, Some(Reading::Failed));
    assert_eq!(
        app.notices.take_text().as_deref(),
        Some(t!("settings-plugin-community-rate-limited"))
    );
    app.run_placeholder_action(crate::app::PlaceholderAction::Retry);
    assert_eq!(app.editor.active().unwrap().reading, Some(Reading::Loading));
    delete_for_test(&dir).unwrap();
}
