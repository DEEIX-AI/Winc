//! 仓库管理的测试：克隆的校验与取消。

use super::*;

/// 打开 `dir` 并启用 Git 模块；git 不可用时返回 `None`。
fn git_app(dir: &Path) -> Option<App> {
    let mut app = app_with(dir, false);
    app.settings_toggle(Setting::GitModule);
    (!git_unusable(&app)).then_some(app)
}

/// 以 `dir/bare.git` 为远程，在 `dir/work` 中建立带上游的仓库，返回工作目录。
fn repo_with_remote(dir: &Path) -> Option<PathBuf> {
    let bare = dir.join("bare.git");
    let work = dir.join("work");
    let run = |at: &Path, args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(at)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    std::fs::create_dir_all(&work).unwrap();
    let ready = run(dir, &["init", "-q", "--bare", "-b", "main", "bare.git"])
        && run(&work, &["init", "-q", "-b", "main"])
        && run(&work, &["commit", "-q", "--allow-empty", "-m", "first"])
        && run(&work, &["remote", "add", "origin", bare.to_str().unwrap()])
        && run(&work, &["push", "-q", "-u", "origin", "main"]);
    if !ready {
        skip_without_git("无法用 git 建测试仓库");
        return None;
    }
    Some(work)
}

/// 克隆对话框：地址无效、目标目录不为空、名称无效时不能克隆；名称一栏可以改用其他目录名。
#[test]
fn cloning_checks_the_target_and_creates_the_repository() {
    let dir = search_folder("git-clone");
    let Some(work) = repo_with_remote(&dir) else {
        return;
    };
    let bare = dir.join("bare.git");
    let target = dir.join("elsewhere");
    std::fs::create_dir_all(target.join("bare")).unwrap();
    std::fs::write(target.join("bare/file"), "").unwrap();
    let Some(mut app) = git_app(&work) else {
        return;
    };
    app.open_clone_dialog();
    paint(&mut app);
    let plan = |app: &App| app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    assert!(!plan(&app).enabled);
    // 修改输入框后检查目标目录，同输入时的处理。
    let fill = |app: &mut App, url: &str, name: &str| {
        let form = app.overlays.form_dialog.as_mut().unwrap();
        form.folder = Some(target.clone());
        form.name.set_text(url);
        form.second.set_text(name);
        app.refresh_clone_check();
    };

    fill(&mut app, "--upload-pack=x", "");
    assert_eq!(plan(&app).problem.as_deref(), Some("地址无效"));
    let url = bare.to_str().unwrap();
    fill(&mut app, url, "");
    assert_eq!(
        plan(&app).problem.as_deref(),
        Some("目标目录已存在且不为空")
    );
    assert_eq!(app.clone_name_hint(), "bare");
    fill(&mut app, url, "a/b");
    assert_eq!(plan(&app).problem.as_deref(), Some("名称无效"));
    fill(&mut app, url, "copy");
    assert!(plan(&app).enabled);
    assert_eq!(plan(&app).dir, Some(target.join("copy")));

    paint(&mut app);
    app.submit_form_dialog();
    assert!(target.join("copy/.git").is_dir());
    assert!(app.overlays.form_dialog.is_none());
}

/// 克隆完成前关闭对话框即取消克隆：终止 `git`，结束时只提示已取消，不按失败处理。
#[test]
fn closing_the_dialog_cancels_a_running_clone() {
    let mut app = blank_app(false);
    app.open_clone_dialog();
    let cancel = winc_editor::format::Cancel::default();
    app.git.branch.started += 1;
    app.git.branch.running = Some("克隆".into());
    app.git.branch.cancel = Some((app.git.branch.started, cancel.clone()));
    app.overlays.form_dialog.as_mut().unwrap().running = Some(app.git.branch.started);

    app.close_form_dialog();
    assert!(cancel.is_cancelled());
    assert!(app.git.branch.declined);
    assert!(app.git.branch.cancel.is_none());
}
