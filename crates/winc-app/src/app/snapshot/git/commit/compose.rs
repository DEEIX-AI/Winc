//! 写提交信息时的辅助的测试：提交过的信息、首行提示、提交前检查 TODO、共同作者。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

/// 最近一次提交的完整信息。
fn last_message(root: &Path) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["log", "-1", "--format=%B"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// 勾上全部更改并写好提交信息 `message`。
fn ready_to_commit(app: &mut App, message: &str) {
    let entries = app.git.status.iter().flat_map(|s| &s.entries);
    let paths: Vec<PathBuf> = entries.map(|e| e.path.clone()).collect();
    app.set_commit_checked(&paths, true);
    app.git.commit.message.set_text(message);
}

/// 提交过的信息记在状态文件里：换仓库（提交视图重建）后在空的信息框里按 `↑` 翻到它，提交按钮
/// 的菜单里也列着它，选了填回信息框。
#[test]
fn commit_messages_are_remembered_and_offered_again() {
    let Some((mut app, root)) = git_app("git-message-history", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    ready_to_commit(&mut app, "修复登录\n\n说明原因");
    app.git_commit();
    app.poll_commit();
    assert_eq!(app.state.commit_messages, ["修复登录\n\n说明原因"]);

    // 提交视图重建后输入历史是空的；按 `↑` 时从状态文件里取回。
    app.git.commit = Default::default();
    app.focus = Focus::CommitMessage;
    assert!(app.commit_message_key(&Key::Named(NamedKey::ArrowUp), false, false));
    assert_eq!(app.git.commit.message.text(), "修复登录\n\n说明原因");

    // 提交按钮的菜单：「最近的提交信息」里第一条的标题是首行，下一行小字是正文。
    app.git.commit.message.set_text("");
    let label = app
        .compose_menu_label(MenuCommand::CommitMessage(0))
        .unwrap();
    assert_eq!(label.title, "修复登录");
    assert_eq!(label.subtitle.as_deref(), Some("说明原因"));
    app.open_context_menu(MenuTarget::CommitButton, (0.0, 0.0));
    app.run_menu_command(MenuCommand::CommitMessage(0));
    assert_eq!(app.git.commit.message.text(), "修复登录\n\n说明原因");
    let _ = std::fs::remove_dir_all(&root);
}

/// 「提交并推送」确认之后没有提交成（信息已被清空）：推送的意图不留给下一次提交。
#[test]
fn a_commit_and_push_that_never_starts_leaves_no_push_behind() {
    let Some((mut app, root)) = git_app("git-push-intent", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    app.open_context_menu(MenuTarget::CommitButton, (0.0, 0.0));
    app.run_menu_command(MenuCommand::CommitCheckTodo);
    std::fs::write(root.join("src/main.rs"), "fn main() {} // TODO: 加日志\n").unwrap();
    app.git_refresh();
    ready_to_commit(&mut app, "带 TODO");
    app.git_commit_and_push();
    assert!(app.overlays.alert.is_some());
    assert!(app.git.commit.pushes_after());
    app.git.commit.message.set_text("");
    press_alert(&mut app, 0);
    app.poll_commit();
    assert_eq!(last_message(&root), "first");
    assert!(!app.git.commit.pushes_after());
    let _ = std::fs::remove_dir_all(&root);
}

/// 开着提交前检查时，新增的内容里有 TODO 先确认：取消不提交，仍然提交才提交；没有 TODO 时
/// 直接提交。
#[test]
fn new_todos_are_confirmed_before_committing() {
    let Some((mut app, root)) = git_app("git-check-todo", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    app.open_context_menu(MenuTarget::CommitButton, (0.0, 0.0));
    app.run_menu_command(MenuCommand::CommitCheckTodo);
    assert!(app.state.commit_check_todo);
    std::fs::write(root.join("src/main.rs"), "fn main() {} // TODO: 加日志\n").unwrap();
    app.git_refresh();
    ready_to_commit(&mut app, "带 TODO");
    app.git_commit();
    let alert = app.overlays.alert.as_ref().expect("有 TODO 时先确认");
    assert!(alert.message.contains('1'), "{}", alert.message);
    press_alert(&mut app, 1);
    app.poll_commit();
    assert_eq!(last_message(&root), "first");

    app.git_commit();
    press_alert(&mut app, 0);
    app.poll_commit();
    assert_eq!(last_message(&root), "带 TODO");

    // 没有新增 TODO：不问，直接提交。
    std::fs::write(root.join("src/main.rs"), "fn main() { run(); }\n").unwrap();
    app.git_refresh();
    ready_to_commit(&mut app, "没有 TODO");
    app.git_commit();
    app.poll_commit();
    assert!(app.overlays.alert.is_none());
    assert_eq!(last_message(&root), "没有 TODO");
    let _ = std::fs::remove_dir_all(&root);
}

/// 提交前格式化：开着时要提交的文件先用格式化工具整理再提交，勾选式和暂存视图都是；关着时
/// 照原样提交。
#[cfg(unix)]
#[test]
fn files_are_reformatted_before_committing() {
    let Some((mut app, root)) = git_app("git-reformat", false) else {
        return;
    };
    let committed = |path: &str| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["show", &format!("HEAD:{path}")])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // 用户设置里的命令不用询问；把小写换成大写，看得出整理过。
    let command = "tr a-z A-Z".to_owned();
    app.config
        .format_commands
        .insert("rust".to_owned(), command);
    app.run_action(Action::ShowCommit);
    app.open_context_menu(MenuTarget::CommitButton, (0.0, 0.0));
    app.run_menu_command(MenuCommand::CommitReformat);
    assert!(app.state.commit_reformat && app.menu_checked(MenuCommand::CommitReformat));

    ready_to_commit(&mut app, "勾选式");
    app.git_commit();
    app.poll_commit();
    assert_eq!(last_message(&root), "勾选式");
    assert_eq!(committed("src/main.rs"), "FN MAIN() {}\n");
    assert_eq!(committed("src/new.rs"), "\n");
    assert_eq!(
        std::fs::read_to_string(root.join("src/main.rs")).unwrap(),
        "FN MAIN() {}\n"
    );

    // 暂存视图：整个暂存的文件整理后重新暂存，提交的是整理过的内容。
    app.git.commit.set_staging(true);
    std::fs::write(root.join("src/main.rs"), "fn other() {}\n").unwrap();
    git_in(&root, &["add", "src/main.rs"]);
    app.git_refresh();
    app.git.commit.message.set_text("暂存视图");
    app.git_commit();
    app.poll_commit();
    assert_eq!(last_message(&root), "暂存视图");
    assert_eq!(committed("src/main.rs"), "FN OTHER() {}\n");

    // 关掉以后照原样提交。
    app.run_commit_button_command(MenuCommand::CommitReformat);
    std::fs::write(root.join("src/main.rs"), "fn third() {}\n").unwrap();
    git_in(&root, &["add", "src/main.rs"]);
    app.git_refresh();
    app.git.commit.message.set_text("原样");
    app.git_commit();
    app.poll_commit();
    assert_eq!(committed("src/main.rs"), "fn third() {}\n");
    let _ = std::fs::remove_dir_all(&root);
}

/// 暂存视图里提交前格式化只整理磁盘上与暂存区相同的文件：没有暂存的修改（磁盘上的、编辑器里
/// 还没保存的）不会被带进提交；工具失败时照原样提交并说明。
#[cfg(unix)]
#[test]
fn reformatting_staged_files_leaves_unstaged_edits_out() {
    let Some((mut app, root)) = git_app("git-reformat-staged", false) else {
        return;
    };
    let committed = |path: &str| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["show", &format!("HEAD:{path}")])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let main = root.join("src/main.rs");
    let command = "tr a-z A-Z".to_owned();
    app.config
        .format_commands
        .insert("rust".to_owned(), command);
    app.run_action(Action::ShowCommit);
    app.run_commit_button_command(MenuCommand::CommitReformat);
    app.git.commit.set_staging(true);

    // 暂存之后磁盘上又改了，状态还没有刷新：照暂存的内容提交，磁盘上的修改留着。
    std::fs::write(&main, "fn staged() {}\n").unwrap();
    git_in(&root, &["add", "-A"]);
    app.git_refresh();
    std::fs::write(&main, "fn staged() {}\nfn later() {}\n").unwrap();
    app.git.commit.message.set_text("磁盘上改过");
    app.git_commit();
    app.poll_commit();
    assert_eq!(last_message(&root), "磁盘上改过");
    assert_eq!(committed("src/main.rs"), "fn staged() {}\n");
    let on_disk = std::fs::read_to_string(&main).unwrap();
    assert_eq!(on_disk, "fn staged() {}\nfn later() {}\n");

    // 编辑器里有未保存的修改：不保存、不整理，照暂存的内容提交。
    git_in(&root, &["add", "-A"]);
    app.open_path(&main);
    app.git_refresh();
    app.run(winc_editor::Command::Insert("// 还没存\n".into()));
    std::fs::write(root.join("src/new.rs"), "fn fresh() {}\n").unwrap();
    git_in(&root, &["add", "-A"]);
    app.git_refresh();
    app.git.commit.message.set_text("没有保存");
    app.git_commit();
    app.poll_commit();
    assert_eq!(last_message(&root), "没有保存");
    assert_eq!(committed("src/main.rs"), on_disk);
    assert_eq!(committed("src/new.rs"), "FN FRESH() {}\n");
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::read_to_string(&main).unwrap(), on_disk);

    // 工具失败：照原样提交，并说明有文件没能格式化。
    let failing = "false".to_owned();
    app.config
        .format_commands
        .insert("rust".to_owned(), failing);
    std::fs::write(root.join("src/new.rs"), "fn again() {}\n").unwrap();
    git_in(&root, &["add", "src/new.rs"]);
    app.git_refresh();
    app.git.commit.message.set_text("工具失败");
    app.git_commit();
    app.poll_commit();
    assert_eq!(last_message(&root), "工具失败");
    assert_eq!(committed("src/new.rs"), "fn again() {}\n");
    let said = app.notices.text().map(str::to_owned).unwrap_or_default();
    assert!(said.contains("未能格式化"), "{said}");
    let _ = std::fs::remove_dir_all(&root);
}

/// 「提交并同步」：确认后提交，再与上游同步：上游的新提交先拉下来，本地的提交再推上去。
#[test]
fn commit_and_sync_pulls_then_pushes() {
    let dir = sample_folder("git-commit-and-sync");
    let (work, other) = (dir.join("work"), dir.join("other"));
    let git = |at: &Path, args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(at)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    let made = git(&dir, &["init", "-q", "--bare", "-b", "main", "bare.git"])
        && git(&dir, &["clone", "-q", "bare.git", "work"])
        && git(&work, &["commit", "-q", "--allow-empty", "-m", "first"])
        && git(&work, &["push", "-q", "-u", "origin", "main"])
        && git(&dir, &["clone", "-q", "bare.git", "other"])
        && git(&other, &["commit", "-q", "--allow-empty", "-m", "upstream"])
        && git(&other, &["push", "-q", "origin", "main"]);
    let configured = ["user.name=t", "user.email=t@t", "pull.rebase=true"]
        .iter()
        .all(|kv| {
            let (key, value) = kv.split_once('=').unwrap();
            git(&work, &["config", key, value])
        });
    if !made || !configured {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    std::fs::write(work.join("a.txt"), "a\n").unwrap();
    let mut app = app_with(&work, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    app.git_refresh();
    git_wait(&mut app, |app| app.git.settled_for_test());
    app.run_action(Action::ShowCommit);
    ready_to_commit(&mut app, "本地的提交");
    let menu = app.commit_button_menu();
    assert!(menu.contains(&MenuEntry::Item(MenuCommand::CommitSync, true)));
    app.open_context_menu(MenuTarget::CommitButton, (0.0, 0.0));
    app.run_menu_command(MenuCommand::CommitSync);
    // 提交完成后才询问如何同步。
    git_wait(&mut app, |app| {
        app.overlays.alert.is_some() || app.overlays.form_dialog.is_some()
    });
    press_alert(&mut app, 0);
    let pushed = || {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir.join("bare.git"))
            .args(["log", "--format=%s", "main"])
            .output()
            .unwrap();
        (String::from_utf8_lossy(&out.stdout).lines())
            .map(str::to_owned)
            .collect::<Vec<String>>()
    };
    // 提交、拉取和推送依次在后台进行：等到远端出现这次提交，最长 10 秒。
    let want = ["本地的提交", "upstream", "first"];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while pushed() != want && std::time::Instant::now() < deadline {
        app.poll_commit();
        app.poll_branch_ops();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(pushed(), want);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 读取指定文件在最近一次提交中的内容。
#[cfg(unix)]
fn committed_text(root: &Path, path: &str) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["show", &format!("HEAD:{path}")])
        .output()
        .unwrap();
    assert!(out.status.success(), "{path}");
    String::from_utf8(out.stdout).unwrap()
}

/// 提交检查只修复勾选的文件，并把修复后的内容写进提交。
#[cfg(unix)]
#[test]
fn commit_fix_only_changes_checked_files() {
    let Some((mut app, root)) = git_app("git-commit-fix-picked", false) else {
        return;
    };
    let new = root.join("src/new.rs");
    std::fs::write(&new, "fn unchecked() {}\n").unwrap();
    app.git_refresh();
    app.config
        .fix_commands
        .insert("rust".into(), "tr a-z A-Z".into());
    app.run_action(Action::ShowCommit);
    app.open_context_menu(MenuTarget::CommitButton, (0.0, 0.0));
    app.run_menu_command(MenuCommand::CommitFix);
    assert!(app.menu_checked(MenuCommand::CommitFix));
    assert!(!app.menu_checked(MenuCommand::CommitReformat));
    assert!(!app.menu_checked(MenuCommand::CommitCheckTodo));

    // 提交信息为空时不会改写文件。
    app.git_commit();
    app.poll_commit();
    assert_eq!(last_message(&root), "first");
    assert_eq!(
        std::fs::read_to_string(root.join("src/main.rs")).unwrap(),
        "fn main() {}\n"
    );

    ready_to_commit(&mut app, "修复勾选的文件");
    app.set_commit_checked(std::slice::from_ref(&new), false);
    app.git_commit();
    app.poll_commit();

    assert_eq!(last_message(&root), "修复勾选的文件");
    assert_eq!(committed_text(&root, "src/main.rs"), "FN MAIN() {}\n");
    assert_eq!(
        std::fs::read_to_string(&new).unwrap(),
        "fn unchecked() {}\n"
    );

    app.run_commit_button_command(MenuCommand::CommitFix);
    assert!(!app.menu_checked(MenuCommand::CommitFix));
    app.git_refresh();
    ready_to_commit(&mut app, "关闭修复");
    app.git_commit();
    app.poll_commit();
    assert_eq!(last_message(&root), "关闭修复");
    assert_eq!(committed_text(&root, "src/new.rs"), "fn unchecked() {}\n");
    let _ = std::fs::remove_dir_all(&root);
}

/// 暂存视图里，修复的结果写回暂存区，部分暂存的文件保留原来的暂存内容。
#[cfg(unix)]
#[test]
fn commit_fix_updates_the_index_without_adding_unstaged_edits() {
    let Some((mut app, root)) = git_app("git-commit-fix-staged", false) else {
        return;
    };
    app.config
        .fix_commands
        .insert("rust".into(), "tr a-z A-Z".into());
    app.run_action(Action::ShowCommit);
    app.run_commit_button_command(MenuCommand::CommitFix);
    app.git.commit.set_staging(true);

    let main = root.join("src/main.rs");
    std::fs::write(&main, "fn staged() {}\n").unwrap();
    std::fs::write(root.join("src/new.rs"), "fn added() {}\n").unwrap();
    git_in(&root, &["config", "core.filemode", "false"]);
    git_in(&root, &["add", "src/main.rs", "src/new.rs"]);
    git_in(&root, &["update-index", "--chmod=+x", "src/new.rs"]);
    app.git_refresh();
    // 状态尚未刷新，磁盘上已多出一行未暂存的改动。
    std::fs::write(&main, "fn staged() {}\nfn unstaged() {}\n").unwrap();
    app.git.commit.message.set_text("修复暂存文件");
    app.git_commit();
    app.poll_commit();

    assert_eq!(last_message(&root), "修复暂存文件");
    assert_eq!(committed_text(&root, "src/main.rs"), "fn staged() {}\n");
    assert_eq!(committed_text(&root, "src/new.rs"), "FN ADDED() {}\n");
    let tree_entry = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-tree", "HEAD", "src/new.rs"])
        .output()
        .unwrap();
    assert!(tree_entry.status.success());
    assert!(tree_entry.stdout.starts_with(b"100755 blob "));
    assert_eq!(
        std::fs::read_to_string(&main).unwrap(),
        "fn staged() {}\nfn unstaged() {}\n"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 修复失败后列出文件，取消不提交，确认后继续检查新增的 TODO。
#[cfg(unix)]
#[test]
fn commit_fix_failure_lists_files_and_waits_for_confirmation() {
    let Some((mut app, root)) = git_app("git-commit-fix-failure", false) else {
        return;
    };
    app.config
        .fix_commands
        .insert("rust".into(), "false".into());
    app.run_action(Action::ShowCommit);
    app.run_commit_button_command(MenuCommand::CommitFix);
    app.run_commit_button_command(MenuCommand::CommitCheckTodo);
    let main = root.join("src/main.rs");
    std::fs::write(&main, "fn main() {} // TODO\n").unwrap();
    let extra = ["fail-a.rs", "fail-b.rs", "fail-c.rs", "fail-d.rs"];
    for name in extra {
        std::fs::write(root.join("src").join(name), "fn extra() {}\n").unwrap();
    }
    app.git_refresh();
    ready_to_commit(&mut app, "仍然提交");
    app.set_commit_checked(&[root.join("src/new.rs")], false);

    app.git_commit();
    app.poll_commit();
    let alert = app.overlays.alert.as_ref().expect("修复失败时先确认");
    assert_eq!(alert.detail.lines().count(), 4);
    let first = alert.detail.clone();
    press_alert(&mut app, 2);
    let alert = app.overlays.alert.as_ref().expect("还有一页失败的文件");
    assert_eq!(alert.detail.lines().count(), 1);
    let listed = format!("{first}\n{}", alert.detail);
    assert!(listed.contains("main.rs"));
    assert!(extra.iter().all(|name| listed.contains(*name)));
    assert!(!listed.contains("new.rs"));
    assert_eq!(last_message(&root), "first");
    press_alert(&mut app, 1);
    assert_eq!(last_message(&root), "first");

    app.git_commit();
    app.poll_commit();
    press_alert(&mut app, 0);
    app.poll_commit();
    let alert = app.overlays.alert.as_ref().expect("继续检查 TODO");
    assert!(alert.message.contains("TODO"));
    press_alert(&mut app, 0);
    app.poll_commit();
    assert!(app.overlays.alert.is_none());
    assert_eq!(last_message(&root), "仍然提交");
    assert_eq!(
        std::fs::read_to_string(&main).unwrap(),
        "fn main() {} // TODO\n"
    );
    let _ = std::fs::remove_dir_all(&root);
}
