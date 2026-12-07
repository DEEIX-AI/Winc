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
