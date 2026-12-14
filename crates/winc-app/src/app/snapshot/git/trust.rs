//! 仓库配置信任的测试：询问是否信任的提示框、提示框未能弹出时的再次询问。

use super::*;
#[cfg(unix)]
use winc_i18n::t;

/// 在仓库 `root` 的配置中设置凭据助手：`git` 获取、推送时会运行该命令。
fn add_credential_helper(root: &Path) {
    git_in(
        root,
        &[
            "config",
            "credential.helper",
            "store --file=.git/credentials",
        ],
    );
}

/// 回归（#570）：开启「信任所有仓库」后不再询问，获取等会运行仓库配置命令的操作照常进行；
/// 关闭后恢复询问。
#[test]
fn trusting_all_repositories_skips_the_question() {
    use crate::layout::Setting;

    let Some((mut app, root)) = git_app("git-trust-all", false) else {
        return;
    };
    add_credential_helper(&root);
    app.settings_toggle(Setting::GitTrustAllRepositories);
    assert_eq!(app.config.git_trust_all_repositories, Some(true));
    app.tick();
    assert!(app.overlays.alert.is_none());
    let git = app.git.tool.get().unwrap();
    assert!(git.known_untrusted(&root).is_none());
    assert!(git.untrusted(&root).is_none());

    app.settings_toggle(Setting::GitTrustAllRepositories);
    app.tick();
    assert!(git.untrusted(&root).is_some());
    let asked = app
        .overlays
        .alert
        .as_ref()
        .map(|a| a.message.clone())
        .unwrap();
    assert!(asked.contains("git-trust-all"), "{asked}");
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
fn write_hook(root: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = root.join(".git/hooks").join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
fn git_stdout(root: &Path, args: &[&str]) -> String {
    let result = Command::new(git_program())
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(result.status.success(), "{args:?}");
    String::from_utf8(result.stdout).unwrap()
}

#[cfg(unix)]
#[test]
fn trust_review_rechecks_hooks_and_resumes_the_picked_commit_once() {
    let Some((mut app, root)) = git_app("git-trust-resume-picks", false) else {
        return;
    };
    let marker = root.join(".git/ran");
    write_hook(&root, "pre-commit", "echo initial >> .git/ran");
    app.git.commit.message.set_text("approved commit");
    app.git_commit();
    assert!(app.overlays.alert.is_some());
    assert!(!marker.exists());

    press_alert(&mut app, 1);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap()
            .contains("echo initial")
    );
    assert!(app.state.trusted_repo(&root).is_none());
    assert!(!marker.exists());
    let id = app.editor.active().unwrap().id;
    app.close_tabs(vec![id]);

    write_hook(&root, "pre-commit", "echo updated >> .git/ran");
    press_alert(&mut app, 2);
    assert!(app.overlays.alert.is_some());
    assert!(app.state.trusted_repo(&root).is_none());
    assert!(!marker.exists());

    press_alert(&mut app, 2);
    assert!(app.overlays.alert.is_none());
    assert_eq!(fs::read_to_string(&marker).unwrap(), "updated\n");
    assert_eq!(
        git_stdout(&root, &["log", "-1", "--format=%s"]),
        "approved commit\n"
    );

    app.show_git_trust_records(0);
    press_alert(&mut app, 1);
    assert!(app.state.trusted_repo(&root).is_none());
    assert!(app.git.tool.get().unwrap().known_untrusted(&root).is_some());
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn trust_stage_cancels_safely_and_requires_a_fresh_action_for_changed_content() {
    use winit::keyboard::{Key, NamedKey};

    let Some((mut app, root)) = git_app("git-trust-resume-stage", false) else {
        return;
    };
    let path = root.join("src/main.rs");
    write_hook(&root, "pre-commit", "exit 0");
    app.stage_paths(std::slice::from_ref(&path), true);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.state.trusted_repo(&root).is_none());
    assert!(git_stdout(&root, &["diff", "--cached", "--name-only"]).is_empty());

    app.stage_paths(std::slice::from_ref(&path), true);
    fs::write(&path, "fn changed_while_waiting() {}\n").unwrap();
    press_alert(&mut app, 2);
    assert!(app.state.trusted_repo(&root).is_some());
    assert!(git_stdout(&root, &["diff", "--cached", "--name-only"]).is_empty());

    app.stage_paths(std::slice::from_ref(&path), true);
    assert_eq!(
        git_stdout(&root, &["diff", "--cached", "--name-only"]),
        "src/main.rs\n"
    );

    app.show_git_trust_records(0);
    press_alert(&mut app, 2);
    press_alert(&mut app, 1);
    press_alert(&mut app, 0);
    git_in(&root, &["reset", "--quiet", "--", "src/main.rs"]);
    app.git_refresh();
    if app.overlays.alert.is_some() {
        press_alert(&mut app, 0);
    }
    app.stage_paths(std::slice::from_ref(&path), true);
    press_alert(&mut app, 2);
    assert_eq!(
        git_stdout(&root, &["diff", "--cached", "--name-only"]),
        "src/main.rs\n"
    );
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn trust_resumes_gitlink_writes_and_stops_if_its_head_moves() {
    let Some((mut app, root)) = git_app("git-trust-resume-gitlink", false) else {
        return;
    };
    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    git_in(&sub, &["init", "-q"]);
    let commit = || {
        git_in(
            &sub,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-qm",
                "submodule",
            ],
        )
    };
    commit();
    git_in(&root, &["add", "sub"]);
    git_in(&root, &["commit", "-qm", "add gitlink"]);
    commit();
    app.git_refresh();
    write_hook(&root, "pre-commit", "exit 0");
    app.stage_paths(std::slice::from_ref(&sub), true);
    assert_eq!(
        app.overlays.alert.as_ref().unwrap().buttons[2].title,
        t!("git-trust-continue")
    );
    commit();
    press_alert(&mut app, 2);
    assert_eq!(app.notices.text(), Some(t!("git-trust-context-changed")));
    assert!(git_stdout(&root, &["diff", "--cached", "--name-only", "--", "sub"]).is_empty());

    // Change the hook fingerprint to trigger a fresh trust decision.
    write_hook(&root, "pre-commit", "# changed\nexit 0");
    app.stage_paths(std::slice::from_ref(&sub), true);
    press_alert(&mut app, 2);
    let expected = git_stdout(&sub, &["rev-parse", "HEAD"]);
    let actual = git_stdout(&root, &["rev-parse", ":sub"]);
    assert_eq!(actual, expected);

    commit();
    app.git_refresh();
    write_hook(&root, "pre-commit", "# changed again\nexit 0");
    app.set_commit_checked(std::slice::from_ref(&sub), true);
    app.git.commit.message.set_text("commit gitlink");
    app.git_commit();
    assert_eq!(
        app.overlays.alert.as_ref().unwrap().buttons[2].title,
        t!("git-trust-continue")
    );
    press_alert(&mut app, 2);
    assert_eq!(
        git_stdout(&root, &["rev-parse", "HEAD:sub"]),
        git_stdout(&sub, &["rev-parse", "HEAD"])
    );
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn trust_prompt_explains_when_the_original_context_is_unavailable() {
    let Some((mut app, root)) = git_app("git-trust-context-unavailable", false) else {
        return;
    };
    let path = root.join("src/main.rs");
    fs::create_dir(root.join(".git/sequencer")).unwrap();
    write_hook(&root, "pre-commit", "exit 0");
    app.stage_paths(std::slice::from_ref(&path), true);
    let alert = app.overlays.alert.as_ref().unwrap();
    assert_eq!(alert.buttons[2].title, t!("git-trust-allow"));
    assert!(
        alert
            .detail
            .contains(t!("git-trust-context-unavailable-prompt"))
    );
    press_alert(&mut app, 2);
    assert_eq!(
        app.notices.text(),
        Some(t!("git-trust-context-unavailable"))
    );
    assert!(git_stdout(&root, &["diff", "--cached", "--name-only"]).is_empty());
    let _ = fs::remove_dir_all(&root);
}
