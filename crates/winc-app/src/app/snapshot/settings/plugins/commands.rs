//! 验证后台插件命令对文档和保存流程的影响。

use winc_config::plugin::Permission;
use winc_editor::shell::BackgroundOutput;

use super::*;

fn enable(app: &mut App, dir: &Path, commands: &str) {
    enable_with(app, dir, &format!(r#"{{"commands":{commands}}}"#));
}

/// 启用只有 `contributes` 的插件。
fn enable_with(app: &mut App, dir: &Path, contributes: &str) {
    let root = dir.join("plugins");
    manifest(
        &root,
        "commands",
        &format!(
            r#"{{
                "id":"commands","name":"Commands","version":"1.0.0","winc":">=0.2.0",
                "permissions":["process"],"contributes":{contributes}
            }}"#
        ),
    );
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("commands".into(), true);
    app.state
        .approve_plugin("commands", "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));
}

fn finish(app: &mut App, stdout: &str) {
    let run = app.plugin_command_runs.background.pop_front().unwrap();
    let done = run.command.finish(
        run.entry.config.name,
        run.problems,
        BackgroundOutput {
            stdout: stdout.into(),
            stderr: String::new(),
            failure: None,
            exit: winc_editor::shell::BackgroundExit::Code(0),
        },
    );
    app.finish_background_plugin_command(done);
}

#[test]
fn replace_selection_is_one_undo_step_and_drops_output_when_the_document_changes() {
    let dir = search_folder("plugin-replace-selection");
    let path = dir.join("transform.txt");
    winc_backend::fs::write(&path, "a cafe z").unwrap();
    let mut app = app_with(&path, false);
    enable(
        &mut app,
        &dir,
        r#"[
        {"id":"transform","title":"Transform","command":"tool","in":"background",
         "stdin":"selection","output":"replaceSelection","save":"file"}
    ]"#,
    );

    let selection = winc_core::Selection::new(2, 6);
    app.editor.active_mut().unwrap().selection = selection;
    app.run(winc_editor::Command::Insert("café".to_owned()));
    app.editor.active_mut().unwrap().selection = selection;
    assert!(app.run_plugin_command(0));
    assert_eq!(winc_backend::fs::read_to_string(&path).unwrap(), "a café z");
    assert_eq!(
        app.plugin_command_runs.background[0].command.input,
        "café".as_bytes()
    );
    finish(&mut app, "tea\r\n");
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    assert_eq!(text(&app), "a tea z");
    app.run(winc_editor::Command::Undo);
    assert_eq!(text(&app), "a café z");

    app.editor.active_mut().unwrap().selection = selection;
    assert!(app.run_plugin_command(0));
    app.run(winc_editor::Command::Insert("cake".to_owned()));
    finish(&mut app, "discard this\n");
    assert_eq!(text(&app), "a cake z");
    delete_for_test(&dir).unwrap();
}

#[test]
fn save_commands_coalesce_per_file_and_use_the_saved_document() {
    let dir = search_folder("plugin-run-on-save");
    let first = dir.join("short.rs");
    let second = dir.join("other.rs");
    winc_backend::fs::write(&second, "another file").unwrap();
    let mut app = app_with(&first, false);
    let first_id = app.editor.active().unwrap().id;
    app.open_path(&second);
    let second_id = app.editor.active().unwrap().id;
    enable(
        &mut app,
        &dir,
        r#"[
        {"id":"check","title":"Check","command":"tool","args":["${file:name}","${file:line}"],
         "in":"background","runOnSave":{"extensions":["rs"]}}
    ]"#,
    );

    for _ in 0..3 {
        assert!(app.save_document(first_id, None));
    }
    assert!(app.save_document(second_id, None));
    assert_eq!(app.plugin_command_runs.background.len(), 2);
    assert_eq!(
        app.plugin_command_runs.background[0].entry.config.args,
        ["short.rs", "1"]
    );
    assert_eq!(
        app.plugin_command_runs.background[1].entry.config.args,
        ["other.rs", "1"]
    );

    finish(&mut app, "");
    assert_eq!(app.plugin_command_runs.background.len(), 2);
    assert_eq!(
        app.plugin_command_runs.background[1].entry.config.args,
        ["short.rs", "1"]
    );
    finish(&mut app, "");
    finish(&mut app, "");
    assert!(app.plugin_command_runs.background.is_empty());
    delete_for_test(&dir).unwrap();
}

#[test]
fn a_successful_notify_command_shows_its_output() {
    let dir = search_folder("plugin-notify-output");
    let path = dir.join("main.txt");
    winc_backend::fs::write(&path, "x").unwrap();
    let mut app = app_with(&path, false);
    enable(
        &mut app,
        &dir,
        r#"[{"id":"count","title":"Count","command":"tool","in":"background"}]"#,
    );
    assert!(app.run_plugin_command(0));
    app.notices.take_text();
    finish(&mut app, "\n42 words\n");
    assert_eq!(app.notices.take_text().as_deref(), Some("Count · 42 words"));
    delete_for_test(&dir).unwrap();
}

#[test]
fn a_saving_command_in_run_on_save_runs_once() {
    let dir = search_folder("plugin-save-once");
    let path = dir.join("main.rs");
    winc_backend::fs::write(&path, "fn main() {}\n").unwrap();
    let mut app = app_with(&path, false);
    enable(
        &mut app,
        &dir,
        r#"[{"id":"check","title":"Check","command":"tool","in":"background","save":"file",
            "runOnSave":{"extensions":["rs"]}}]"#,
    );
    app.run(winc_editor::Command::Insert("x".to_owned()));
    assert!(app.run_plugin_command(0));
    assert!(!app.editor.active().unwrap().is_dirty());
    assert_eq!(app.plugin_command_runs.background.len(), 1);
    finish(&mut app, "");
    assert!(app.plugin_command_runs.background.is_empty());
    delete_for_test(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn background_commands_use_posix_quoting_whatever_the_terminal_shell() {
    let dir = search_folder("plugin-background-shell");
    let path = dir.join("it's.txt");
    winc_backend::fs::write(&path, "x").unwrap();
    let mut app = app_with(&path, false);
    app.config.terminal_shell = Some("/usr/local/bin/fish".into());
    enable(
        &mut app,
        &dir,
        r#"[{"id":"show","title":"Show","command":"tool ${file:name}","in":"background"}]"#,
    );
    assert!(app.run_plugin_command(0));
    assert_eq!(
        app.plugin_command_runs.background[0].entry.config.command,
        r"tool 'it'\''s.txt'"
    );
    delete_for_test(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn direct_background_commands_spawn_the_program_with_raw_arguments() {
    let dir = search_folder("plugin-direct-command");
    let path = dir.join("it's.txt");
    winc_backend::fs::write(&path, "x").unwrap();
    let mut app = app_with(&path, false);
    enable(
        &mut app,
        &dir,
        r#"[{"id":"show","title":"Show","command":"tool","args":["${file:name}"],
            "shell":false,"in":"background"}]"#,
    );
    assert!(app.run_plugin_command(0));
    let run = &app.plugin_command_runs.background[0];
    assert_eq!(run.command.program.as_deref(), Some("tool"));
    assert_eq!(run.entry.config.args, ["it's.txt"]);
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_folder_variables_point_into_the_installed_plugin() {
    let dir = search_folder("plugin-folder-variable");
    let path = dir.join("a.txt");
    winc_backend::fs::write(&path, "x").unwrap();
    let mut app = app_with(&path, false);
    enable(
        &mut app,
        &dir,
        r#"[{"id":"run","title":"Run","command":"sh","args":["${plugin:dir}/run.sh"],
            "cwd":"${plugin:dir}","shell":false,"in":"background"}]"#,
    );
    assert!(app.run_plugin_command(0));
    let folder = dir.join("plugins").join("commands");
    let config = &app.plugin_command_runs.background[0].entry.config;
    assert_eq!(config.args, [format!("{}/run.sh", folder.display())]);
    assert_eq!(config.cwd.as_deref(), folder.to_str());
    delete_for_test(&dir).unwrap();
}

#[test]
fn nearest_markers_are_looked_up_above_the_file_before_the_command_runs() {
    let dir = search_folder("plugin-nearest-marker");
    let nested = dir.join("pkg").join("src");
    winc_backend::fs::create_dir_all(&nested).unwrap();
    winc_backend::fs::write(dir.join("pkg").join("package.json"), "{}").unwrap();
    let file = nested.join("a.ts");
    winc_backend::fs::write(&file, "x").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&file);
    enable(
        &mut app,
        &dir,
        r#"[{"id":"run","title":"Run","command":"tool","args":["${file:nearest:package.json}"],
            "cwd":"${file:nearest:Cargo.toml}","shell":false,"in":"background"},
            {"id":"miss","title":"Miss","command":"tool ${file:nearest:deno.json}",
            "in":"background"}]"#,
    );
    assert!(app.run_plugin_command(0));
    let config = &app.plugin_command_runs.background[0].entry.config;
    assert_eq!(config.args, [dir.join("pkg").to_str().unwrap()]);
    assert_eq!(config.cwd.as_deref(), dir.to_str());
    assert!(!app.run_plugin_command(1));
    assert!(app.notices.take_text().unwrap().contains("deno.json"));
    assert_eq!(app.plugin_command_runs.background.len(), 1);
    delete_for_test(&dir).unwrap();
}

#[test]
fn queued_terminal_runs_survive_setting_changes_and_report_removal() {
    let dir = search_folder("plugin-queued-run");
    let path = dir.join("main.txt");
    winc_backend::fs::write(&path, "x").unwrap();
    let mut app = app_with(&path, false);
    app.config.terminal_enabled = Some(true);
    let root = dir.join("plugins");
    manifest(
        &root,
        "commands",
        r#"{
            "id":"commands","name":"Commands","version":"1.0.0","winc":">=0.2.0",
            "permissions":["process"],"contributes":{
                "settings":[{"key":"flag","title":"Flag","type":"string","default":"a"}],
                "commands":[{"id":"show","title":"Show","command":"tool ${setting:flag}",
                    "in":"terminal"}]
            }
        }"#,
    );
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("commands".into(), true);
    app.state
        .approve_plugin("commands", "1.0.0", &[Permission::Process]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(root, &[], || true))));

    assert!(app.run_plugin_command(0));
    assert_eq!(app.terminal.queued_run_configs().len(), 1);
    let settings = app.config.plugins_settings.entry("commands".into());
    settings
        .or_default()
        .insert("flag".into(), Json::String("b".into()));
    app.refresh_plugins();
    assert!(
        app.terminal.queued_run_configs()[0]
            .command
            .ends_with("'a'")
    );
    assert!(app.notices.take_text().is_none());

    app.config.plugins_active.insert("commands".into(), false);
    app.refresh_plugins();
    assert!(app.terminal.queued_run_configs().is_empty());
    assert!(app.notices.take_text().unwrap().contains("Show"));
    delete_for_test(&dir).unwrap();
}

#[test]
fn nearest_lookups_in_flight_together_all_run() {
    let dir = search_folder("plugin-nearest-queue");
    winc_backend::fs::write(dir.join("Cargo.toml"), "").unwrap();
    let file = dir.join("main.rs");
    winc_backend::fs::write(&file, "x").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&file);
    enable(
        &mut app,
        &dir,
        r#"[{"id":"check","title":"Check","command":"cargo check","in":"background",
            "cwd":"${file:nearest:Cargo.toml}"},
            {"id":"clippy","title":"Clippy","command":"cargo clippy","in":"background",
            "cwd":"${file:nearest:Cargo.toml}"}]"#,
    );
    let commands: Vec<_> = (0..2)
        .map(|index| app.plugin_command(index).unwrap().clone())
        .collect();
    let loads: Vec<_> = (commands.iter())
        .map(|command| {
            let target = crate::app::plugins::PluginTarget::Active;
            let inputs = std::collections::BTreeMap::new();
            app.queue_plugin_nearest(command, target, &inputs, false, dir.clone(), None)
        })
        .collect();
    let found: Vec<_> = loads.into_iter().map(|load| load()).collect();
    for done in found.into_iter().rev() {
        assert!(app.receive_plugin_nearest(done));
    }
    let lines: Vec<_> = (app.plugin_command_runs.background.iter())
        .map(|run| program_args(&run.entry.config.command, "cargo").map(str::to_owned))
        .collect();
    assert_eq!(lines, [Some("clippy".to_owned()), Some("check".to_owned())]);
    delete_for_test(&dir).unwrap();
}

#[test]
fn a_printed_folder_opens_here_or_in_a_new_window_and_only_inside_the_working_directory() {
    use crate::layout::PluginInputPart;
    use crate::winc::{Request, Winc};

    let dir = search_folder("plugin-open-folder");
    let parent = dir.join("clones");
    winc_backend::fs::create_dir_all(parent.join("repo")).unwrap();
    winc_backend::fs::write(parent.join("notes.txt"), "").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&dir, parent.join("up")).unwrap();
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(blank_app(false));
    enable_with(
        winc.app(key),
        &dir,
        r#"{
            "inputs":[{"key":"parent","title":"Parent","type":"folder"}],
            "commands":[{"id":"clone","title":"Clone","command":"tool","cwd":"${input:parent}",
                         "in":"background","output":"openFolder"}]
        }"#,
    );
    let run = |winc: &mut Winc, stdout: &str| {
        let app = winc.app(key);
        assert!(app.run_plugin_command(0));
        if let Some(dialog) = app.overlays.plugin_input.as_mut() {
            dialog.focus = PluginInputPart::Field(0);
            dialog.fields[0].text.set_text(parent.to_str().unwrap());
            app.plugin_input_field_changed();
            app.submit_plugin_input();
        }
        let cwd = &app.plugin_command_runs.background[0].entry.config.cwd;
        assert_eq!(cwd.as_deref(), parent.to_str());
        app.notices.take_text();
        finish(app, stdout);
        let notice = app.notices.take_text();
        (notice, winc.settle_for_test().0)
    };

    // 没有打开文件夹：在本窗口打开最后一个非空行所指的文件夹。
    let printed = format!(
        "Cloning into 'repo'...\n{}\n\n",
        parent.join("repo").display()
    );
    assert_eq!(run(&mut winc, &printed), (None, Vec::new()));
    let repo = winc_config::files::canonicalize(parent.join("repo")).unwrap();
    assert_eq!(winc.app(key).editor.root(), Some(repo.as_path()));

    // 已经打开了文件夹：相对于工作目录的路径在新窗口中打开，本窗口不变。
    let opened = (None, vec![Request::NewWindow(Some(parent.join("repo")))]);
    assert_eq!(run(&mut winc, "repo"), opened);
    assert_eq!(winc.app(key).editor.root(), Some(repo.as_path()));

    let outside = |path: &str| t!("settings-plugin-command-output-folder-outside", path = path);
    let missing = |path: &str| t!("settings-plugin-command-output-folder-missing", path = path);
    let empty = t!("settings-plugin-command-output-folder-empty").to_owned();
    let mut refused = vec![
        ("..", outside("..")),
        (dir.to_str().unwrap(), outside(dir.to_str().unwrap())),
        ("notes.txt", missing("notes.txt")),
        ("missing", missing("missing")),
        (" \n", empty),
    ];
    if cfg!(unix) {
        refused.push(("up", outside("up")));
    }
    for (printed, message) in refused {
        assert_eq!(
            run(&mut winc, printed),
            (Some(message), Vec::new()),
            "{printed}"
        );
    }
    assert_eq!(winc.app(key).editor.root(), Some(repo.as_path()));
    delete_for_test(&dir).unwrap();
}
