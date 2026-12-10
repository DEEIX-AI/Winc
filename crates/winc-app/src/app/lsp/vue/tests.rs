//! Vue 插件的位置与 Vue 项目判断的测试。

use super::*;

/// 返回本测试独用的空目录。
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("winc-vue-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    winc_config::files::canonicalize(&dir).unwrap()
}

/// 在 `dir` 中写入 `@vue/language-server` 包的清单，返回包目录。
fn package(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("package.json"), "{}").unwrap();
    dir.to_path_buf()
}

/// 插件包按三种安装布局找到：程序是指向包内的符号链接、包在程序目录下的 `node_modules`、
/// 包在上级目录的 `lib/node_modules`；都没有时报告找不到。初始化选项写明插件名、位置和语言。
#[test]
fn language_server_package_is_found_in_npm_layouts() {
    let dir = scratch("layouts");
    let beside = dir.join("npm");
    let found = package(&beside.join("node_modules/@vue/language-server"));
    let program = beside.join("vue-language-server.cmd");
    assert_eq!(language_server_package(&program), Some(found.clone()));

    let prefix = dir.join("prefix");
    let nested = package(&prefix.join("lib/node_modules/@vue/language-server"));
    let installed = prefix.join("bin/vue-language-server");
    assert_eq!(language_server_package(&installed), Some(nested));

    #[cfg(unix)]
    {
        let store = package(&dir.join("store/@vue/language-server"));
        let script = store.join("bin/vue-language-server.js");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "").unwrap();
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink(&script, bin.join("vue-language-server")).unwrap();
        let linked = language_server_package(&bin.join("vue-language-server"));
        assert_eq!(linked, Some(store));
    }
    assert_eq!(
        language_server_package(&dir.join("none/vue-language-server")),
        None
    );
    assert_eq!(
        plugin_options(&dir, &dir.join("none/vue-language-server")),
        Err(t!("lsp-vue-plugin-missing").to_owned())
    );

    let options = plugin_options(&dir, &program).unwrap();
    let options = winc_config::Json::parse(&options).unwrap();
    let plugin = &options.get("plugins").unwrap().as_array().unwrap()[0];
    let text = |field| plugin.get(field).and_then(winc_config::Json::as_str);
    assert_eq!(text("name"), Some(PLUGIN));
    assert_eq!(text("location"), found.to_str());
    let languages = plugin.get("languages").unwrap().as_array().unwrap();
    assert_eq!(languages[0].as_str(), Some("vue"));
    std::fs::remove_dir_all(dir).unwrap();
}
