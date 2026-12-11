//! 从 Git 安装的插件的更新检查：检查时机、结果、提示与插件页截图。

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use super::*;
use crate::app::NoticeAction;
use crate::app::input::context_menu::MenuCommand;

const INSTALLED: &str = "0123456789abcdef0123456789abcdef01234567";
const REMOTE: &str = "89abcdef0123456789abcdef0123456789abcdef";
const NEWER: &str = "fedcba9876543210fedcba9876543210fedcba98";

#[test]
fn plugin_update_check_marks_new_commits_once_a_day_unless_turned_off() {
    let dir = search_folder("settings-plugins-updates");
    let root = dir.join("plugins");
    manifest(
        &root,
        "acme.git",
        r#"{"id":"acme.git","name":"Git Tools","version":"1.0.0","winc":">=0.2.0"}"#,
    );
    manifest(
        &root,
        "acme.local",
        r#"{"id":"acme.local","name":"Local Theme","version":"1.0.0","winc":">=0.2.0"}"#,
    );
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.state
        .set_plugin_source("acme.git", "https://example.com/acme.git", INSTALLED, None);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let answer = Arc::new(Mutex::new(Ok::<String, String>(REMOTE.to_owned())));
    app.set_plugin_remote_head_for_test({
        let (calls, answer) = (Arc::clone(&calls), Arc::clone(&answer));
        move |url| {
            calls.lock().unwrap().push(url.to_owned());
            answer.lock().unwrap().clone()
        }
    });
    let versions = Arc::new(Mutex::new(Vec::<String>::new()));
    app.set_plugin_remote_version_for_test({
        let versions = Arc::clone(&versions);
        move |_, path| {
            versions.lock().unwrap().push(path.to_owned());
            Some("1.1.0".to_owned())
        }
    });
    let count = || calls.lock().unwrap().len();
    let read_versions = || versions.lock().unwrap().len();
    let hour = Duration::from_secs(60 * 60);
    let wall = SystemTime::now();
    let start = Instant::now();

    // 插件目录载入后 60 秒内不检查。
    let due = app.plugin_update_tick_at(start, wall).unwrap();
    assert_eq!(due, start + Duration::from_secs(60));
    assert_eq!(count(), 0);

    // 到期后只检查有 Git 来源的插件，远端提交与记录不同即有可用更新，并提示一次。
    let mut at = due;
    app.plugin_update_tick_at(at, wall);
    assert_eq!(*calls.lock().unwrap(), ["https://example.com/acme.git"]);
    assert_eq!(app.settings.listed.plugin_update_count(), 1);
    assert!(app.settings.listed.plugin_details_page[0].update);
    assert!(!app.settings.listed.plugin_details_page[1].update);
    // 有更新的插件读取一次远端清单，行中显示新旧版本。
    assert_eq!(*versions.lock().unwrap(), ["plugin.json"]);
    let arrow = t!(
        "settings-plugin-version-update",
        old = "1.0.0",
        new = "1.1.0"
    );
    let page = &app.settings.listed.plugin_details_page[0];
    assert_eq!(page.version.as_deref(), Some(arrow.as_str()));
    assert!(app.settings.listed.plugin_details[0].contains(&arrow));
    assert_eq!(
        app.notices.action(),
        Some(&NoticeAction::ShowSetting(Setting::PluginUpdateAll))
    );
    assert_eq!(
        app.notices.take_text().as_deref(),
        Some(t!("settings-plugin-updates-available", count = 1).as_str())
    );

    // 插件页显示更新标记和「全部更新」，打开插件页距上次检查不足 1 小时时不再检查。
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    assert_eq!(count(), 1);
    assert!(
        app.settings_layout()
            .row(Setting::PluginUpdateAll)
            .is_some()
    );
    assert!(
        app.settings_layout()
            .row(Setting::PluginCheckUpdates)
            .is_some()
    );
    shoot_if_asked(&mut app, "settings-plugins-updates");
    // 只有有更新的插件行有「更新」按钮。
    let (x, y) = settings_point(&app, SettingsPart::PluginUpdate(0));
    assert_eq!(
        app.settings_part_at(x, y),
        Some(SettingsPart::PluginUpdate(0))
    );
    let layout = app.settings_layout();
    let other = layout.row(Setting::Plugin(1)).unwrap();
    assert_eq!(app.plugin_update_rect(other, 1, |_| 0.0), None);
    app.open_plugin_settings(0);
    app.open_plugin_menu(0);
    assert_eq!(
        app.menu_label(MenuCommand::UpdatePluginFromGit)
            .subtitle
            .as_deref(),
        Some(t!("settings-plugin-update-available"))
    );
    app.overlays.context_menu = None;

    // 打开插件页时超过 1 小时才检查，同一远端提交不再提示。
    app.plugin_updates_page_opened_at(wall + hour / 2);
    assert_eq!(count(), 1);
    app.plugin_updates_page_opened_at(wall + hour * 2);
    assert_eq!(count(), 2);
    assert!(app.notices.is_empty());
    // 已读到这个远端提交中的版本，不再下载清单。
    assert_eq!(read_versions(), 1);
    let page = &app.settings.listed.plugin_details_page[0];
    assert_eq!(page.version.as_deref(), Some(arrow.as_str()));

    // 后台检查按状态中的检查时刻至少相隔 24 小时。
    at += hour;
    app.plugin_update_tick_at(at, wall + hour * 3);
    assert_eq!(count(), 2);

    // 检查失败不提示，详细信息中列出原因，此前发现的更新仍然显示。
    *answer.lock().unwrap() = Err("timed out".to_owned());
    at += hour;
    app.plugin_update_tick_at(at, wall + hour * 26);
    assert_eq!(count(), 3);
    assert!(app.notices.is_empty());
    let reason = t!("settings-plugin-update-failed", reason = "timed out");
    assert!(app.settings.listed.plugin_detail_text[0].contains(&reason));
    assert_eq!(app.settings.listed.plugin_update_count(), 1);

    // 远端出现新的提交时再次提示，成功的检查清除失败原因。
    *answer.lock().unwrap() = Ok(NEWER.to_owned());
    at += hour;
    app.plugin_update_tick_at(at, wall + hour * 50);
    assert_eq!(count(), 4);
    assert_eq!(read_versions(), 2);
    assert!(app.notices.take_text().is_some());
    assert!(!app.settings.listed.plugin_detail_text[0].contains(&reason));

    // 关闭「检查插件更新」后不再检查，也不显示更新。
    app.settings_toggle(Setting::PluginCheckUpdates);
    assert_eq!(app.config.plugins_check_updates, Some(false));
    at += hour;
    assert_eq!(app.plugin_update_tick_at(at, wall + hour * 100), None);
    app.plugin_updates_page_opened_at(wall + hour * 100);
    assert_eq!(count(), 4);
    assert_eq!(app.settings.listed.plugin_update_count(), 0);
    delete_for_test(&dir).unwrap();
}

/// 同一仓库子目录中的多个插件：远端提交变化时按各插件目录的树对象号比较，只有目录变化的插件
/// 显示更新，目录没有变化的插件改记远端的提交，不再提示。
#[test]
fn only_plugins_whose_folder_changed_in_a_shared_repository_are_updatable() {
    const TREE_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const TREE_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const TREE_B2: &str = "cccccccccccccccccccccccccccccccccccccccc";
    let dir = search_folder("settings-plugins-updates-trees");
    let root = dir.join("plugins");
    let url = "https://example.com/acme-plugins.git";
    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    for (id, folder, tree) in [("acme.a", "a", TREE_A), ("acme.b", "b", TREE_B)] {
        manifest(
            &root,
            id,
            &format!(r#"{{"id":"{id}","name":"{id}","version":"1.0.0","winc":">=0.2.0"}}"#),
        );
        app.state
            .set_plugin_source(id, url, INSTALLED, Some(folder));
        app.state.set_plugin_source_tree(id, tree);
    }
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    let fetched = Arc::new(Mutex::new(0));
    app.set_plugin_remote_head_for_test(|_| Ok(REMOTE.to_owned()));
    app.set_plugin_remote_trees_for_test({
        let fetched = Arc::clone(&fetched);
        move |_| {
            *fetched.lock().unwrap() += 1;
            let trees = [("a", TREE_A), ("b", TREE_B2), ("c", TREE_A)];
            let trees = trees.map(|(path, tree)| (path.to_owned(), tree.to_owned()));
            Ok((REMOTE.to_owned(), trees.to_vec()))
        }
    });
    let start = Instant::now();
    let due = app.plugin_update_tick_at(start, SystemTime::now()).unwrap();
    app.plugin_update_tick_at(due, SystemTime::now());

    // 同一仓库只读取一次目录树。
    assert_eq!(*fetched.lock().unwrap(), 1);
    assert_eq!(app.settings.listed.plugin_update_count(), 1);
    assert!(!app.settings.listed.plugin_details_page[0].update);
    assert!(app.settings.listed.plugin_details_page[1].update);
    assert_eq!(app.state.plugin_source("acme.a").unwrap().commit, REMOTE);
    assert_eq!(app.state.plugin_source("acme.b").unwrap().commit, INSTALLED);
    assert_eq!(
        app.notices.take_text().as_deref(),
        Some(t!("settings-plugin-updates-available", count = 1).as_str())
    );
    delete_for_test(&dir).unwrap();
}
