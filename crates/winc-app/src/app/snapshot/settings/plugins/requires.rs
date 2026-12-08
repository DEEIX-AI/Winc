//! 插件需要的程序：运行命令前查找，找不到时命令不运行并提示，引用设置的项按设置的值查找。

use winc_config::plugin::Permission;

use super::*;
use crate::app::NoticeAction;

const LINT: &str = r#"{
    "id":"acme.lint","name":"Lint","version":"1.0.0","winc":">=0.2.0",
    "requires":[{"program":"sh"}],
    "permissions":["process"],"contributes":{"commands":[
        {"id":"lint","title":"Lint","command":"true","in":"background",
         "requires":[{"program":"winc-missing-ruff","message":"Install Ruff to lint.",
           "url":"https://docs.astral.sh/ruff/installation/"}]},
        {"id":"tidy","title":"Tidy","command":"true","in":"background"}
    ]}
}"#;

const PYTHON: &str = r#"{
    "id":"acme.python","name":"Python","version":"1.0.0","winc":">=0.2.0",
    "permissions":["process"],"contributes":{
        "settings":[{"key":"python","title":"Python","type":"file","default":""}],
        "commands":[
            {"id":"run","title":"Run","command":"true","in":"background",
             "requires":[{"program":"${setting:python}","fallback":"sh"}]},
            {"id":"check","title":"Check","command":"true","in":"background",
             "requires":[{"program":"${setting:python}","fallback":"winc-missing-python"}]}
        ]
    }
}"#;

/// 只装入插件 `id`（清单 `text`）并开启它，设置的值为 `values`。
fn enable(dir: &Path, (id, text): (&str, &str), values: &[(&str, &str)]) -> App {
    let root = dir.join("plugins");
    manifest(&root, "plugin", text);
    let mut app = app_with(dir, false);
    app.open_path(&dir.join("main.py"));
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert(id.into(), true);
    let saved = values
        .iter()
        .map(|&(key, value)| (key.into(), Json::String(value.into())));
    app.config
        .plugins_settings
        .insert(id.into(), saved.collect());
    app.state
        .approve_plugin(id, "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
    app
}

/// 运行第 `index` 个命令，返回它是否已在后台运行，以及随后的提示。
fn run(app: &mut App, index: usize) -> (bool, Option<(String, Option<String>)>) {
    app.notices.clear();
    let before = app.plugin_command_runs.background.len();
    assert!(app.run_plugin_command(index));
    let notice = (app.notices.top()).map(|notice| (notice.text.clone(), notice.detail.clone()));
    (app.plugin_command_runs.background.len() > before, notice)
}

fn missing(program: &str) -> String {
    t!("settings-plugin-required-missing", program = program)
}

#[cfg(unix)] // 用 `sh` 作为一定能在 `PATH` 中找到的程序
#[test]
fn a_missing_program_stops_the_command_with_a_notice_that_links_to_the_install_page() {
    let dir = search_folder("plugin-requires-missing");
    let mut app = enable(&dir, ("acme.lint", LINT), &[]);

    let detail = Some("Install Ruff to lint.".to_owned());
    assert_eq!(
        run(&mut app, 0),
        (false, Some((missing("winc-missing-ruff"), detail)))
    );
    assert_eq!(app.notices.kind(), Some(NoticeKind::Warning));
    let url = "https://docs.astral.sh/ruff/installation/".to_owned();
    assert_eq!(app.notices.action(), Some(&NoticeAction::OpenUrl(url)));
    // 插件的列表中的程序都能找到，没有自己列表的命令照常运行。
    assert_eq!(run(&mut app, 1), (true, None));
    delete_for_test(&dir).unwrap();
}

#[cfg(unix)] // 用 `sh` 作为一定能在 `PATH` 中找到的程序
#[test]
fn a_set_path_must_exist_and_an_empty_setting_looks_up_the_fallback_in_path() {
    let dir = search_folder("plugin-requires-setting");
    let set = "/winc-missing/bin/python3";
    let mut app = enable(&dir, ("acme.python", PYTHON), &[("python", set)]);
    assert_eq!(run(&mut app, 0), (false, Some((missing(set), None))));

    let mut app = enable(&dir, ("acme.python", PYTHON), &[("python", "")]);
    assert_eq!(run(&mut app, 0), (true, None));
    let fallback = missing("winc-missing-python");
    assert_eq!(run(&mut app, 1), (false, Some((fallback, None))));
    delete_for_test(&dir).unwrap();
}

const PINNED: &str = r#"{
    "id":"acme.pinned","name":"Pinned","version":"1.0.0","winc":">=0.2.0",
    "permissions":["process"],"contributes":{"commands":[
        {"id":"check","title":"Check","command":"true ${file:name}","in":"background",
         "requires":[{"program":"sh"}]}
    ]}
}"#;

#[cfg(unix)] // 用 `sh` 作为一定能在 `PATH` 中找到的程序
#[test]
fn a_command_waiting_for_its_lookup_keeps_the_tab_it_started_on() {
    let dir = search_folder("plugin-requires-pinned");
    let other = dir.join("other.py");
    winc_backend::fs::write(dir.join("main.py"), "a").unwrap();
    winc_backend::fs::write(&other, "b").unwrap();
    let mut app = enable(&dir, ("acme.pinned", PINNED), &[]);
    app.plugin_command_runs.requires.held = Some(Vec::new());

    // 查找期间切换到另一个标签，命令仍作用于开始查找时的文档。
    assert!(app.run_plugin_command(0));
    app.open_path(&other);
    let held = app.plugin_command_runs.requires.held.replace(Vec::new());
    for done in held.unwrap() {
        assert!(app.receive_plugin_requires(done));
    }
    let runs = &app.plugin_command_runs.background;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].entry.config.command, "true 'main.py'");

    // 开始查找时的标签已关闭，命令不运行。
    app.notices.clear();
    assert!(app.run_plugin_command(0));
    let id = app.editor.active().unwrap().id;
    app.editor.close_everywhere(id);
    let held = app.plugin_command_runs.requires.held.take();
    for done in held.unwrap() {
        assert!(app.receive_plugin_requires(done));
    }
    assert_eq!(app.plugin_command_runs.background.len(), 1);
    assert_eq!(app.notices.kind(), Some(NoticeKind::Warning));
    delete_for_test(&dir).unwrap();
}
