//! 带 `discover` 的选项：打开菜单时查找，结果送回后补上各项，关闭菜单时取消查找。找不到的
//! 当前值标为未找到，浏览选中的路径标为自定义，须选择的输入一项也没有找到时提示所需程序。
//! 写了 `auto` 时「自动」写出它的值，值为空的引用代入运行主机的系统上的 `auto`。

use std::collections::BTreeMap;

use winc_config::plugin::{Permission, Platform, Reference};

use super::*;
use crate::app::input::context_menu::MenuEntry;
use crate::app::workspace::files::PickField;

const PYTHON: &str = r#"{
    "id":"acme.py","name":"Py","version":"1.0.0","winc":">=0.2.0",
    "permissions":["process"],"contributes":{
        "settings":[{"key":"interpreter","title":"Interpreter","type":"choice",
            "discover":{"files":[".venv/bin/python*","venv/bin/python*"],
                "command":{"command":"printf '/opt/py/3.12/bin/python\\tPython 3.12\\n'"},
                "browse":"file"}}],
        "inputs":[{"key":"runner","title":"Runner","type":"choice","required":true,
            "discover":{"path":["winc-missing-runner*"]}},
            {"key":"python","title":"Python","type":"choice","required":true,
             "default":"${setting:interpreter}","discover":{"files":["missing/python*"]}}],
        "commands":[
            {"id":"run","title":"Run","command":"true",
             "args":["${input:runner}","${input:python}"],"in":"background"},
            {"id":"lint","title":"Lint","command":"true","in":"background",
             "requires":[{"program":"winc-missing-runner","message":"Install the runner first.",
               "url":"https://example.com/runner"},
               {"program":"${setting:interpreter}","fallback":"winc-missing-python",
                "message":"Choose a Python interpreter."}]}
        ]
    }
}"#;

/// 解释器设置与运行器输入都写了 `auto`，测试命令直接启动解释器。
const AUTO: &str = r#"{
    "id":"acme.py","name":"Py","version":"1.0.0","winc":">=0.2.0",
    "permissions":["process"],"contributes":{
        "settings":[{"key":"interpreter","title":"Interpreter","type":"choice",
            "discover":{"files":[".venv/bin/python*"],"browse":"file",
                "auto":{"macos":"python3","linux":"python3.12","windows":"py"}}}],
        "inputs":[{"key":"runner","title":"Runner","type":"choice",
            "discover":{"path":["winc-missing-runner*"],"auto":"pytest"}}],
        "commands":[{"id":"test","title":"Test","in":"terminal","shell":false,
            "command":"${setting:interpreter}","args":["-m","${input:runner}","-q"]}]
    }
}"#;

const ROW: Setting = Setting::PluginValue(0, 0, SettingType::Choice);

/// 本机系统上解释器设置的 `auto`。
fn local_auto() -> &'static str {
    match Platform::LOCAL {
        Platform::Macos => "python3",
        Platform::Linux => "python3.12",
        Platform::Windows => "py",
    }
}

/// 载入插件并开启它，解释器设置保存为 `stored`。项目中有两个虚拟环境。
fn enable(dir: &Path, dark: bool, stored: &str) -> App {
    enable_with(dir, dark, stored, PYTHON)
}

/// 同 [`enable`]，插件清单为 `text`。
fn enable_with(dir: &Path, dark: bool, stored: &str, text: &str) -> App {
    let plugins = dir.join("plugins");
    manifest(&plugins, "py", text);
    for venv in [".venv/bin/python3", "venv/bin/python"] {
        let path = dir.join(venv);
        winc_backend::fs::create_dir_all(path.parent().unwrap()).unwrap();
        winc_backend::fs::write(&path, b"").unwrap();
    }
    let mut app = app_with(dir, dark);
    app.open_path(&dir.join("src/main.rs"));
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("acme.py".into(), true);
    let saved = [("interpreter".into(), Json::String(stored.into()))];
    (app.config.plugins_settings).insert("acme.py".into(), saved.into_iter().collect());
    app.state
        .approve_plugin("acme.py", "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    app
}

/// 在插件设置页中打开解释器的选项菜单。
fn open_menu(app: &mut App) {
    app.open_plugin_settings(0);
    app.settings.motion = None;
    app.settings.selected = ROW;
    app.settings_activate();
    let open = app.overlays.context_menu.as_ref().map(|menu| &menu.target);
    assert_eq!(open, Some(&MenuTarget::PluginChoice(ROW)));
}

/// 打开着的菜单中各项的文字与下方的小字。
fn labels(app: &App) -> Vec<(String, Option<String>)> {
    let menu = app.overlays.context_menu.as_ref().unwrap();
    (menu.entries.iter())
        .filter_map(|entry| match entry {
            MenuEntry::Item(command, _) => Some(app.menu_label(*command)),
            _ => None,
        })
        .map(|label| (label.title, label.subtitle))
        .collect()
}

/// 点击输入对话框中第 `index` 个字段，打开它的选项菜单。
fn open_field_menu(app: &mut App, index: usize) {
    let control = app.plugin_input_layout().rows[index].control;
    click(
        app,
        (control.x + control.w / 2.0, control.y + control.h / 2.0),
    );
    let open = app.overlays.context_menu.as_ref().map(|menu| &menu.target);
    assert_eq!(open, Some(&MenuTarget::PluginInputChoice(index)));
}

fn plain(title: &str) -> (String, Option<String>) {
    (title.to_owned(), None)
}

fn noted(title: &str, note: &str) -> (String, Option<String>) {
    (title.to_owned(), Some(note.to_owned()))
}

fn stored(app: &App) -> &Json {
    &app.config.plugins_settings["acme.py"]["interpreter"]
}

#[cfg(unix)] // 列出命令用 `printf` 输出值与显示文字
#[test]
fn the_menu_lists_the_stored_value_at_once_and_fills_in_when_the_lookup_ends() {
    let gone = "/winc-missing/python3";
    for (dark, searching, filled) in [
        (
            false,
            "plugin-discover-searching-light",
            "plugin-discover-filled-light",
        ),
        (
            true,
            "plugin-discover-searching-dark",
            "plugin-discover-filled-dark",
        ),
    ] {
        let dir = search_folder("plugin-discover-menu");
        let mut app = enable(&dir, dark, gone);
        let root = app.editor.root().unwrap().to_path_buf();
        open_menu(&mut app);
        let (auto, browse) = (
            plain(t!("settings-plugin-choice-auto")),
            plain(t!("settings-plugin-choice-browse")),
        );
        let searching_row = plain(t!("settings-plugin-choice-searching"));
        assert_eq!(
            labels(&app),
            [auto.clone(), plain(gone), searching_row, browse.clone()]
        );
        shoot_if_asked(&mut app, searching);

        app.run_discover_work();
        let at = |path: &str| root.join(path).to_string_lossy().into_owned();
        let venv = at(".venv/bin/python3");
        let python = "/opt/py/3.12/bin/python";
        let not_found = t!("settings-plugin-choice-not-found");
        assert_eq!(
            labels(&app),
            [
                auto,
                noted(gone, not_found),
                plain(".venv/bin/python3"),
                plain("venv/bin/python"),
                noted("Python 3.12", python),
                browse,
            ]
        );
        assert_eq!(app.discover_checked(1), Some(true));
        shoot_if_asked(&mut app, filled);

        app.run_menu_command(MenuCommand::PluginPick(2));
        assert_eq!(stored(&app), &Json::String(venv));
        // 设置页中收起的控件同样写短路径。
        let text = app.plugin_value_text(ROW);
        assert_eq!(text.as_deref(), Some(".venv/bin/python3"));
        assert!(!app.discovering());
        delete_for_test(&dir).unwrap();
    }
}

#[test]
fn closing_the_menu_cancels_the_lookup_and_drops_late_results() {
    let dir = search_folder("plugin-discover-cancel");
    let mut app = enable(&dir, false, "");
    open_menu(&mut app);
    let cancel = app.discover_cancel().unwrap();
    assert!(!cancel.is_cancelled());
    app.overlays.context_menu = None;
    app.tick();
    assert!(cancel.is_cancelled());
    assert!(!app.discovering());
    delete_for_test(&dir).unwrap();
}

#[test]
fn a_browsed_path_is_stored_and_listed_as_custom() {
    let dir = search_folder("plugin-discover-browse");
    let mut app = enable(&dir, false, "");
    let picked = dir.join("tools/python");
    winc_backend::fs::create_dir_all(picked.parent().unwrap()).unwrap();
    winc_backend::fs::write(&picked, b"").unwrap();
    let pick = Pick::PluginInputFile {
        field: PickField::Setting(Box::new(ROW)),
        dir: None,
        extensions: Box::default(),
    };
    app.on_picked(pick, Some(picked.clone()));
    let path = picked.to_string_lossy().into_owned();
    assert_eq!(stored(&app), &Json::String(path.clone()));

    open_menu(&mut app);
    app.run_discover_work();
    let custom = t!("settings-plugin-choice-custom");
    assert_eq!(labels(&app)[1], noted("tools/python", custom));
    assert_eq!(app.discover_checked(1), Some(true));
    delete_for_test(&dir).unwrap();
}

#[test]
fn a_required_input_with_nothing_found_explains_the_missing_program() {
    for (dark, name) in [
        (false, "plugin-discover-required-light"),
        (true, "plugin-discover-required-dark"),
    ] {
        let dir = search_folder("plugin-discover-required");
        let mut app = enable(&dir, dark, "");
        assert!(app.run_plugin_command(0));
        open_field_menu(&mut app, 0);
        let auto = plain(t!("settings-plugin-choice-auto"));
        let searching = plain(t!("settings-plugin-choice-searching"));
        assert_eq!(labels(&app), [auto.clone(), searching]);

        app.run_discover_work();
        let missing = t!(
            "settings-plugin-required-missing",
            program = "winc-missing-runner"
        );
        let install = plain(t!("format-install-link"));
        let hint = "Install the runner first.";
        assert_eq!(labels(&app), [auto, noted(&missing, hint), install]);
        let dialog = app.overlays.plugin_input.as_ref().unwrap();
        let need = dialog.fields[0].missing.as_ref().unwrap();
        assert_eq!(need.url.as_deref(), Some("https://example.com/runner"));
        assert!(app.plugin_input_layout().rows[0].error.is_some());
        shoot_if_asked(&mut app, name);

        // 跟随设置的输入取引用该设置的一项，设置为空时提示 `fallback`。
        app.overlays.context_menu = None;
        open_field_menu(&mut app, 1);
        app.run_discover_work();
        let missing = t!(
            "settings-plugin-required-missing",
            program = "winc-missing-python"
        );
        let auto = plain(t!("settings-plugin-choice-auto"));
        let hint = "Choose a Python interpreter.";
        assert_eq!(labels(&app), [auto, noted(&missing, hint)]);
        delete_for_test(&dir).unwrap();
    }
}

#[test]
fn an_empty_choice_with_auto_runs_the_auto_value_of_the_host_system() {
    let dir = search_folder("plugin-discover-auto-run");
    let mut app = enable_with(&dir, false, "", AUTO);
    app.config.terminal_enabled = Some(true);
    assert!(app.run_plugin_command(0));
    let dialog = app.overlays.plugin_input.as_ref().unwrap();
    let local = local_auto();
    assert_eq!(
        dialog.command_preview().unwrap(),
        format!("{local} -m pytest -q")
    );
    app.submit_plugin_input();
    // 程序是本机系统上的 `auto`，单独作为一项的空输入代入 `auto`，不被去掉。
    let runs = app.terminal.queued_run_configs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, ["-m", "pytest", "-q"]);
    let program = match Platform::LOCAL {
        Platform::Windows => "py.exe",
        _ => local,
    };
    assert!(runs[0].command.contains(program), "{}", runs[0].command);
    let command = &app.plugin_commands()[0];
    let setting = Reference::Setting("interpreter");
    let windows = command.auto(setting, &BTreeMap::new(), Some(Platform::Windows));
    assert_eq!(windows, Some("py"));
    delete_for_test(&dir).unwrap();
}

#[test]
fn the_auto_entry_names_the_auto_value_of_the_host_system() {
    for (dark, name) in [(false, "discover-auto-light"), (true, "discover-auto-dark")] {
        let dir = search_folder("plugin-discover-auto");
        let mut app = enable_with(&dir, dark, "", AUTO);
        open_menu(&mut app);
        app.run_discover_work();
        let auto = t!("settings-plugin-choice-auto-value", value = local_auto());
        let browse = plain(t!("settings-plugin-choice-browse"));
        let venv = [".venv", "bin", "python3"].join(std::path::MAIN_SEPARATOR_STR);
        assert_eq!(labels(&app), [plain(&auto), plain(&venv), browse]);
        assert_eq!(app.discover_checked(0), Some(true));
        shoot_if_asked(&mut app, name);
        assert_eq!(app.plugin_value_text(ROW).as_deref(), Some(auto.as_str()));
        delete_for_test(&dir).unwrap();
    }
}

#[test]
fn a_menu_opened_while_the_page_scrolls_is_drawn() {
    let dir = search_folder("plugin-discover-scrolling");
    let mut app = enable(&dir, false, "");
    app.open_plugin_settings(0);
    app.settings.motion = None;
    app.settings_scroll_by(-1.0);
    paint_once(&mut app);
    assert!(app.settings.scroll_base.is_some());
    app.settings.selected = ROW;
    app.settings_activate();
    paint_once(&mut app);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    let level = &menu.popup.as_ref().unwrap().levels[0];
    assert!(level.rect.h > 0.0, "{:?}", level.rect);
    delete_for_test(&dir).unwrap();
}
