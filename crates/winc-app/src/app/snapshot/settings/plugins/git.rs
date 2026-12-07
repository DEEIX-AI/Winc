//! 从 Git 地址安装与更新插件的流程、状态记录、清理和界面截图测试。

use std::sync::Arc;

use winc_backend::fs;
use winc_config::PluginSource;
use winc_editor::format::Cancel;
use winc_editor::git::Git;
use winc_i18n::t;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::NoticeKind;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget, PopupRow};
use crate::app::plugins::{PluginCatalog, PluginGitUpdate, cleanup_stale_temps, plugin_folders};

pub(super) fn local_git() -> Option<Git> {
    Git::find(&winc_editor::shell::Shell::with_vars(
        std::env::vars_os().collect(),
    ))
    .ok()
}

pub(super) fn file_url(path: &Path) -> String {
    if cfg!(windows) {
        format!("file:///{}", path.to_string_lossy().replace('\\', "/"))
    } else {
        format!("file://{}", path.display())
    }
}

pub(super) fn git_commit_all(git: &Git, repo: &Path, message: &str) -> String {
    git.operate(repo, &["add", "--all"]).unwrap();
    git.operate(
        repo,
        &[
            "-c",
            "maintenance.auto=false",
            "-c",
            "gc.auto=0",
            "-c",
            "user.name=tester",
            "-c",
            "user.email=tester@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            message,
        ],
    )
    .unwrap();
    git.branches(repo, &Cancel::default())
        .unwrap()
        .into_iter()
        .find(|branch| branch.current && !branch.remote)
        .unwrap()
        .oid
}

pub(super) fn init_repo(git: &Git, repo: &Path) {
    fs::create_dir_all(repo).unwrap();
    git.init(repo).unwrap();
}

pub(super) fn write_manifest(dir: &Path, id: &str, name: &str, version: &str) {
    fs::create_dir_all(dir).unwrap();
    let json = format!(r#"{{"id":"{id}","name":"{name}","version":"{version}","winc":">=0.2.0"}}"#);
    fs::write(dir.join("plugin.json"), json.as_bytes()).unwrap();
}

pub(super) fn temp_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.kind.is_dir() && entry.name.to_string_lossy().starts_with("~winc-plugin-")
        })
        .map(|entry| entry.path())
        .collect()
}

pub(super) fn reload_plugins(app: &mut App, root: &Path) {
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(
        root.to_path_buf(),
        &[],
        || true,
    ))));
}

pub(super) fn plugin_app(dir: &Path, root: &Path) -> App {
    let mut app = app_with(dir, false);
    app.config.plugins_enabled = Some(true);
    reload_plugins(&mut app, root);
    app
}

#[test]
fn plugin_git_install_locates_root_subfolder_rejects_ambiguous_and_cleans_temps() {
    let Some(git) = local_git() else {
        return;
    };
    let dir = search_folder("plugin-git-install");
    let root = dir.join("plugins");
    let mut app = plugin_app(&dir, &root);

    // 仓库根目录包含 plugin.json：安装后不含 .git，临时目录已清理，来源已记录。
    let repo_root = dir.join("repo-root");
    init_repo(&git, &repo_root);
    write_manifest(&repo_root, "acme.root", "Root Plugin", "1.0.0");
    let root_commit = git_commit_all(&git, &repo_root, "root plugin");
    let root_url = file_url(&repo_root);

    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(&git, &root_url, None, Cancel::default());
    assert!(app.overlays.form_dialog.is_none());
    let installed_root = root.join("acme.root");
    assert!(installed_root.join("plugin.json").is_file());
    assert!(!installed_root.join(".git").exists());
    assert!(temp_dirs(&root).is_empty());
    assert_eq!(
        app.state.plugin_source("acme.root"),
        Some(&PluginSource {
            url: root_url.clone(),
            commit: root_commit.clone(),
            path: None,
        })
    );

    // 第一层唯一子目录包含 plugin.json：正确定位子目录并安装。
    let repo_sub = dir.join("repo-sub");
    init_repo(&git, &repo_sub);
    write_manifest(&repo_sub.join("pkg"), "acme.sub", "Sub Plugin", "1.0.0");
    let sub_commit = git_commit_all(&git, &repo_sub, "sub plugin");
    let sub_url = file_url(&repo_sub);

    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(&git, &sub_url, None, Cancel::default());
    assert!(app.overlays.form_dialog.is_none());
    assert!(root.join("acme.sub/plugin.json").is_file());
    assert!(!root.join("acme.sub/.git").exists());
    assert!(temp_dirs(&root).is_empty());
    assert_eq!(
        app.state.plugin_source("acme.sub"),
        Some(&PluginSource {
            url: sub_url,
            commit: sub_commit,
            path: Some("pkg".into()),
        })
    );

    // `.git` 目录中的 plugin.json 绝不能被当作候选子目录。
    let dot_git_only = dir.join("dot-git-only");
    write_manifest(&dot_git_only.join(".git"), "acme.git", "Git", "1.0.0");
    assert_eq!(plugin_folders(&dot_git_only), Ok(Vec::new()));

    // 两个候选子目录时显示选择对话框，取消后清理临时目录。
    let repo_two = dir.join("repo-two");
    init_repo(&git, &repo_two);
    write_manifest(&repo_two.join("a"), "acme.a", "A", "1.0.0");
    write_manifest(&repo_two.join("b"), "acme.b", "B", "1.0.0");
    git_commit_all(&git, &repo_two, "two plugins");

    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(&git, &file_url(&repo_two), None, Cancel::default());
    assert!(app.overlays.form_dialog.is_none());
    assert!(app.overlays.plugin_input.is_some());
    assert_eq!(temp_dirs(&root).len(), 1);
    app.close_plugin_input();
    assert!(temp_dirs(&root).is_empty());

    // 克隆失败和取消时都必须清理临时目录。
    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(
        &git,
        &file_url(&dir.join("missing-repo")),
        None,
        Cancel::default(),
    );
    assert!(
        app.overlays
            .form_dialog
            .as_ref()
            .and_then(|dialog| dialog.error.as_ref())
            .is_some()
    );
    assert!(temp_dirs(&root).is_empty());
    app.close_form_dialog();

    let cancelled = Cancel::default();
    cancelled.cancel();
    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(&git, &root_url, None, cancelled);
    assert!(temp_dirs(&root).is_empty());
    app.close_form_dialog();

    // 拒绝替换确认时必须清理临时克隆目录。
    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(&git, &root_url, None, Cancel::default());
    assert!(app.overlays.alert.is_some());
    assert_eq!(temp_dirs(&root).len(), 1);
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(app.overlays.alert.is_none());
    assert!(temp_dirs(&root).is_empty());

    // 隐藏窗口只关闭插件 Git 对话框并取消其克隆任务，不影响其他表单对话框和待回答的替换确认。
    app.open_clone_dialog();
    app.request_close(CloseRequest::CloseWindow);
    assert!(app.overlays.form_dialog.is_some());
    app.close_form_dialog();

    let running = Cancel::default();
    app.open_plugin_git_dialog();
    app.set_plugin_git_progress_for_test(30, running.clone());
    app.request_close(CloseRequest::CloseWindow);
    assert!(app.overlays.form_dialog.is_none());
    assert!(running.is_cancelled());

    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(&git, &root_url, None, Cancel::default());
    assert!(app.overlays.alert.is_some());
    assert_eq!(temp_dirs(&root).len(), 1);
    app.request_close(CloseRequest::CloseWindow);
    assert!(app.overlays.alert.is_some());
    assert_eq!(temp_dirs(&root).len(), 1);
    drop(app);
    assert!(temp_dirs(&root).is_empty());

    // 崩溃遗留的临时目录会被清理函数移除。
    let stale = root.join("~winc-plugin-999999-0");
    fs::create_dir_all(&stale).unwrap();
    fs::write(stale.join("leftover"), b"x").unwrap();
    cleanup_stale_temps(&root);
    assert!(!stale.exists());

    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_git_update_and_source_removal_follow_lifecycle() {
    let Some(git) = local_git() else {
        return;
    };
    let dir = search_folder("plugin-git-update");
    let root = dir.join("plugins");
    let mut app = plugin_app(&dir, &root);

    let repo = dir.join("repo");
    init_repo(&git, &repo);
    write_manifest(&repo, "acme.upd", "Updatable", "1.0.0");
    fs::write(repo.join("marker.txt"), b"v1").unwrap();
    let commit_v1 = git_commit_all(&git, &repo, "v1");
    let url = file_url(&repo);

    // 首次从 Git 安装并刷新目录，插件菜单出现「从 Git 更新」。
    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(&git, &url, None, Cancel::default());
    reload_plugins(&mut app, &root);
    let installed = root.join("acme.upd");
    let entries = app.plugin_menu_entries(&installed);
    assert!(
        entries.contains(&crate::app::input::context_menu::MenuEntry::Item(
            MenuCommand::UpdatePluginFromGit,
            true
        ))
    );

    // 远端提交未变时提示已是最新且不改动已安装文件。
    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(
        &git,
        &url,
        Some(PluginGitUpdate {
            id: "acme.upd".into(),
            commit: commit_v1.clone(),
            path: None,
        }),
        Cancel::default(),
    );
    assert!(app.overlays.form_dialog.is_none());
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.notices.kind(), Some(NoticeKind::Info));
    assert_eq!(
        fs::read_to_string(installed.join("marker.txt")).unwrap(),
        "v1"
    );
    assert!(temp_dirs(&root).is_empty());

    // 远端有新提交时进入替换确认（显示新旧版本），确认后替换文件并更新提交号。
    write_manifest(&repo, "acme.upd", "Updatable", "2.0.0");
    fs::write(repo.join("marker.txt"), b"v2").unwrap();
    let commit_v2 = git_commit_all(&git, &repo, "v2");
    assert_ne!(commit_v1, commit_v2);

    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(
        &git,
        &url,
        Some(PluginGitUpdate {
            id: "acme.upd".into(),
            commit: commit_v1,
            path: None,
        }),
        Cancel::default(),
    );
    assert!(app.overlays.form_dialog.is_none());
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.detail.contains("1.0.0") && alert.detail.contains("2.0.0"));
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(
        fs::read_to_string(installed.join("marker.txt")).unwrap(),
        "v2"
    );
    assert!(!installed.join(".git").exists());
    assert!(temp_dirs(&root).is_empty());
    assert_eq!(
        app.state.plugin_source("acme.upd"),
        Some(&PluginSource {
            url: url.clone(),
            commit: commit_v2,
            path: None,
        })
    );

    // 随后从本地文件夹重新安装同一标识时必须移除 Git 来源记录。
    let local_folder = dir.join("local-folder");
    write_manifest(&local_folder, "acme.upd", "Updatable", "2.1.0");
    app.prepare_plugin(local_folder, false);
    assert!(app.overlays.alert.is_some());
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(app.state.plugin_source("acme.upd"), None);
    reload_plugins(&mut app, &root);
    assert!(!app.plugin_menu_entries(&installed).contains(
        &crate::app::input::context_menu::MenuEntry::Item(MenuCommand::UpdatePluginFromGit, true)
    ));

    // 再次从 Git 安装后移除插件时同样清除 Git 来源记录。
    app.open_plugin_git_dialog();
    app.run_plugin_git_local_for_test(&git, &url, None, Cancel::default());
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.state.plugin_source("acme.upd").is_some());
    reload_plugins(&mut app, &root);
    app.remove_plugin(installed);
    assert_eq!(app.state.plugin_source("acme.upd"), None);

    delete_for_test(&dir).unwrap();
}

#[test]
fn update_all_goes_on_after_a_cancelled_confirmation() {
    let Some(git) = local_git() else {
        return;
    };
    let dir = search_folder("plugin-git-update-all");
    let root = dir.join("plugins");
    let mut app = plugin_app(&dir, &root);
    app.use_local_plugin_git_for_test(git.clone());
    let ids = ["acme.first", "acme.second"];
    for id in ids {
        let repo = dir.join(id);
        init_repo(&git, &repo);
        write_manifest(&repo, id, id, "1.0.0");
        fs::write(repo.join("marker.txt"), b"v1").unwrap();
        git_commit_all(&git, &repo, "v1");
        app.open_plugin_git_dialog();
        app.run_plugin_git_local_for_test(&git, &file_url(&repo), None, Cancel::default());
    }
    for id in ids {
        let repo = dir.join(id);
        write_manifest(&repo, id, id, "2.0.0");
        fs::write(repo.join("marker.txt"), b"v2").unwrap();
        let commit = git_commit_all(&git, &repo, "v2");
        app.state.record_plugin_update(id, Ok(&commit));
    }
    reload_plugins(&mut app, &root);
    assert_eq!(app.settings.listed.plugin_update_count(), 2);

    // 取消第一个插件的替换确认后继续第二个，确认后替换并清除它的更新提示。
    app.update_all_plugins();
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .message
            .contains("acme.first")
    );
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .message
            .contains("acme.second")
    );
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(app.overlays.alert.is_none());
    assert!(!app.plugin_update_all_running());
    let marker = |id: &str| fs::read_to_string(root.join(id).join("marker.txt")).unwrap();
    assert_eq!(marker("acme.first"), "v1");
    assert_eq!(marker("acme.second"), "v2");
    assert!(app.state.plugin_update("acme.first").is_some());
    assert_eq!(app.state.plugin_update("acme.second"), None);
    reload_plugins(&mut app, &root);
    assert_eq!(app.settings.listed.plugin_update_count(), 1);
    assert!(temp_dirs(&root).is_empty());
    delete_for_test(&dir).unwrap();
}

#[test]
fn plugin_git_install_menu_and_cloning_dialog_snapshots() {
    let dir = search_folder("settings-plugins-git-ui");
    let root = dir.join("plugins");
    let mut app = plugin_app(&dir, &root);

    app.open_settings();
    app.settings_show_page(SettingsPage::Plugins);
    click_part(&mut app, SettingsPart::Action(Setting::InstallPlugin));
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::InstallPlugin);
    assert_eq!(
        menu.entries,
        [
            MenuEntry::Item(MenuCommand::InstallPluginGit, true),
            MenuEntry::Item(MenuCommand::PickPluginFolder, true),
            MenuEntry::Item(MenuCommand::PickPluginArchive, true),
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::PickDevelopmentPluginFolder, true),
            MenuEntry::Item(MenuCommand::NewPlugin, true),
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::OpenPluginsFolder, true),
        ]
    );
    shoot_if_asked(&mut app, "settings-plugins-install-menu");

    let menu = app.overlays.context_menu.as_ref().unwrap();
    let level = &menu.popup.as_ref().unwrap().levels[0];
    assert!(matches!(&level.rows[0], PopupRow::Item { .. }));
    let rect = level.row_rects[0];
    click(&mut app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    let layout = app.dialog_layout();
    assert_eq!(layout.second.w, 0.0);
    assert!(layout.location.is_none());

    let plan = |app: &App| app.form_plan(app.overlays.form_dialog.as_ref().unwrap());
    assert!(!plan(&app).enabled);

    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("http://example.com/plugin.git");
    assert!(!plan(&app).enabled);
    assert_eq!(
        plan(&app).problem.as_deref(),
        Some(t!("settings-plugin-git-https-only"))
    );

    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("https://user:token@example.com/plugin.git");
    assert!(!plan(&app).enabled);
    assert_eq!(
        plan(&app).problem.as_deref(),
        Some(t!("settings-plugin-git-no-credentials"))
    );

    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("https://example.com/plugin.git");
    assert!(plan(&app).enabled);
    assert!(plan(&app).problem.is_none());

    let cancel = Cancel::default();
    app.set_plugin_git_progress_for_test(45, cancel.clone());
    shoot_if_asked(&mut app, "settings-plugins-git-cloning");
    assert_eq!(app.plugin_git_progress(), Some(45));

    app.close_form_dialog();
    assert!(app.overlays.form_dialog.is_none());
    assert!(cancel.is_cancelled());
    delete_for_test(&dir).unwrap();
}
