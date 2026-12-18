//! 命令行打开不存在的文件的测试：打开为新文件、保存时才写入磁盘，其他入口仍说明文件不存在。

use std::time::{Duration, Instant};

use winc_editor::Document;
use winc_i18n::t;

use super::*;

/// 收下后台读取的结果，直到当前标签读好。
fn wait_loaded(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.editor.active().is_some_and(Document::is_pending) {
        assert!(Instant::now() < deadline, "读取没有完成");
        std::thread::sleep(Duration::from_millis(5));
        app.poll_loads();
    }
}

fn target(path: &Path) -> crate::cli::Target {
    crate::cli::Target::path(path.to_path_buf())
}

/// 交给正在运行的窗口打开的不存在的文件：新文件，状态栏说明保存后才写入磁盘；没改过时不记入
/// 现场，关闭不询问；保存时连同不存在的目录一起建出。
#[test]
fn missing_files_handed_over_open_as_new_files() {
    let dir = sample_folder("new-file-handed");
    let path = dir.join("notes/todo.md");
    let mut app = app_with(&dir, false);
    app.open_files(&[target(&path)]);
    wait_loaded(&mut app);

    let doc = app.editor.active().unwrap();
    assert!(doc.is_new_file() && !doc.is_dirty());
    assert_eq!(app.status.message.as_deref(), Some(t!("editor-new-file")));
    assert!(app.session_tab(doc).is_none() && !path.exists());

    app.run(Command::Insert("- 买牛奶".into()));
    app.save_active();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "- 买牛奶");
    assert!(!app.editor.active().unwrap().is_new_file());

    // 没改过的新文件关闭时不询问、不写入磁盘。
    let other = dir.join("draft.txt");
    app.open_files(&[target(&other)]);
    wait_loaded(&mut app);
    let count = app.editor.tab_count();
    app.close_tab(app.editor.active.unwrap());
    assert_eq!(app.editor.tab_count(), count - 1);
    assert!(!other.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pasted_directories_offer_one_git_dialog_and_stage_only_selected_files() {
    use std::process::Command;

    let repo = search_folder("git-add-pasted-dirs");
    let source = search_folder("git-add-pasted-sources");
    let git = |args: &[&str]| Command::new("git").arg("-C").arg(&repo).args(args).output();
    let Ok(init) = git(&["init", "-q"]) else {
        assert!(std::env::var_os("CI").is_none(), "Git is required on CI");
        return;
    };
    assert!(init.status.success(), "{:?}", init.stderr);
    let a = source.join("first");
    let b = source.join("second");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(repo.join(".gitignore"), "*.tmp\n").unwrap();
    std::fs::write(a.join("a.txt"), "one").unwrap();
    std::fs::create_dir(a.join("nested")).unwrap();
    std::fs::write(a.join("nested/c.txt"), "three").unwrap();
    std::fs::write(b.join("b.txt"), "two").unwrap();
    std::fs::write(b.join("ignored.tmp"), "ignored").unwrap();

    let mut app = blank_app(false);
    app.config.git_enabled = Some(true);
    app.config.git_prompt_add_new_file = Some(true);
    app.open_path(&repo);
    app.clipboard.copied_files = vec![a, b];
    app.paste_into_tree();

    assert!(app.overlays.alert.is_none());
    let dialog = app
        .overlays
        .plugin_input
        .as_mut()
        .expect("one Git selection");
    let row = |name: &str| {
        dialog
            .fields
            .iter()
            .position(|field| field.spec.title == name)
            .unwrap()
    };
    let (first, second, child) = (row("first"), row("second"), row("c.txt"));
    assert_eq!(dialog.fields.len(), 6);
    assert!(git(&["ls-files"]).unwrap().stdout.is_empty());
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        let dialog = app.overlays.plugin_input.take();
        app.frame.renderer = Some(offscreen(&app, (980.0, 660.0), 1.0));
        shoot(&mut app, "git-new-files-before");
        app.overlays.plugin_input = dialog;
        shoot(&mut app, "git-new-files-tree");
    }
    // Even when the partially selected folder is collapsed, only checked leaves may be staged.
    app.toggle_plugin_input_bool(child);
    assert!(app.toggle_git_add_directory(first));
    app.toggle_plugin_input_bool(second);
    // A second operation finishing while the first dialog is open is not lost.
    let later = repo.join("later.txt");
    std::fs::write(&later, "later").unwrap();
    app.git_check_new_file(&later);
    assert!(app.overlays.alert.is_none());
    app.submit_plugin_input();
    app.poll_git_new_file();
    assert!(app.overlays.alert.is_some());

    // The confirmed path became ignored after it was offered. Never fall back to a repository-wide add.
    std::fs::write(repo.join(".gitignore"), "*.tmp\nlater.txt\n").unwrap();
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        false
    ));
    assert_eq!(
        String::from_utf8(git(&["ls-files"]).unwrap().stdout)
            .unwrap()
            .trim(),
        "first/a.txt"
    );
}

#[test]
fn confirming_git_add_never_falls_back_to_a_parent_repository() {
    use std::process::Command;
    use winit::keyboard::{Key, NamedKey};

    let outer = search_folder("git-add-parent");
    let inner = outer.join("nested");
    let git =
        |root: &Path, args: &[&str]| Command::new("git").arg("-C").arg(root).args(args).output();
    let Ok(init) = git(&outer, &["init", "-q"]) else {
        assert!(std::env::var_os("CI").is_none(), "Git is required on CI");
        return;
    };
    assert!(init.status.success());
    std::fs::create_dir(&inner).unwrap();
    assert!(git(&inner, &["init", "-q"]).unwrap().status.success());
    let file = inner.join("new.txt");
    std::fs::write(&file, "new").unwrap();

    let mut app = blank_app(false);
    app.config.git_enabled = Some(true);
    app.config.git_prompt_add_new_file = Some(true);
    app.open_path(&inner);
    app.git_check_new_file(&file);
    assert!(app.overlays.alert.is_some());
    std::fs::rename(inner.join(".git"), outer.join(".removed-inner-git")).unwrap();

    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    let listed = git(&outer, &["ls-files"]).unwrap();
    assert!(listed.status.success());
    assert!(
        listed.stdout.is_empty(),
        "the parent index must stay untouched"
    );
}
