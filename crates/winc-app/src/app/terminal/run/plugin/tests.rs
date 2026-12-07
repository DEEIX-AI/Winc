//! 插件命令的文件和选区变量。

use super::*;
use winc_config::Config;
use winc_editor::DocumentId;

#[test]
fn plugin_context_uses_clicked_file_folder_and_tab() {
    let dir = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(dir.path()).unwrap();
    let folder = root.join("some.dir");
    let active = root.join("active.rs");
    let other = folder.join("other.txt");
    winc_backend::fs::create_dir_all(&folder).unwrap();
    winc_backend::fs::write(&active, b"one\ntwo\n").unwrap();
    winc_backend::fs::write(&other, b"other").unwrap();

    let mut editor = winc_editor::Editor::default();
    editor.workspace = Some(winc_editor::Workspace::open(&root).unwrap());
    let tab = editor.open(&other);
    editor.documents[tab].selection = winc_core::Selection::new(0, 2);
    let tab = editor.documents[tab].id;
    editor.open(&active);
    editor.active_mut().unwrap().selection = winc_core::Selection::new(4, 7);
    let mut app = App::for_test(editor, Config::default());

    for (target, path, parent, name, stem, line, selection) in [
        (
            PluginTarget::File(&active),
            &active,
            root.as_path(),
            "active.rs",
            "active",
            Some("2"),
            Some("two"),
        ),
        (
            PluginTarget::File(&other),
            &other,
            folder.as_path(),
            "other.txt",
            "other",
            None,
            Some("ot"),
        ),
        (
            PluginTarget::Tab(tab),
            &other,
            folder.as_path(),
            "other.txt",
            "other",
            None,
            Some("ot"),
        ),
        (
            PluginTarget::Folder(&folder),
            &folder,
            folder.as_path(),
            "some.dir",
            "some.dir",
            None,
            None,
        ),
    ] {
        let context = app.plugin_command_context_at(target);
        assert_eq!(context.value(ContextVariable::FilePath), native_path(path));
        assert_eq!(context.value(ContextVariable::FileDir), native_path(parent));
        assert_eq!(
            context.value(ContextVariable::FileName).as_deref(),
            Some(name)
        );
        assert_eq!(
            context.value(ContextVariable::FileStem).as_deref(),
            Some(stem)
        );
        assert_eq!(context.value(ContextVariable::FileLine).as_deref(), line);
        assert_eq!(
            context.value(ContextVariable::ProjectRoot),
            native_path(&root)
        );
        assert_eq!(
            context.value(ContextVariable::SelectionText).as_deref(),
            selection
        );
    }

    let context = app.plugin_command_context_at(PluginTarget::Folder(&root));
    assert_eq!(context.value(ContextVariable::FilePath), native_path(&root));
    assert_eq!(context.value(ContextVariable::FileDir), native_path(&root));

    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(0);
    assert!(
        app.plugin_command_context()
            .value(ContextVariable::SelectionText)
            .is_none()
    );
    let mut doc = winc_editor::Document::from_text(DocumentId(99), &"界".repeat(30_000));
    doc.selection = winc_core::Selection::new(0, 30_000);
    app.editor.documents.push(doc);
    app.editor.active = Some(app.editor.documents.len() - 1);
    assert!(
        app.plugin_command_context()
            .value(ContextVariable::SelectionText)
            .is_none()
    );
}

#[test]
fn plugin_selection_text_uses_shell_argument_rules() {
    let run = RunConfig {
        command: "echo ${selection:text}".to_owned(),
        name: "Selection".to_owned(),
        args: Vec::new(),
        cwd: None,
        env: Vec::new(),
    };
    let resolve = |kind, value: &str| {
        variables::resolve(
            (&run, true, false),
            Path::new("."),
            kind,
            |reference| {
                (reference == Reference::Context(ContextVariable::SelectionText))
                    .then(|| value.to_owned())
            },
            (None, None, None),
            std::iter::empty(),
            |_| None,
        )
    };
    for value in ["%", "!", "\"", "\n", "\r"] {
        assert_eq!(
            resolve(ShellKind::Cmd, value),
            Err(variables::Unresolved::Unsafe("${selection:text}".into()))
        );
    }
    assert_eq!(
        resolve(ShellKind::Cmd, "a & b").unwrap().command,
        "echo \"a & b\""
    );
    assert_eq!(
        resolve(ShellKind::Posix, "a'b").unwrap().command,
        "echo 'a'\\''b'"
    );
}

#[test]
fn absolute_output_paths_inside_the_command_folder_become_relative() {
    let folder = Path::new("/home/me/project");
    let relative = |path: &str| output_relative(folder, path.to_owned());
    assert_eq!(relative("/home/me/project/docs/a.pdf"), "docs/a.pdf");
    assert_eq!(relative("out/a.pdf"), "out/a.pdf");
    assert_eq!(
        relative("/home/me/project2/a.pdf"),
        "/home/me/project2/a.pdf"
    );
    assert_eq!(relative("/tmp/a.pdf"), "/tmp/a.pdf");
}

#[test]
fn direct_programs_stay_one_word_in_every_shell() {
    assert_eq!(direct_word("cargo", ShellKind::Posix), "cargo");
    assert_eq!(
        direct_word("/opt/my tool", ShellKind::Posix),
        "'/opt/my tool'"
    );
    assert_eq!(direct_word("A=b", ShellKind::Posix), "'A=b'");
    assert_eq!(direct_word("time", ShellKind::Fish), "'time'");
    assert_eq!(
        direct_word("/opt/my tool", ShellKind::PowerShell),
        "& '/opt/my tool'"
    );
    assert_eq!(direct_word("tool", ShellKind::Nu), "^\"tool\"");
    assert_eq!(
        windows::direct(r"C:\Tools\fmt", ShellKind::Cmd).as_deref(),
        Some(r#""C:\Tools\fmt.exe""#)
    );
    assert!(windows::direct("50%", ShellKind::Cmd).is_none());
}
