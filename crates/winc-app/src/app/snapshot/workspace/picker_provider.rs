//! 插件选取器的让位测试：内置前缀（`>` 命令、`@` 符号、`#` 工作区符号、`:` 位置）与命令面板
//! 优先于选取器，经专用目标打开、不随输入切换的选取器也让位。

use std::sync::Arc;

use winc_config::plugin::Permission;

use super::*;
use crate::app::plugins::PluginCatalog;

/// 装入并开启声明一个选取器的插件 `acme.pickers`：触发前缀 `?`，load 模式。命令的程序不存在，
/// 取回的候选为空，这里只考察面板状态的切换。
fn provider_app(dir: &Path) -> App {
    let root = dir.join("plugins");
    let folder = root.join("acme.pickers");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("plugin.json"),
        br#"{"id":"acme.pickers","name":"Pickers","version":"1.0.0","winc":">=0.2.0",
        "permissions":["process"],"contributes":{"pickerProviders":[{
            "id":"endpoints","title":"Endpoints","trigger":"?","mode":"load",
            "command":{"command":"winc-picker-missing-tool"},
            "accept":{"command":"winc-picker-missing-tool"}}]}}"#,
    )
    .unwrap();
    let mut app = app_with(dir, false);
    app.config.plugins_enabled = Some(true);
    app.config
        .plugins_active
        .insert("acme.pickers".into(), true);
    app.state
        .approve_plugin("acme.pickers", "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app
}

/// 经专用目标打开的选取器不随输入切换（`?` 仍被当作触发前缀而非离开），但输入内置前缀或直接
/// 打开命令面板时让位，回车执行命令而不是选取器的接受命令。
#[test]
fn a_sticky_picker_leaves_for_builtin_prefixes_and_the_palette() {
    let dir = sample_folder("picker-provider-yields");
    let mut app = provider_app(&dir);

    assert!(app.open_picker_provider("picker:acme.pickers.endpoints"));
    assert!(app.overlays.picker.provider.is_some());
    // 输入触发前缀 `?` 不离开选取器。
    app.overlays.picker.input.set_text("?");
    app.picker_refresh();
    assert!(app.overlays.picker.provider.is_some());

    // 键入内置前缀 `>`：离开选取器，进入命令面板。
    app.overlays.picker.input.set_text(">tool");
    app.picker_refresh();
    assert!(app.overlays.picker.provider.is_none());
    assert!(app.picker_lists_commands());
    app.close_picker();

    // 命令面板（`⇧⌘P`）直接打开时同样让选取器让位。
    assert!(app.open_picker_provider("picker:acme.pickers.endpoints"));
    app.open_palette();
    assert!(app.overlays.picker.provider.is_none());
    assert!(app.picker_lists_commands());
    app.close_picker();

    let _ = std::fs::remove_dir_all(&dir);
}

/// 触发前缀进入的选取器只在前缀输着时停留：前缀改写后回到文件列表。
#[test]
fn a_triggered_picker_follows_its_prefix() {
    let dir = sample_folder("picker-provider-trigger");
    let mut app = provider_app(&dir);

    app.open_file_picker(false);
    app.overlays.picker.input.set_text("?");
    app.picker_refresh();
    assert!(app.overlays.picker.provider.is_some());
    // 键入查询：仍在选取器中。
    app.overlays.picker.input.set_text("?user");
    app.picker_refresh();
    assert!(app.overlays.picker.provider.is_some());
    // 删掉触发前缀：回到文件列表。
    app.overlays.picker.input.set_text("user");
    app.picker_refresh();
    assert!(app.overlays.picker.provider.is_none());
    assert!(!app.picker_lists_commands());
    app.close_picker();

    let _ = std::fs::remove_dir_all(&dir);
}
