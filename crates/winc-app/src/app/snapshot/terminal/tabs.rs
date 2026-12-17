//! 竖向终端标签的布局、滚动与拖动，及终端内容区域的隔离。

use super::*;

/// 打开第一个目录时只替换没有输入过内容的终端，用过的保留。
#[test]
fn opening_the_first_folder_keeps_used_terminals() {
    let dir = sample_folder("terminal-first-folder");
    for typed in [false, true] {
        let mut app = blank_app(false);
        show_terminal(&mut app, "");
        let id = app.terminal.tabs[0].id;
        app.terminal.tabs[0].typed = typed;
        app.open_path(&dir);
        let kept = app.terminal.all_tabs().any(|tab| tab.id == id);
        assert_eq!(kept, typed, "typed = {typed}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 多文件夹工作区中新建终端时，优先使用当前活动文件所属工作区文件夹的根目录；
/// 未命名文档或不属于任何工作区文件夹的外部文件回退到主目录。
#[test]
fn new_terminal_uses_active_file_workspace_folder() {
    use winc_pty::protocol::ToHelper;

    let dir_a = sample_folder("terminal-multi-a");
    let dir_b = sample_folder("terminal-multi-b");
    let outside = sample_folder("terminal-multi-outside");
    let nested = dir_b.join("sub");
    std::fs::create_dir_all(&nested).unwrap();
    let nested_file = nested.join("main.rs");
    std::fs::write(&nested_file, "fn main() {}\n").unwrap();
    let outside_file = outside.join("other.rs");
    std::fs::write(&outside_file, "fn other() {}\n").unwrap();

    let mut app = app_with(&dir_a.join("short.rs"), false);
    app.config.terminal_enabled = Some(true);
    app.add_folder(&dir_b);
    app.relayout();
    let log = app.attach_recording_helper(&dir_a);

    let root_a = app.editor.root().unwrap().to_path_buf();
    let root_b = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .extra_folders()
        .first()
        .unwrap()
        .clone();

    let last_spawn_cwd = |app: &App| {
        app.sent_to_helper(&log)
            .into_iter()
            .rev()
            .find_map(|msg| match msg {
                ToHelper::Spawn { cwd, .. } => Some(cwd),
                _ => None,
            })
            .expect("应该发了 Spawn")
    };

    // 活动文件在附加目录的子目录里：新终端应进入附加目录的根目录。
    app.open_path(&nested_file);
    app.new_terminal_tab();
    app.relayout();
    assert_eq!(last_spawn_cwd(&app), root_b.to_str().unwrap().as_bytes());

    // 未命名文档：回退到主目录。
    app.new_file();
    app.new_terminal_tab();
    app.relayout();
    assert_eq!(last_spawn_cwd(&app), root_a.to_str().unwrap().as_bytes());

    // 外部文件：回退到主目录。
    app.open_path(&outside_file);
    app.new_terminal_tab();
    app.relayout();
    assert_eq!(last_spawn_cwd(&app), root_a.to_str().unwrap().as_bytes());

    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
    let _ = std::fs::remove_dir_all(&outside);
}

/// 活动标签为未暂存或已暂存 Git 差异时，新建终端同样使用对应文件所属工作区文件夹的根目录；
/// 外部文件的差异标签回退到主目录。
#[test]
fn new_terminal_uses_active_diff_workspace_folder() {
    use winc_editor::diff_view::{DiffSide, DiffView};
    use winc_pty::protocol::ToHelper;

    let dir_a = sample_folder("terminal-diff-a");
    let dir_b = sample_folder("terminal-diff-b");
    let outside = sample_folder("terminal-diff-outside");
    let nested = dir_b.join("sub");
    std::fs::create_dir_all(&nested).unwrap();
    let nested_file = nested.join("main.rs");
    std::fs::write(&nested_file, "fn main() {}\n").unwrap();
    let outside_file = outside.join("other.rs");
    std::fs::write(&outside_file, "fn other() {}\n").unwrap();

    let mut app = app_with(&dir_a.join("short.rs"), false);
    app.config.terminal_enabled = Some(true);
    app.add_folder(&dir_b);
    app.relayout();
    let log = app.attach_recording_helper(&dir_a);

    let root_a = app.editor.root().unwrap().to_path_buf();
    let root_b = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .extra_folders()
        .first()
        .unwrap()
        .clone();
    let target_b = root_b.join("sub/main.rs");
    let language = winc_syntax::detect("main.rs");

    let last_spawn_cwd = |app: &App| {
        app.sent_to_helper(&log)
            .into_iter()
            .rev()
            .find_map(|msg| match msg {
                ToHelper::Spawn { cwd, .. } => Some(cwd),
                _ => None,
            })
            .expect("应该发了 Spawn")
    };

    // 未暂存差异（含工作区文件路径和 repo_path）。
    let mut unstaged = DiffView::new(
        DiffSide::new("Index", "fn main() {}\n", None, language),
        DiffSide::new(
            "Working Tree",
            "fn main() { println!(\"hi\"); }\n",
            Some(target_b.clone()),
            language,
        ),
    );
    unstaged.repo_path = Some(target_b.clone());
    app.editor.show_diff("main.rs · Changes", unstaged);
    app.new_terminal_tab();
    app.relayout();
    assert_eq!(last_spawn_cwd(&app), root_b.to_str().unwrap().as_bytes());

    // 已暂存差异（无磁盘路径，仅 repo_path）。
    let mut staged = DiffView::new(
        DiffSide::new("HEAD", "fn main() {}\n", None, language),
        DiffSide::new(
            "Index",
            "fn main() { println!(\"staged\"); }\n",
            None,
            language,
        ),
    );
    staged.repo_path = Some(target_b);
    app.editor.show_diff("main.rs · Staged", staged);
    app.new_terminal_tab();
    app.relayout();
    assert_eq!(last_spawn_cwd(&app), root_b.to_str().unwrap().as_bytes());

    // 外部文件差异：回退到主目录。
    let mut external = DiffView::new(
        DiffSide::new("HEAD", "fn other() {}\n", None, language),
        DiffSide::new("Index", "fn other() { }\n", None, language),
    );
    external.repo_path = Some(outside_file);
    app.editor.show_diff("other.rs · Staged", external);
    app.new_terminal_tab();
    app.relayout();
    assert_eq!(last_spawn_cwd(&app), root_a.to_str().unwrap().as_bytes());

    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
    let _ = std::fs::remove_dir_all(&outside);
}
