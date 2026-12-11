//! 文件与文件夹输入的候选默认值：按项目目录下的检查结果选取，随目录变化更新。

use std::collections::BTreeMap;

use winc_config::plugin::Permission;

use super::*;

const MANIFEST: &str = r#"{
    "id": "acme.run",
    "name": "Run Project",
    "version": "1.0.0",
    "winc": ">=0.2.0",
    "permissions": [{"kind": "process", "command": "python"}],
    "contributes": {
        "inputs": [
            {"key": "entry", "title": "Entry file", "type": "file", "extensions": ["py"],
             "default": ["main.py", "app.py", "src/*/__main__.*"]},
            {"key": "out", "title": "Output folder", "type": "folder",
             "default": ["build", "dist"]}
        ],
        "commands": [
            {"id": "run", "title": "Run Project", "command": "python",
             "args": ["${input:entry}", "${input:out}"], "in": "terminal"}
        ]
    }
}"#;

fn shown(app: &App) -> Vec<String> {
    let dialog = app.overlays.plugin_input.as_ref().unwrap();
    dialog
        .fields
        .iter()
        .map(|field| field.text.text().to_owned())
        .collect()
}

#[test]
fn plugin_input_candidates_follow_project_files() {
    let dir = search_folder("plugin-input-candidates");
    let plugins = dir.join("plugins");
    manifest(&plugins, "run", MANIFEST);
    let write = |path: &str| {
        let path = dir.join(path);
        winc_backend::fs::create_dir_all(path.parent().unwrap()).unwrap();
        winc_backend::fs::write(&path, b"").unwrap();
    };
    // 种类或扩展名不符的路径不算匹配：main.py 是目录，build 是文件，a 下的入口不是 .py。
    winc_backend::fs::create_dir_all(dir.join("main.py")).unwrap();
    winc_backend::fs::create_dir_all(dir.join("dist")).unwrap();
    write("build");
    write("src/a/__main__.txt");
    write("src/c/__main__.py");
    write("src/b/__main__.py");
    write("short.rs");

    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.config.plugins_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config.plugins_active.insert("acme.run".into(), true);
    let grants = [Permission::Program("python".into())];
    app.state.approve_plugin("acme.run", "1.0.0", &grants);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    let root = app.editor.root().unwrap().to_path_buf();

    // `*` 的多个匹配按名称顺序尝试，跳过种类或扩展名不符的条目。
    assert!(app.run_plugin_command(0));
    assert_eq!(shown(&app), ["src/b/__main__.py", "dist"]);
    app.close_plugin_input();

    // 加载后新建的文件在检查结果更新后成为默认值，靠前的候选路径优先。
    write("app.py");
    app.apply_changes(winc_editor::Changes {
        paths: vec![dir.join("app.py")],
        ..Default::default()
    });
    assert!(app.run_plugin_command(0));
    assert_eq!(shown(&app), ["app.py", "dist"]);

    // 提交与默认值相同的值时不记住任何字段，命令得到绝对路径。
    app.overlays.plugin_input.as_mut().unwrap().remember = true;
    app.submit_plugin_input();
    let args = |app: &App| {
        app.terminal
            .queued_run_configs()
            .last()
            .unwrap()
            .args
            .clone()
    };
    let absolute = |path: &str| root.join(path).to_string_lossy().into_owned();
    assert_eq!(args(&app), [absolute("app.py"), absolute("dist")]);
    assert_eq!(
        app.state.plugin_inputs(Some(&root), "acme.run"),
        Some(&BTreeMap::new())
    );

    // 已确认的项目不显示对话框，按当时的候选匹配运行。
    delete_for_test(&dir.join("dist")).unwrap();
    delete_for_test(&dir.join("build")).unwrap();
    winc_backend::fs::create_dir_all(dir.join("build")).unwrap();
    app.apply_changes(winc_editor::Changes {
        paths: vec![dir.join("dist"), dir.join("build")],
        ..Default::default()
    });
    assert!(app.run_plugin_command(0));
    assert!(app.overlays.plugin_input.is_none());
    assert_eq!(args(&app), [absolute("app.py"), absolute("build")]);

    // 没有候选路径匹配时字段没有默认值，必填字段为空，改为显示对话框。
    delete_for_test(&dir.join("app.py")).unwrap();
    delete_for_test(&dir.join("src")).unwrap();
    app.apply_changes(winc_editor::Changes {
        paths: vec![dir.join("app.py"), dir.join("src")],
        ..Default::default()
    });
    assert!(app.run_plugin_command(0));
    assert_eq!(shown(&app), ["", "build"]);
    assert!(!app.overlays.plugin_input.as_ref().unwrap().all_valid());
    delete_for_test(&dir).unwrap();
}
