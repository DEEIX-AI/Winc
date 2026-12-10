//! 提交视图中文件行的测试：名称的省略、目录的显示和按钮的收起。

use super::*;

/// 在终端里只暂存了一部分的文件与其他文件的处理相同：勾选框为全选，提交的是工作区里的内容，
/// 与暂存区无关。
#[test]
fn files_staged_in_the_terminal_commit_what_is_in_the_working_tree() {
    let Some((mut app, root)) = git_app("git-commit-partly-staged", false) else {
        return;
    };
    let main = root.join("src/main.rs");
    std::fs::write(&main, "staged\n").unwrap();
    git_in(&root, &["add", "src/main.rs"]);
    std::fs::write(&main, "staged\nnot staged\n").unwrap();
    app.git_refresh();
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    let status = app.git.status.clone().unwrap();
    let entry = status.entries.iter().find(|e| e.path == main).unwrap();
    assert!(entry.staged.is_some() && entry.unstaged.is_some());
    assert_eq!(app.git.commit.file_state(entry), Some(true));

    app.git.commit.message.set_text("提交工作区里的内容");
    app.git_commit();
    let head = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["show", "HEAD:src/main.rs"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&head.stdout),
        "staged\nnot staged\n"
    );
    let status = app.git.status.clone().unwrap();
    assert!(status.entries.iter().all(|e| e.path != main));
    let _ = std::fs::remove_dir_all(&root);
}
