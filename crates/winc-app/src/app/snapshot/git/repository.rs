//! 仓库和远程管理的测试：分支重命名、变基拉取、标签的推送和删除、初始化、克隆和远程仓库。

use winc_editor::git::Remote;

use crate::app::git::branch::{BranchOp, RemoteOp};
use crate::app::git::form::FormKind;
use crate::app::input::context_menu::MenuCommand;
use crate::layout::DialogPart;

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

fn output_of(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output();
    String::from_utf8(output.unwrap().stdout).unwrap()
}

#[test]
fn a_branch_can_be_renamed_including_the_current_one() {
    let dir = search_folder("git-rename");
    if !make_repo(&dir) {
        return;
    }
    let Some(mut app) = git_app(&dir) else {
        return;
    };
    let root = app.git.root.clone().unwrap();
    let branch = (app.git.branches.iter())
        .find(|b| b.current)
        .cloned()
        .unwrap();
    app.run_branch_op(BranchOp::Rename, branch.clone());
    assert_eq!(app.focus, Focus::Prompt);
    // 输入文字的输入条比跳转到行的宽，长分支名写得下。
    let editor = app.layout.editor;
    assert_eq!(app.prompt_bar().w, 480.0_f32.min(editor.w - 40.0));
    shoot_if_asked(&mut app, "git-rename-branch");
    assert_eq!(
        app.bars.goto_input.as_ref().unwrap().selected_text(),
        branch.name
    );
    app.bars.goto_input.as_mut().unwrap().set_text("renamed");
    app.submit_prompt();
    let head = output_of(&root, &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(head.trim(), "renamed");

    // 名字不变和名字为空时不做任何操作。
    app.git_rename_branch("renamed".into(), "renamed");
    app.git_rename_branch("renamed".into(), " ");
    assert!(app.git.branch.running.is_none());
    assert_eq!(
        output_of(&root, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "renamed"
    );
}

#[test]
fn pulling_with_rebase_keeps_local_commits_on_top() {
    let dir = search_folder("git-pull-rebase");
    let Some(work) = repo_with_remote(&dir) else {
        return;
    };
    // 另一份克隆向远程推送一个提交，本地另有一个提交。
    let other = dir.join("other");
    let author = [
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "-c",
        "commit.gpgsign=false",
    ];
    git_in(&dir, &["clone", "-q", "bare.git", "other"]);
    let commit = |at: &Path, message: &str| {
        let mut args = author.to_vec();
        args.extend(["commit", "-q", "--allow-empty", "-m", message]);
        git_in(at, &args);
    };
    commit(&other, "remote");
    git_in(&other, &["push", "-q"]);
    commit(&work, "local");

    let Some(mut app) = git_app(&work) else {
        return;
    };
    // `pull --rebase` 产生的提交需要身份，测试机不一定配置。
    git_in(&work, &["config", "user.name", "t"]);
    git_in(&work, &["config", "user.email", "t@t"]);
    app.run_branch_command(MenuCommand::GitPullRebase);
    let subjects = output_of(&work, &["log", "--format=%s"]);
    assert_eq!(
        subjects.lines().collect::<Vec<_>>(),
        ["local", "remote", "first"]
    );
}

/// 日志里右键一个提交：从指向它的分支的子菜单把这个分支合并到当前分支。
#[test]
fn a_branch_on_a_commit_merges_from_the_commit_menu() {
    use crate::app::git::branch::BranchOp;
    use crate::app::input::context_menu::MenuTarget;
    let dir = search_folder("git-log-branch-merge");
    if !make_repo(&dir) {
        return;
    }
    git_in(&dir, &["switch", "-q", "-c", "dev"]);
    std::fs::write(dir.join("dev.txt"), "dev\n").unwrap();
    git_in(&dir, &["add", "dev.txt"]);
    git_in(&dir, &["commit", "-q", "-m", "dev 上的提交"]);
    git_in(&dir, &["switch", "-q", "main"]);
    let Some(mut app) = git_app(&dir) else {
        return;
    };
    app.git_refresh();
    assert!(show_all_log(&mut app));
    paint(&mut app);
    let view = app.editor.active().unwrap().log.as_deref().unwrap();
    let dev_tip = view
        .commits
        .iter()
        .find(|c| c.subject == "dev 上的提交")
        .unwrap();
    let oid = dev_tip.oid.clone();
    let row = app.log_parts().list;
    app.open_context_menu(MenuTarget::LogCommit(oid), (row.x + 200.0, row.y + 40.0));
    paint(&mut app);
    shoot_if_asked(&mut app, "git-log-commit-branch-menu");
    let dev = (app.git.branches.iter())
        .position(|b| !b.remote && b.name == "dev")
        .unwrap();
    let merge = MenuCommand::GitBranch(BranchOp::Merge, dev);
    assert!(menu_commands(&app).contains(&(merge, true)));
    app.run_menu_command(merge);
    app.poll_branch_ops();
    let merged = Command::new("git")
        .arg("-C")
        .arg(&dir)
        .args(["merge-base", "--is-ancestor", "dev", "main"])
        .status()
        .unwrap();
    assert!(merged.success());
    let _ = std::fs::remove_dir_all(&dir);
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

#[test]
fn remotes_can_be_added_changed_and_removed() {
    let dir = search_folder("git-remotes");
    let Some(work) = repo_with_remote(&dir) else {
        return;
    };
    let Some(mut app) = git_app(&work) else {
        return;
    };
    let names = |app: &App| -> Vec<Remote> { app.git.remote_list.clone() };
    assert_eq!(names(&app)[0].name, "origin");

    // 添加：名称和地址都要填，名称不能重复。
    app.run_branch_command(MenuCommand::GitAddRemote);
    paint(&mut app);
    let plan = |app: &App| app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    assert!(!plan(&app).enabled);
    let form = app.overlays.form_dialog.as_mut().unwrap();
    form.name.set_text("origin");
    form.second.set_text("https://example.com/a.git");
    assert!(plan(&app).problem.is_some());
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("up");
    assert!(plan(&app).enabled);
    assert!(
        !app.overlays
            .form_dialog
            .as_ref()
            .unwrap()
            .second
            .is_masked()
    );
    paint(&mut app);
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_none());
    let list = names(&app);
    assert!(list.iter().any(|r| r.name == "up"), "{list:?}");

    // 修改地址：输入框里是现在的地址。
    let index = list.iter().position(|r| r.name == "up").unwrap();
    app.run_branch_command(MenuCommand::GitRemote(RemoteOp::Edit, index));
    let form = app.overlays.form_dialog.as_mut().unwrap();
    assert!(matches!(form.kind, FormKind::Remote { .. }));
    assert_eq!(form.focus, DialogPart::Branch);
    assert_eq!(form.name.text(), "https://example.com/a.git");
    form.name.set_text("https://example.com/b.git");
    paint(&mut app);
    app.submit_form_dialog();
    assert_eq!(
        output_of(&work, &["remote", "get-url", "up"]).trim(),
        "https://example.com/b.git"
    );

    // 移除。没有窗口时确认直接通过。
    let index = (names(&app).iter()).position(|r| r.name == "up").unwrap();
    app.run_branch_command(MenuCommand::GitRemote(RemoteOp::Remove, index));
    assert!(!output_of(&work, &["remote"]).contains("up"));
    assert!(names(&app).iter().all(|r| r.name != "up"));
}

/// 打开的目录不是仓库时，提交视图给出「初始化仓库」和「克隆仓库…」；初始化以后按项目类型生成
/// `.gitignore`，开着的 Git 输出标签不用重开就看得到这条命令。
#[test]
fn a_folder_without_a_repository_offers_to_initialize_one() {
    let dir = search_folder("git-no-repository");
    std::fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let dir = app.editor.root().unwrap().to_path_buf();
    app.run_action(Action::ShowCommit);
    // 查找仓库的结果由事件循环收取；测试里没有事件循环，这里收一次。
    app.git_take_scan();
    paint(&mut app);
    assert!(app.git_no_repository());
    let hit = |app: &App, target| app.hits.commit.iter().any(|(_, t)| *t == target);
    assert!(hit(&app, CommitTarget::InitRepository));
    assert!(hit(&app, CommitTarget::CloneRepository));

    // 先打开输出标签，再初始化：标签里随后出现这条命令，仍是同一个标签。
    app.show_git_output();
    let tabs = app.editor.documents.len();
    let output = |app: &App| {
        let title = winc_i18n::t!("git-output-title");
        let doc = (app.editor.documents.iter()).find(|d| d.title.as_deref() == Some(title));
        doc.unwrap().text().rope().unwrap().to_string()
    };
    let ours = format!("{}\n$ git init", dir.display());
    assert!(!output(&app).contains(&ours));
    app.press_commit(CommitTarget::InitRepository);
    app.refresh_git_output();
    assert!(output(&app).contains(&ours), "{}", output(&app));
    assert_eq!(app.editor.documents.len(), tabs);

    // 成了仓库：不再是空状态；`.gitignore` 里有 Rust 项目的构建目录，已有的文件不会被覆盖。
    assert_eq!(app.git.root.as_deref(), Some(dir.as_path()));
    assert!(!app.git_no_repository());
    let ignore = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
    assert!(ignore.lines().any(|line| line == "/target/"), "{ignore}");
    std::fs::write(dir.join(".gitignore"), "mine\n").unwrap();
    app.git_init();
    assert_eq!(
        std::fs::read_to_string(dir.join(".gitignore")).unwrap(),
        "mine\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 有两个远程时，「拉取自…」从选的远程分支拉取，可以合并或变基；「推送到…」在关了推送确认
/// 时仍打开推送对话框，推到选的远程。
#[test]
fn pull_from_and_push_to_choose_another_remote() {
    use crate::app::git::form::Direction;
    let dir = sample_folder("git-two-remotes");
    let Some(work) = repo_with_remote(&dir) else {
        return;
    };
    let git = |at: &Path, args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(at)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        (out.status.success()).then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    // 第二个远程 `mirror` 上另有提交，由另一个克隆推上去。
    let mirror = dir.join("mirror.git");
    let mirror_url = mirror.to_str().unwrap();
    git(&dir, &["init", "-q", "--bare", "-b", "main", "mirror.git"]).unwrap();
    git(&work, &["remote", "add", "mirror", mirror_url]).unwrap();
    git(&work, &["push", "-q", "mirror", "main"]).unwrap();
    let other = dir.join("other");
    git(&dir, &["clone", "-q", mirror_url, "other"]).unwrap();
    let push_mirror = |subject: &str| {
        git(&other, &["commit", "-q", "--allow-empty", "-m", subject]).unwrap();
        git(&other, &["push", "-q", "origin", "main"]).unwrap();
        git(&work, &["fetch", "-q", "mirror"]).unwrap();
    };
    push_mirror("镜像上的提交");
    // 变基时由 Winc 运行的 `git` 写提交，需要仓库里配置的身份。
    git(&work, &["config", "user.name", "t"]).unwrap();
    git(&work, &["config", "user.email", "t@t"]).unwrap();
    let Some(mut app) = git_app(&work) else {
        return;
    };
    app.git_refresh();
    let form = |app: &App| match &app.overlays.form_dialog.as_ref().unwrap().kind {
        FormKind::Transfer(form) => form.as_ref().clone(),
        kind => panic!("{kind:?}"),
    };

    // 两项在「⋯」菜单的远程仓库子菜单最上面。
    use crate::app::input::context_menu::MenuEntry;
    let remotes = (app.commit_more_menu().into_iter())
        .find_map(|entry| match entry {
            MenuEntry::Submenu(title, items) if title == "远程仓库" => Some(items),
            _ => None,
        })
        .unwrap();
    let transfer = [Action::GitPullFrom, Action::GitPushTo]
        .map(|action| MenuEntry::Item(MenuCommand::GitAction(action), true));
    assert_eq!(remotes[..2], transfer);

    // 默认是上游 `origin/main`，没有新提交；换到 `mirror` 后列出那边的提交。
    app.run_action(Action::GitPullFrom);
    let shown = form(&app);
    assert_eq!(shown.direction, Direction::Pull);
    assert!(!app.overlays.form_dialog.as_ref().unwrap().copy);
    assert_eq!((shown.remote.as_str(), shown.total), ("origin", 0));
    app.choose_form_base(Some("mirror".into()));
    assert_eq!(form(&app).subjects, ["镜像上的提交"]);
    // 本地没有记下的远程分支不能拉取。
    let dialog = app.overlays.form_dialog.as_mut().unwrap();
    dialog.name.set_text("nope");
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert!(!app.form_plan(dialog).enabled);
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("main");
    app.submit_form_dialog();
    app.poll_branch_ops();
    assert!(app.overlays.form_dialog.is_none());
    let subject = |at: &Path, rev: &str| git(at, &["log", "-1", "--format=%s", rev]);
    assert_eq!(subject(&work, "HEAD").as_deref(), Some("镜像上的提交"));

    // 两边各有新提交时勾选「变基」：本地提交放到拉取的提交之后。
    // 本地提交改了文件：空提交在变基时可能被丢掉。
    push_mirror("镜像第二个");
    std::fs::write(work.join("local.txt"), "本地\n").unwrap();
    git(&work, &["add", "local.txt"]).unwrap();
    git(&work, &["commit", "-q", "-m", "本地提交"]).unwrap();
    // 仓库配置为变基拉取：「变基」默认勾上。
    git(&work, &["config", "pull.rebase", "true"]).unwrap();
    app.git_refresh();
    app.run_action(Action::GitPullFrom);
    assert!(app.overlays.form_dialog.as_ref().unwrap().copy);
    app.choose_form_base(Some("mirror".into()));
    app.submit_form_dialog();
    app.poll_branch_ops();
    assert_eq!(subject(&work, "HEAD").as_deref(), Some("本地提交"));
    assert_eq!(subject(&work, "HEAD~1").as_deref(), Some("镜像第二个"));

    // 关了推送确认，「推送到…」仍打开对话框；推到 `mirror`，上游不变。
    app.config.git_confirm_push = Some(false);
    app.git_refresh();
    app.run_action(Action::GitPushTo);
    assert!(matches!(form(&app).direction, Direction::Push(_)));
    app.choose_form_base(Some("mirror".into()));
    let dialog = app.overlays.form_dialog.as_mut().unwrap();
    dialog.name.set_text("-review");
    assert!(
        !app.form_plan(app.overlays.form_dialog.as_ref().unwrap())
            .enabled
    );
    let dialog = app.overlays.form_dialog.as_mut().unwrap();
    dialog.name.set_text("main");
    dialog.copy = true;
    git(&work, &["tag", "v1"]).unwrap();
    app.submit_form_dialog();
    app.poll_branch_ops();
    let head = git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(git(&mirror, &["rev-parse", "refs/tags/v1"]), head);
    assert_eq!(git(&mirror, &["rev-parse", "refs/heads/main"]), head);
    let upstream = git(&work, &["rev-parse", "--abbrev-ref", "@{upstream}"]);
    assert_eq!(upstream.as_deref(), Some("origin/main"));

    // 游离的 `HEAD` 上没有分支：两个对话框都不打开，说明原因。
    git(&work, &["switch", "-q", "--detach"]).unwrap();
    app.git_refresh();
    for action in [Action::GitPullFrom, Action::GitPushTo] {
        app.run_action(action);
        assert!(app.overlays.form_dialog.is_none(), "{action:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 设置的 Git 程序不存在时提交视图写明是哪个程序；清空设置后恢复正常。
#[test]
fn a_missing_git_program_is_named_and_clearing_it_recovers() {
    let dir = search_folder("git-custom-program");
    if !make_repo(&dir) {
        return;
    }
    let Some(mut app) = git_app(&dir) else {
        return;
    };
    app.git_refresh();
    assert!(app.git.status.is_some() && app.git.problem.is_none());

    app.set_git_path(Some("winc-no-such-git-program".to_owned()));
    assert_eq!(
        app.config.git_path.as_deref(),
        Some("winc-no-such-git-program")
    );
    assert!(app.git.status.is_none());
    let problem = app.git.problem.clone().unwrap_or_default();
    assert!(problem.contains("winc-no-such-git-program"), "{problem}");
    assert!(app.git.missing);

    app.set_git_path(None);
    assert!(app.git.status.is_some() && app.git.problem.is_none() && !app.git.missing);
    let _ = std::fs::remove_dir_all(&dir);
}
