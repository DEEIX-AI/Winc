//! 写提交信息时的辅助的测试：提交过的信息、首行提示、提交前检查 TODO、共同作者。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};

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

/// 提交前格式化：开着时要提交的文件先用格式化工具整理再提交，勾选式和暂存视图都是；关着时
/// 照原样提交。提交前修复同时开着时先修复、再格式化，其中一步失败时照原样提交。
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

    // 修复只认小写的 `fn`：先格式化就改不到，看得出先后。
    let fix = "sed s/fn/pubfn/".to_owned();
    app.config.fix_commands.insert("rust".to_owned(), fix);
    app.run_commit_button_command(MenuCommand::CommitFix);
    app.run_commit_button_command(MenuCommand::CommitReformat);
    std::fs::write(root.join("src/main.rs"), "fn fourth() {}\n").unwrap();
    git_in(&root, &["add", "src/main.rs"]);
    app.git_refresh();
    app.git.commit.message.set_text("修复");
    app.git_commit();
    app.poll_commit();
    assert_eq!(committed("src/main.rs"), "PUBFN FOURTH() {}\n");
    // 修复之后格式化失败：修复的结果也不写下，文件照原样提交。
    app.config
        .format_commands
        .insert("rust".to_owned(), "false".to_owned());
    std::fs::write(root.join("src/main.rs"), "fn fifth() {}\n").unwrap();
    git_in(&root, &["add", "src/main.rs"]);
    app.git_refresh();
    app.git.commit.message.set_text("修复失败");
    app.git_commit();
    app.poll_commit();
    assert_eq!(committed("src/main.rs"), "fn fifth() {}\n");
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

/// 提交信息输入框可以像提交历史一样手动收起、展开：收起时只剩顶部的标题行，改动列表变高；
/// 输入框里的文字保留，焦点移到改动列表；再次展开后输入框恢复可编辑，列表按 Tab 会展开并聚焦。
#[test]
fn the_commit_message_can_be_collapsed_and_expanded() {
    let Some((mut app, root)) = git_app("git-collapse-compose", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    app.git.commit.message.set_text("修复配置读取");
    paint(&mut app);
    assert_eq!(app.focus, Focus::CommitMessage);
    let expanded = app.commit_parts();
    let expanded_card = expanded.card.unwrap();
    let expanded_list = expanded.list;
    assert_eq!(expanded_card.h, app.commit_parts().card.unwrap().h);
    assert!(
        app.hits
            .commit
            .iter()
            .any(|(_, target)| *target == CommitTarget::ComposeTitle)
    );

    // 点击标题行收起：只剩标题行，列表随之变高，焦点移到改动列表。
    let head = expanded.card_header;
    click(&mut app, (head.x + 24.0, head.y + head.h / 2.0));
    assert!(app.commit_compose_collapsed());
    assert_eq!(app.focus, Focus::CommitList);
    paint(&mut app);
    let collapsed = app.commit_parts();
    let collapsed_card = collapsed.card.unwrap();
    assert_eq!(collapsed_card.h, COMMIT_ROW);
    assert!(collapsed.list.h > expanded_list.h);
    assert_eq!(
        collapsed.list.h - expanded_list.h,
        expanded_card.h - collapsed_card.h
    );
    // 收起时提交信息和底行的按钮都不响应点击，只留下标题行。
    let message = expanded.message;
    assert_eq!(app.field_at(message.x + 16.0, message.y + 10.0), None);
    assert!(
        app.hits
            .commit
            .iter()
            .any(|(_, target)| *target == CommitTarget::ComposeTitle)
    );
    assert!(!app.hits.commit.iter().any(|(_, target)| matches!(
        target,
        CommitTarget::Commit | CommitTarget::CommitMenu | CommitTarget::Amend
    )));
    assert_eq!(app.git.commit.message.text(), "修复配置读取");

    // 再次点击标题行展开：文字还在，输入框恢复可编辑。
    let head = collapsed.card_header;
    click(&mut app, (head.x + 24.0, head.y + head.h / 2.0));
    assert!(!app.commit_compose_collapsed());
    paint(&mut app);
    let reopened = app.commit_parts();
    assert_eq!(reopened.card.unwrap().h, expanded_card.h);
    assert_eq!(reopened.list.h, expanded_list.h);
    assert_eq!(app.git.commit.message.text(), "修复配置读取");
    let message = reopened.message;
    click(&mut app, (message.x + 16.0, message.y + 10.0));
    assert_eq!(app.focus, Focus::CommitMessage);
    assert_eq!(
        app.field_at(message.x + 16.0, message.y + 10.0),
        Some(Focus::CommitMessage)
    );

    // 在改动列表按 Tab：收起的输入框先展开，焦点放进输入框。
    app.toggle_commit_compose();
    app.set_focus(Focus::CommitList);
    assert!(app.commit_compose_collapsed());
    app.commit_list_key(&Key::Named(NamedKey::Tab));
    assert!(!app.commit_compose_collapsed());
    assert_eq!(app.focus, Focus::CommitMessage);
    let _ = std::fs::remove_dir_all(&root);
}

/// 截图：提交信息输入框收起后的提交卡片，深浅两套配色。
#[test]
#[ignore]
fn shoot_commit_compose_collapsed() {
    for dark in [false, true] {
        let Some((mut app, root)) = git_app_in("commit-collapse-shot", false, dark) else {
            return;
        };
        app.run_action(Action::ShowCommit);
        app.git.commit.message.set_text("修复配置读取");
        app.toggle_commit_compose();
        shoot(
            &mut app,
            if dark {
                "commit-collapsed-dark"
            } else {
                "commit-collapsed-light"
            },
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
