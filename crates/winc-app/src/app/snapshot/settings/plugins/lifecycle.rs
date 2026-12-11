//! 插件的安装、替换与移除：同一标识的多份插件、来源变化与插件目录中的文件夹。

use super::git::{plugin_app, write_manifest};
use super::*;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// 按配置中登记的开发插件重新读取插件目录。
fn reload(app: &mut App, root: &Path) {
    let dev = app.config.plugins_dev.clone();
    let catalog = PluginCatalog::load(root.to_path_buf(), &dev, || true);
    app.receive_plugins(Some(Arc::new(catalog)));
}

/// 移除同一标识的一份插件时，留下的那份的批准记录和 Git 来源记录保留，最后一份移除时才删除。
#[test]
fn removing_one_copy_of_a_plugin_keeps_the_records_of_the_other() {
    let dir = search_folder("plugin-remove-copy");
    let root = dir.join("plugins");
    let dev = dir.join("source");
    for folder in [
        root.join("acme.copy"),
        root.join("acme.copy-2"),
        dev.clone(),
    ] {
        write_manifest(&folder, "acme.copy", "Copy", "1.0.0");
    }
    let mut app = plugin_app(&dir, &root);
    app.config.plugins_dev = vec![dev.clone()];
    app.state.approve_plugin("acme.copy", "1.0.0", &[]);
    let url = "https://example.com/copy.git";
    app.state.set_plugin_source("acme.copy", url, COMMIT, None);
    let kept = |app: &App| {
        app.state.plugin_grants("acme.copy", "1.0.0", &[]).is_some()
            && app.state.plugin_source("acme.copy").is_some()
    };
    let copies = [
        (dev, true),
        (root.join("acme.copy-2"), true),
        (root.join("acme.copy"), false),
    ];
    for (folder, remains) in copies {
        reload(&mut app, &root);
        app.remove_plugin(folder);
        assert_eq!(kept(&app), remains);
    }
    delete_for_test(&dir).unwrap();
}

/// 移除清单无法读取的插件时，按文件夹名删除以该标识记下的批准记录和 Git 来源记录。
#[test]
fn removing_a_plugin_with_a_broken_manifest_drops_its_records() {
    let dir = search_folder("plugin-remove-broken");
    let root = dir.join("plugins");
    let folder = root.join("acme.broken");
    winc_backend::fs::create_dir_all(&folder).unwrap();
    winc_backend::fs::write(folder.join("plugin.json"), b"{").unwrap();
    let mut app = plugin_app(&dir, &root);
    app.state.approve_plugin("acme.broken", "1.0.0", &[]);
    let url = "https://example.com/broken.git";
    app.state
        .set_plugin_source("acme.broken", url, COMMIT, None);
    app.remove_plugin(folder.clone());
    assert!(!folder.exists());
    assert_eq!(app.state.plugin_grants("acme.broken", "1.0.0", &[]), None);
    assert_eq!(app.state.plugin_source("acme.broken"), None);
    delete_for_test(&dir).unwrap();
}

/// 在 `folder` 中写入标识为 `id`、需要 Winc `winc` 的插件清单。
fn write_requiring(folder: &Path, id: &str, version: &str, winc: &str) {
    winc_backend::fs::create_dir_all(folder).unwrap();
    let json = format!(r#"{{"id":"{id}","name":"{id}","version":"{version}","winc":"{winc}"}}"#);
    winc_backend::fs::write(folder.join("plugin.json"), json.as_bytes()).unwrap();
}

/// 已安装的插件不能替换为这个 Winc 无法运行的版本，提示写明需要的 Winc 版本。全新安装不受限制。
#[test]
fn an_update_that_needs_a_newer_winc_is_refused() {
    let dir = search_folder("plugin-update-incompatible");
    let root = dir.join("plugins");
    let mut app = plugin_app(&dir, &root);
    write_requiring(&dir.join("v1"), "acme.newer", "1.0.0", ">=0.2.0");
    app.prepare_plugin(dir.join("v1"), false);
    reload(&mut app, &root);

    write_requiring(&dir.join("v2"), "acme.newer", "2.0.0", ">=999.0.0");
    app.prepare_plugin(dir.join("v2"), false);
    assert!(app.overlays.alert.is_none());
    let refused = t!(
        "settings-plugin-update-incompatible",
        name = "acme.newer",
        version = "2.0.0",
        winc = ">=999.0.0"
    );
    assert_eq!(app.notices.take_text().as_deref(), Some(refused.as_str()));
    let installed = winc_backend::fs::read_to_string(root.join("acme.newer/plugin.json"));
    assert!(installed.unwrap().contains("1.0.0"));

    write_requiring(&dir.join("fresh"), "acme.fresh", "1.0.0", ">=999.0.0");
    app.prepare_plugin(dir.join("fresh"), false);
    assert!(root.join("acme.fresh/plugin.json").is_file());
    delete_for_test(&dir).unwrap();
}

/// 以同一来源、相同内容替换插件时保留批准记录与机密设置，本地来源的内容变化时只删除批准记录。
/// 以不同的来源替换同一标识的插件时两者都删除。
#[test]
fn replacing_a_plugin_from_another_source_asks_for_approval_again() {
    use winit::keyboard::{Key, NamedKey};

    let id = "acme.moved";
    let dir = search_folder("plugin-source-change");
    let root = dir.join("plugins");
    let mut app = plugin_app(&dir, &root);
    let source = dir.join("local");
    write_manifest(&source, id, "Moved", "1.0.0");
    app.prepare_plugin(source.clone(), false);
    app.state.approve_plugin(id, "1.0.0", &[]);
    crate::credentials::save_plugin_secret(id, "token", "tok-1");
    let approved = |app: &App| app.state.plugin_grants(id, "1.0.0", &[]).is_some();
    let secret = || crate::credentials::find_plugin_secret(id, "token").is_some();

    reload(&mut app, &root);
    app.prepare_plugin(source.clone(), false);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(approved(&app) && secret());

    winc_backend::fs::write(source.join("extra.txt"), b"new").unwrap();
    reload(&mut app, &root);
    app.prepare_plugin(source.clone(), false);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(!approved(&app) && secret());
    app.state.approve_plugin(id, "1.0.0", &[]);

    let url = "https://example.com/moved.git";
    app.state.set_plugin_source(id, url, COMMIT, None);
    reload(&mut app, &root);
    app.prepare_plugin(source, false);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(!approved(&app) && !secret());
    assert_eq!(app.state.plugin_source(id), None);
    crate::credentials::forget_plugin_secrets(id);
    delete_for_test(&dir).unwrap();
}

/// 以新插件标识命名的文件夹中是另一个插件时不替换它，新插件装入加了后缀的文件夹。
#[test]
fn a_folder_named_after_a_new_plugin_but_holding_another_is_kept() {
    let dir = search_folder("plugin-install-taken-folder");
    let root = dir.join("plugins");
    write_manifest(&root.join("acme.new"), "acme.other", "Other", "1.0.0");
    let mut app = plugin_app(&dir, &root);
    write_manifest(&dir.join("new"), "acme.new", "New", "1.0.0");
    app.prepare_plugin(dir.join("new"), false);
    assert!(app.overlays.alert.is_none());
    let manifest_in = |folder: &str| {
        winc_backend::fs::read_to_string(root.join(folder).join("plugin.json")).unwrap()
    };
    assert!(manifest_in("acme.new").contains("acme.other"));
    assert!(manifest_in("acme.new-2").contains(r#""id":"acme.new""#));
    delete_for_test(&dir).unwrap();
}

/// 插件目录中以点开头的文件夹不是插件：不列出，其中的清单也不算已安装的版本。
#[test]
fn hidden_folders_in_the_plugins_folder_are_not_plugins() {
    let dir = search_folder("plugin-hidden-folder");
    let root = dir.join("plugins");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    write_manifest(&root.join(".old"), "acme.new", "Old", "0.9.0");
    let mut app = plugin_app(&dir, &root);
    assert_eq!(app.settings.listed.plugins, 0);
    write_manifest(&dir.join("new"), "acme.new", "New", "1.0.0");
    app.prepare_plugin(dir.join("new"), false);
    assert!(app.overlays.alert.is_none());
    assert!(root.join("acme.new").join("plugin.json").is_file());
    assert!(root.join(".old").join("plugin.json").is_file());
    delete_for_test(&dir).unwrap();
}

/// 替换插件时异常退出、旧版本已移入临时目录而新版本尚未移入的，清理临时目录时放回旧版本。
/// 插件文件夹已存在时不放回，标记为空时保留临时目录。
#[test]
fn cleanup_restores_a_plugin_left_in_an_interrupted_replace() {
    use crate::app::plugins::cleanup_stale_temps;

    let dir = search_folder("plugin-interrupted-replace");
    let root = dir.join("plugins");
    let stage = |name: &str, marker: &str| {
        let stage = root.join(format!("~winc-plugin-999999-{name}"));
        write_manifest(&stage.join("previous"), "acme.kept", "Kept", "1.0.0");
        winc_backend::fs::write(stage.join(".winc-keep"), marker.as_bytes()).unwrap();
        stage
    };
    let (lost, present, kept) = (
        stage("1", "acme.kept"),
        stage("2", "acme.kept"),
        stage("3", ""),
    );
    cleanup_stale_temps(&root);
    assert!(root.join("acme.kept/plugin.json").is_file());
    assert!(!lost.exists() && !present.exists());
    assert!(kept.join("previous/plugin.json").is_file());
    delete_for_test(&dir).unwrap();
}

/// 插件目录本身是指向其他位置的符号链接时，安装、替换和移除照常进行。
#[cfg(unix)]
#[test]
fn a_plugins_folder_that_is_a_symlink_works() {
    use winit::keyboard::{Key, NamedKey};

    let dir = search_folder("plugin-root-symlink");
    let (real, root) = (dir.join("real"), dir.join("plugins"));
    winc_backend::fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, &root).unwrap();
    let mut app = plugin_app(&dir, &root);
    write_manifest(&dir.join("v1"), "acme.linked", "Linked", "1.0.0");
    app.prepare_plugin(dir.join("v1"), false);
    assert!(real.join("acme.linked/plugin.json").is_file());

    reload(&mut app, &root);
    write_manifest(&dir.join("v2"), "acme.linked", "Linked", "2.0.0");
    app.prepare_plugin(dir.join("v2"), false);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    let text = winc_backend::fs::read_to_string(real.join("acme.linked/plugin.json"));
    assert!(text.unwrap().contains("2.0.0"));

    reload(&mut app, &root);
    app.remove_plugin(root.join("acme.linked"));
    assert!(!real.join("acme.linked").exists());
    delete_for_test(&dir).unwrap();
}

/// 开发中的插件改了版本和权限声明后保持开启。新声明的权限在提示中允许之后才授予。
#[test]
fn a_development_plugin_stays_on_when_its_version_and_permissions_change() {
    let dir = search_folder("plugin-dev-approval");
    let root = dir.join("plugins");
    let dev = dir.join("source");
    let write = |version: &str, permissions: &str| {
        let json = format!(
            r#"{{"id":"acme.dev","name":"Dev","version":"{version}","winc":">=0.2.0",
            "permissions":{permissions},
            "contributes":{{"formatters":[{{"language":"python","command":"ruff format -"}}]}}}}"#
        );
        winc_backend::fs::create_dir_all(&dev).unwrap();
        winc_backend::fs::write(dev.join("plugin.json"), json.as_bytes()).unwrap();
    };
    write("1.0.0", "[]");
    let mut app = plugin_app(&dir, &root);
    app.config.plugins_dev = vec![dev.clone()];
    app.config.plugins_active.insert("acme.dev".into(), true);
    let key = winc_config::ApprovalKey {
        id: "acme.dev",
        development: Some(&dev),
    };
    app.state.approve_plugin(key, "1.0.0", &[]);
    let on =
        |app: &App| app.settings.listed.plugin_details[0].starts_with(t!("settings-plugin-on"));
    let formatter = |app: &App| app.format_command(Task::Format, "python", None).2.is_some();

    write("1.1.0", "[]");
    reload(&mut app, &root);
    assert!(on(&app));
    assert!(app.notices.is_empty());

    write("1.2.0", r#"["process"]"#);
    reload(&mut app, &root);
    assert!(on(&app) && !formatter(&app));
    let notice = app.notices.top().unwrap();
    let expected = t!(
        "settings-plugin-new-permissions",
        name = "Dev",
        permissions = winc_config::plugin::Permission::Process.label()
    );
    assert_eq!(notice.text, expected);
    let id = notice.id;
    app.run_notice_action(id);
    assert!(on(&app) && formatter(&app));
    delete_for_test(&dir).unwrap();
}

/// 与已安装插件同标识的开发插件不沿用已安装插件的批准。取消登记开发插件后，已安装插件的批准
/// 记录不变，插件仍然开启。
#[test]
fn a_development_checkout_leaves_the_installed_approval_alone() {
    let dir = search_folder("plugin-dev-installed-approval");
    let root = dir.join("plugins");
    let dev = dir.join("source");
    let write = |folder: &Path, version: &str| {
        let json = format!(
            r#"{{"id":"acme.zig","name":"Zig","version":"{version}","winc":">=0.2.0",
            "permissions":["process"]}}"#
        );
        winc_backend::fs::create_dir_all(folder).unwrap();
        winc_backend::fs::write(folder.join("plugin.json"), json.as_bytes()).unwrap();
    };
    write(&root.join("acme.zig"), "1.0.0");
    write(&dev, "1.1.0");
    let process = [winc_config::plugin::Permission::Process];
    let mut app = plugin_app(&dir, &root);
    app.config.plugins_active.insert("acme.zig".into(), true);
    app.state.approve_plugin("acme.zig", "1.0.0", &process);
    let on =
        |app: &App| app.settings.listed.plugin_details[0].starts_with(t!("settings-plugin-on"));

    app.config.plugins_dev = vec![dev.clone()];
    reload(&mut app, &root);
    assert!(!on(&app));
    assert!(
        app.state
            .plugin_grants("acme.zig", "1.0.0", &process)
            .is_some()
    );

    app.remove_plugin(dev.clone());
    reload(&mut app, &root);
    assert!(app.config.plugins_dev.is_empty());
    assert!(on(&app));
    delete_for_test(&dir).unwrap();
}

/// 开发插件关闭时新声明的权限记为等待允许，不当作撤销。开启插件时提示允许这些权限。
#[test]
fn pending_permissions_of_a_development_plugin_are_asked_when_it_is_turned_on() {
    let dir = search_folder("plugin-dev-pending");
    let root = dir.join("plugins");
    let dev = dir.join("source");
    let write = |version: &str, permissions: &str| {
        let json = format!(
            r#"{{"id":"acme.wait","name":"Wait","version":"{version}","winc":">=0.2.0",
            "permissions":{permissions}}}"#
        );
        winc_backend::fs::create_dir_all(&dev).unwrap();
        winc_backend::fs::write(dev.join("plugin.json"), json.as_bytes()).unwrap();
    };
    write("1.0.0", "[]");
    let mut app = plugin_app(&dir, &root);
    app.config.plugins_dev = vec![dev.clone()];
    let key = winc_config::ApprovalKey {
        id: "acme.wait",
        development: Some(&dev),
    };
    app.state.approve_plugin(key, "1.0.0", &[]);

    write("1.1.0", r#"["process"]"#);
    reload(&mut app, &root);
    assert!(app.notices.is_empty());
    let process = [winc_config::plugin::Permission::Process];
    assert_eq!(
        app.state.plugin_pending(key, "1.1.0", &process),
        Some(&process[..])
    );

    app.settings_toggle(Setting::Plugin(0));
    let expected = t!(
        "settings-plugin-new-permissions",
        name = "Wait",
        permissions = process[0].label()
    );
    let notice = app.notices.top().unwrap();
    assert_eq!(notice.text, expected);
    let id = notice.id;
    app.run_notice_action(id);
    assert_eq!(
        app.state.plugin_grants(key, "1.1.0", &process),
        Some(&process[..])
    );
    delete_for_test(&dir).unwrap();
}

/// 监视只登记读取插件时读过的目录：清单、译文、文档和清单引用的各类文件有变化才重新读取，
/// 插件目录中的其他内容和超出上限的目录不算。
#[test]
fn only_what_reading_a_plugin_reads_is_watched() {
    let dir = search_folder("plugin-reads");
    let root = winc_config::files::canonicalize(&dir)
        .unwrap()
        .join("plugins");
    let json = r#"{"id":"acme","name":"Acme","version":"1.0.0","winc":">=0.2.0","contributes":{
        "themes":["themes/night.json"],
        "languages":[{"id":"acme-zed","grammar":"syntax/zed.json"}],
        "grammarFragments":["syntax/parts/common.json"],
        "snippets":[{"language":"*","path":"snippets/all.json"}],
        "buttons":[{"command":"selectAll","where":"toolbar","title":"All","icon":"icons/a.svg"}]
    }}"#;
    manifest(&root, "acme", json);
    let folder = root.join("acme");
    let read = ["locales", "themes", "syntax/parts", "snippets", "icons"];
    for sub in read.into_iter().chain(["node_modules/dep"]) {
        winc_backend::fs::create_dir_all(folder.join(sub)).unwrap();
    }
    // 引用的文件分布在过多的目录中时只登记到上限为止：每个插件 64 个。
    let themes: Vec<String> = (0..80).map(|n| format!(r#""{n}/t.json""#)).collect();
    let json = format!(
        r#"{{"id":"wide","name":"Wide","version":"1.0.0","winc":">=0.2.0",
        "contributes":{{"themes":[{}]}}}}"#,
        themes.join(",")
    );
    manifest(&root, "wide", &json);
    for n in 0..80 {
        winc_backend::fs::create_dir_all(root.join(format!("wide/{n}"))).unwrap();
    }

    let catalog = PluginCatalog::load(root.clone(), &[root.join("absent")], || true);
    let reads = catalog.reads();
    let dirs: Vec<&Path> = reads.dirs().collect();
    assert_eq!(dirs.len(), 1 + 7 + 64);
    let watched = read.into_iter().chain(["", "syntax"]);
    assert!(
        watched
            .into_iter()
            .all(|sub| dirs.contains(&&*folder.join(sub)))
    );
    assert!(dirs.contains(&&*root) && !dirs.contains(&&*folder.join("node_modules")));
    for path in [
        "plugin.json",
        "README.md",
        "locales/zh-CN.json",
        "themes/night.json",
        "syntax/zed.json",
        "syntax/parts/common.json",
        "snippets/all.json",
        "icons/a.svg",
    ] {
        assert!(reads.concerns(&folder.join(path), false), "{path}");
    }
    for path in [
        "notes.txt",
        "node_modules",
        "node_modules/dep/a.js",
        "icons/draft.svg",
    ] {
        assert!(!reads.concerns(&folder.join(path), true), "{path}");
    }
    // 目录只看出现、消失和改名：其中有增减时，部分系统会报告目录本身有改动。
    for path in [folder.join("icons"), root.join("another")] {
        assert!(reads.concerns(&path, true) && !reads.concerns(&path, false));
    }

    let mut app = app_with(&dir, false);
    app.config.plugins_enabled = Some(true);
    app.receive_plugins(Some(Arc::new(catalog)));
    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    // 排在最前的是尚不存在的开发插件。
    let problems = &app.settings.listed.plugin_details_page[2].problems;
    assert!(problems.contains(&t!("settings-plugin-watch-limit", limit = 64)));
    delete_for_test(&dir).unwrap();
}
