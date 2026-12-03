//! 「选择 Python 解释器」的测试：列表中找到的解释器、筛选和输入路径，选择后运行按钮和新建的
//! 终端使用它，改回「自动选择」后恢复按项目选择。

use super::*;
use crate::app::terminal::python::TermPython;
use crate::keymap::Action;
use winc_pty::protocol::ToHelper;

/// 在 `dir` 中建一个虚拟环境 `name`，返回其中的解释器。
fn venv(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let python = dir.join(name).join("bin/python");
    std::fs::create_dir_all(python.parent().unwrap()).unwrap();
    std::fs::write(dir.join(name).join("pyvenv.cfg"), "version = 3.12.1\n").unwrap();
    std::fs::write(&python, "").unwrap();
    python
}

/// 面板中各行的名字。
fn titles(app: &App) -> Vec<String> {
    let picker = &app.overlays.picker;
    let list = picker.python.as_ref().expect("列出解释器");
    (picker.hits.iter())
        .filter_map(|&hit| list.row(hit))
        .map(|row| list.title(row))
        .collect()
}

#[cfg(unix)]
#[test]
fn the_chosen_interpreter_runs_scripts_and_loads_in_terminals() {
    let dir = sample_folder("python-interpreter");
    std::fs::write(dir.join("main.py"), "print('hi')\n").unwrap();
    let mut app = app_with(&dir.join("main.py"), false);
    app.config.terminal_enabled = Some(true);
    let root = app.editor.root().unwrap().to_path_buf();
    venv(&root, ".venv");
    let api = venv(&root, "api/venv");

    assert!(app.run_action(Action::SelectPythonInterpreter));
    let shown = titles(&app);
    assert_eq!(
        shown[..3],
        [
            "自动选择",
            "Python 3.12.1 (.venv)",
            "Python 3.12.1 (api/venv)"
        ]
    );
    // 没有选择过：停在「自动选择」上。
    assert_eq!(app.overlays.picker.selected, 0);
    app.overlays.picker.input.set_text("api");
    app.picker_refresh();
    assert_eq!(titles(&app), ["Python 3.12.1 (api/venv)"]);
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(app.chosen_python(), Some(api.clone()));

    // 运行按钮用选择的解释器；新建的终端加载它所在的环境，不再询问。
    let log = app.attach_recording_helper(&dir);
    app.run_active_file();
    app.relayout();
    let sent = app.sent_to_helper(&log);
    let line = sent.iter().find_map(|m| match m {
        ToHelper::Spawn { args, .. } => Some(String::from_utf8_lossy(args.last()?).into_owned()),
        _ => None,
    });
    let expected = format!("{} ", api.display());
    assert!(
        line.as_deref().is_some_and(|l| l.starts_with(&expected)),
        "{line:?}"
    );
    app.terminal.want = vec![Vec::new()];
    let env = root.join("api/venv");
    assert_eq!(app.python_choices(), Some(vec![TermPython::Chosen(env)]));

    // 输入路径：列出这个解释器；选中后同样记下。
    app.run_action(Action::SelectPythonInterpreter);
    let typed = venv(&dir, "elsewhere/env");
    app.overlays.picker.input.set_text(typed.to_str().unwrap());
    app.picker_refresh();
    assert_eq!(titles(&app), ["Python 3.12.1 (elsewhere/env)"]);
    app.picker_accept();
    assert_eq!(app.chosen_python(), Some(typed));

    // 改回「自动选择」：终端按启动目录中的环境处理。
    app.run_action(Action::SelectPythonInterpreter);
    app.overlays.picker.selected = 0;
    app.picker_accept();
    assert_eq!(app.chosen_python(), None);
    app.terminal.want = vec![Vec::new()];
    assert_eq!(app.python_choices(), Some(vec![TermPython::Found]));
    let _ = std::fs::remove_dir_all(&dir);
}
