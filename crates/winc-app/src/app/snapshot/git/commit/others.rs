//! 「显示全部仓库」的测试：其他仓库的更改列在当前仓库之后，点击即切换过去。

use super::*;
use winc_editor::git::Change;

/// 建一个放着两个仓库 `a`、`b` 的目录并打开，各有一个改过的文件和一个未跟踪的文件。
pub(super) fn two_repositories(name: &str, dark: bool) -> Option<(App, PathBuf, PathBuf)> {
    let dir = search_folder(name);
    for repo in ["a", "b"] {
        let repo = dir.join(repo);
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(repo.join("src/main.rs"), "fn main() { }\n").unwrap();
        if !make_repo(&repo) {
            return None;
        }
    }
    let mut app = app_with(&dir, dark);
    app.config.repository_scan_depth = Some(1);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return None;
    }
    let dir = app.editor.root().unwrap().to_path_buf();
    Some((app, dir.join("a"), dir.join("b")))
}

/// 勾选式下其他仓库的文件有勾选框，默认不勾；勾上的文件随当前仓库的一起提交，各自提交到所在
/// 的仓库，用同一条提交信息。点勾选框不切换仓库。
#[test]
fn checked_files_of_other_repositories_are_committed_alongside() {
    let Some((mut app, a, b)) = two_repositories("git-commit-other-repositories", false) else {
        return;
    };
    app.run_action(Action::ShowCommit);
    paint(&mut app);
    assert_eq!(app.other_group_state(1, None), None);
    assert_eq!(app.other_checked_count(), 0);
    let subject = |repo: &Path| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["log", "-1", "--format=%s"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    let before = subject(&b);

    // 勾上另一个仓库改过的文件：仓库的勾选框成为部分勾选，当前仓库不变，按钮的文件数加一。
    let hit = |app: &App, t: CommitTarget| app.hits.commit.iter().find(|(_, h)| *h == t).unwrap().0;
    let own = app.commit_scope();
    let check = hit(&app, CommitTarget::OtherCheck(1, 0));
    click(&mut app, (check.x + 8.0, check.y + 8.0));
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert_eq!(app.other_group_state(1, None), Some(false));
    assert_eq!(app.other_checked_count(), 1);
    assert_ne!(app.commit_scope(), own);
    // 「提交并推送」的确认框写明另外推送哪个仓库。
    assert_eq!(app.other_commit_names(), ["b"]);

    // 仓库标题行的勾选框：全部勾上，再点一次全部取消。
    paint(&mut app);
    let group = hit(&app, CommitTarget::OtherGroupCheck(1));
    click(&mut app, (group.x + 8.0, group.y + 8.0));
    assert_eq!(app.other_group_state(1, None), Some(true));
    click(&mut app, (group.x + 8.0, group.y + 8.0));
    assert_eq!(app.other_group_state(1, None), None);
    app.press_commit(CommitTarget::OtherCheck(1, 0));

    app.git.commit.message.set_text("两个仓库一起提交");
    app.git_commit();
    assert_eq!(subject(&a), "两个仓库一起提交");
    assert_eq!(subject(&b), "两个仓库一起提交");
    assert_ne!(before, subject(&b));
    assert_eq!(app.other_checked_count(), 0);

    // 没勾的文件留在另一个仓库里，没有被提交。
    assert!(b.join("src/new.rs").exists());
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(&b)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "?? src/new.rs");
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}

/// 文件树不只标记当前仓库：其他仓库的文件夹和其中有变化的文件也显示状态，移除仓库后标记消失。
#[test]
fn the_tree_marks_changes_in_repositories_other_than_the_current_one() {
    let Some((mut app, a, b)) = two_repositories("git-tree-marks-others", false) else {
        return;
    };
    app.git_refresh();
    app.git_read_summaries();
    app.poll_git();
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert_eq!(app.git.change_of(&a.join("src")), Some(Change::Modified));
    let untracked = b.join("src/new.rs");
    assert_eq!(app.git.change_of(&untracked), Some(Change::Untracked));
    assert!(app.git.change_of(&b).is_some(), "仓库的文件夹本身也标记");
    assert!(app.git.change_of(&a).is_some(), "当前仓库的文件夹也一样");

    // 即使当前仓库仍在 a，打开 b 中已修改的文件同样能在行号栏显示改动标记。
    app.run_action(Action::ShowCommit);
    app.open_path(&b.join("src/main.rs"));
    let index = app.editor.active.unwrap();
    let id = app.editor.documents[index].id;
    app.update_line_changes(index);
    app.poll_git();
    app.fresh_line_changes();
    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert!(!app.git.changes.hunks(id).is_empty());

    app.remove_repository(&b);
    assert_eq!(app.git.change_of(&untracked), None);
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}

/// 嵌套在父仓库中、被父仓库 `.gitignore` 忽略的独立仓库以自身为边界：仓库目录和其中未忽略的文件
/// 不按父仓库的规则标为已忽略，内部被子仓库自身忽略的路径照常标为已忽略；切换当前仓库后各仓库的
/// 忽略判断和路径变更归属同样各自独立。
#[test]
fn nested_repository_ignored_by_parent_uses_its_own_ignore_rules() {
    let dir = search_folder("git-nested-repo-ignored");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("docs/readme.md"), "# outer\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "/inner/\n/tmp/\n.env.local\n").unwrap();
    if !make_repo(&dir) {
        return;
    }
    std::fs::create_dir_all(dir.join("tmp")).unwrap();
    std::fs::write(dir.join("tmp/cache.txt"), "tmp\n").unwrap();
    std::fs::write(dir.join(".env.local"), "SECRET=1\n").unwrap();

    let inner_dir = dir.join("inner");
    std::fs::create_dir_all(inner_dir.join("src")).unwrap();
    std::fs::write(inner_dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(inner_dir.join(".gitignore"), "/target/\n").unwrap();
    if !make_repo(&inner_dir) {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    // 让内层仓库保持干净，验证文件树在没有改动标记时也不会误用父仓库的忽略状态。
    let cleaned = std::process::Command::new("git")
        .arg("-C")
        .arg(&inner_dir)
        .args(["checkout", "--", "src/main.rs"])
        .output()
        .unwrap();
    assert!(cleaned.status.success());
    std::fs::remove_file(inner_dir.join("src/new.rs")).unwrap();
    std::fs::create_dir_all(inner_dir.join("target")).unwrap();
    std::fs::write(inner_dir.join("target/out.bin"), "bin\n").unwrap();

    let mut app = app_with(&dir, false);
    app.config.repository_scan_depth = Some(1);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    app.git_refresh();
    app.git_read_summaries();
    app.poll_git();

    let outer = app.editor.root().unwrap().to_path_buf();
    let inner = outer.join("inner");
    assert_eq!(app.git.root.as_ref(), Some(&outer));
    assert!(app.git.repositories.contains(&inner));
    assert_eq!(app.git.change_of(&inner), None);

    // 当前仓库为外层仓库时：外层自身的忽略项仍为已忽略，嵌套仓库及其内容按子仓库自身规则判断。
    assert!(app.git.is_ignored(&outer.join("tmp")));
    assert!(app.git.is_ignored(&outer.join("tmp/cache.txt")));
    assert!(app.git.is_ignored(&outer.join(".env.local")));
    assert!(!app.git.is_ignored(&outer.join("docs/readme.md")));
    assert!(!app.git.is_ignored(&inner));
    assert!(!app.git.is_ignored(&inner.join("src")));
    assert!(!app.git.is_ignored(&inner.join("src/main.rs")));
    assert!(app.git.is_ignored(&inner.join("target")));
    assert!(app.git.is_ignored(&inner.join("target/out.bin")));

    // 路径变更归属最内层仓库，并跳过各自已忽略的路径。
    let outer_doc = vec![outer.join("docs/readme.md")];
    let outer_tmp = vec![outer.join("tmp/cache.txt")];
    let inner_src = vec![inner.join("src/main.rs")];
    let inner_target = vec![inner.join("target/out.bin")];
    assert!(app.git.touches_current_repository(&outer_doc, &outer));
    assert!(!app.git.touches_other_repository(&outer_doc, &outer));
    assert!(!app.git.touches_current_repository(&outer_tmp, &outer));
    assert!(!app.git.touches_other_repository(&outer_tmp, &outer));
    assert!(!app.git.touches_current_repository(&inner_src, &outer));
    assert!(app.git.touches_other_repository(&inner_src, &outer));
    assert!(!app.git.touches_current_repository(&inner_target, &outer));
    assert!(!app.git.touches_other_repository(&inner_target, &outer));

    // 切换到内层仓库后：外层和内层的忽略判断与变更归属均保持正确。
    app.git_set_root(Some(inner.clone()));
    app.poll_git();
    assert_eq!(app.git.root.as_ref(), Some(&inner));
    assert!(app.git.is_ignored(&outer.join("tmp")));
    assert!(app.git.is_ignored(&outer.join(".env.local")));
    assert!(!app.git.is_ignored(&outer.join("docs/readme.md")));
    assert!(!app.git.is_ignored(&inner));
    assert!(!app.git.is_ignored(&inner.join("src/main.rs")));
    assert!(app.git.is_ignored(&inner.join("target")));
    assert!(app.git.is_ignored(&inner.join("target/out.bin")));
    assert!(app.git.touches_current_repository(&inner_src, &inner));
    assert!(!app.git.touches_other_repository(&inner_src, &inner));
    assert!(!app.git.touches_current_repository(&inner_target, &inner));
    assert!(!app.git.touches_other_repository(&inner_target, &inner));
    assert!(!app.git.touches_current_repository(&outer_doc, &inner));
    assert!(app.git.touches_other_repository(&outer_doc, &inner));
    assert!(!app.git.touches_current_repository(&outer_tmp, &inner));
    assert!(!app.git.touches_other_repository(&outer_tmp, &inner));

    // 移除内层仓库后，该路径回到外层仓库管辖并遵循外层的忽略规则。
    app.git_set_root(Some(outer.clone()));
    app.poll_git();
    app.remove_repository(&inner);
    assert!(app.git.is_ignored(&inner));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 打开放着多个同级仓库的目录时，非当前仓库中被忽略的路径在文件树里同样识别为已忽略。
#[test]
fn the_tree_marks_ignored_paths_in_sibling_repositories() {
    let Some((mut app, a, b)) = two_repositories("git-tree-ignored-siblings", false) else {
        return;
    };
    for repo in [&a, &b] {
        std::fs::write(repo.join(".gitignore"), "/target/\n").unwrap();
        std::fs::create_dir_all(repo.join("target")).unwrap();
        std::fs::write(repo.join("target/artifact"), "bin\n").unwrap();
    }
    app.git_refresh();
    app.git_read_summaries();
    app.poll_git();

    assert_eq!(app.git.root.as_ref(), Some(&a));
    assert!(!app.git.is_ignored(&a));
    assert!(!app.git.is_ignored(&a.join("src/main.rs")));
    assert!(app.git.is_ignored(&a.join("target")));
    assert!(app.git.is_ignored(&a.join("target/artifact")));
    assert!(!app.git.is_ignored(&b));
    assert!(!app.git.is_ignored(&b.join("src/main.rs")));
    assert!(app.git.is_ignored(&b.join("target")));
    assert!(app.git.is_ignored(&b.join("target/artifact")));
    assert!(!app.git.is_ignored(&a.parent().unwrap().join("README.md")));

    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}
