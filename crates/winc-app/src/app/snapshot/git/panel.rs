//! Git 面板的测试：面板模式下日志在编辑区下方的面板中，与编辑区的标签之间整体移动。

use super::*;
use crate::app::git::log::LogTarget;
use crate::app::git::panel::PanelHit;

/// 打开一个有历史的仓库，切到面板模式（测试默认是编辑区模式），按 ⌘9 显示面板。
fn panel_app(name: &str, dark: bool) -> Option<(App, PathBuf)> {
    let dir = search_folder(name);
    let made = use_template(&dir, Template::Panel, |dir| {
        if !build_repo(dir) {
            return false;
        }
        git_in(dir, &["add", "-A"]);
        git_in(dir, &["commit", "-q", "-m", "base"]);
        build_log_history(dir, 6);
        true
    });
    if !made {
        skip_without_git("无法用 git 建测试仓库");
        return None;
    }
    let (mut app, root) = open_git_app(&dir, dark)?;
    app.config.git_log_placement = Some(winc_config::LogPlacement::Panel);
    app.git.panel.docked = true;
    app.git_refresh();
    app.run_action(Action::GitShowLog);
    paint(&mut app);
    Some((app, root))
}

/// ⌘9 在窗口底部显示 Git 面板，横跨侧栏和编辑区，日志在其中、不占编辑区的标签；焦点在面板上
/// 时再按隐藏，再按显示原来的日志。
#[test]
fn the_log_opens_in_a_panel_below_the_editor() {
    let Some((mut app, root)) = panel_app("git-panel", false) else {
        return;
    };
    assert!(app.git_panel_shown() && app.log_active());
    assert_eq!(app.focus, Focus::GitPanel);
    let (panel, editor, sidebar) = (app.layout.git_panel, app.layout.editor, app.layout.sidebar);
    assert!(panel.h > 0.0 && editor.bottom() < panel.y && sidebar.bottom() < panel.y);
    assert_eq!((panel.x, panel.right()), (sidebar.x, editor.right()));
    assert_eq!(panel.bottom(), app.layout.status.y);
    assert!(!app.editor.documents.iter().any(|d| d.log.is_some()));
    let view = app.log_view().unwrap();
    assert!(view.commits.len() > 3);
    // 日志画在面板里：提交的行在面板中，点击、按键都作用于面板里的日志。
    let (row, _) = *(app.hits.log.iter())
        .find(|(_, t)| *t == LogTarget::Row(2))
        .unwrap();
    assert!(panel.contains(row.x + 4.0, row.y + 4.0));
    app.press_log(LogTarget::Row(2));
    app.log_key(&Key::Named(NamedKey::ArrowDown));
    assert_eq!(app.log_view().unwrap().selected, Some(3));
    // 编辑文字的命令不作用于编辑区的文档。
    assert!(!app.action_available(Action::SelectAll));
    assert!(app.action_available(Action::Copy));

    let id = app.log_doc().unwrap().id;
    app.run_action(Action::GitShowLog);
    assert!(!app.git_panel_shown());
    assert_ne!(app.focus, Focus::GitPanel);
    app.run_action(Action::GitShowLog);
    assert!(app.git_panel_shown());
    assert_eq!(app.log_doc().unwrap().id, id);
    assert_eq!(app.log_view().unwrap().selected, Some(3));
    let _ = std::fs::remove_dir_all(&root);
}

/// 「移至编辑区」把日志变成编辑区的标签、关闭面板；标签栏右端的「移至面板」再移回去，选中的
/// 提交不变。两个按钮不改设置中的日志位置：移到编辑区的日志关闭后，状态栏仍有 Git 面板开关。
#[test]
fn the_log_moves_between_the_panel_and_an_editor_tab() {
    let Some((mut app, root)) = panel_app("git-panel-move", false) else {
        return;
    };
    app.press_log(LogTarget::Row(1));
    app.press_git_panel(PanelHit::ToEditor);
    assert!(!app.git.panel.docked && !app.git_panel_shown());
    assert_eq!(app.layout.git_panel.h, 0.0);
    let doc = app.editor.active().unwrap();
    assert!(doc.log.is_some());
    assert_eq!(app.log_view().unwrap().selected, Some(1));
    paint(&mut app);
    assert!(app.layout.terminal_return.w > 0.0);

    app.press_git_panel(PanelHit::ToPanel);
    assert!(app.git.panel.docked && app.git_panel_shown());
    assert!(!app.editor.documents.iter().any(|d| d.log.is_some()));
    assert_eq!(app.log_view().unwrap().selected, Some(1));

    app.press_git_panel(PanelHit::ToEditor);
    app.run_action(Action::CloseTab);
    assert!(app.git.panel.docked && app.git_panel_button());
    let placement = app.config.git_log_placement;
    assert_eq!(placement, Some(winc_config::LogPlacement::Panel));
    let _ = std::fs::remove_dir_all(&root);
}

/// 最大化的面板盖在侧栏、编辑区和终端上面：其中的悬停、滚轮和右键都归面板里的日志，不落到
/// 下面的文件树或编辑区。
#[test]
fn a_maximized_panel_takes_the_input_over_the_sidebar() {
    use crate::app::input::context_menu::MenuTarget;
    use crate::app::scroll::ScrollTarget;

    let Some((mut app, root)) = panel_app("git-panel-full", false) else {
        return;
    };
    app.press_git_panel(PanelHit::Maximize);
    paint(&mut app);
    // 分支面板在侧栏的位置上。
    let branches = app.log_parts().branches;
    assert!(
        app.layout
            .sidebar
            .contains(branches.x + 20.0, branches.y + 20.0)
    );
    let at = (branches.x + 20.0, branches.y + 60.0);
    app.on_mouse_move(at.0, at.1);
    assert!(matches!(
        app.pointer.hover,
        Hover::Log(_) | Hover::GitPanel(_)
    ));
    assert_eq!(app.scroll_target_at(at.0, at.1), ScrollTarget::LogBranches);
    // 分支面板的一行在文件树的位置上：右键是分支的菜单，不是文件树的菜单。
    let sidebar = app.layout.sidebar;
    let (row, _) = *(app.hits.log.iter())
        .find(|(r, t)| {
            let (x, y) = (r.x + 20.0, r.y + r.h / 2.0);
            matches!(t, LogTarget::BranchRow(_))
                && sidebar.contains(x, y)
                && app.log_branch_context_target(x, y).is_some()
        })
        .unwrap();
    assert!(app.layout.tree.contains(row.x + 20.0, row.y + row.h / 2.0));
    right_click(&mut app, (row.x + 20.0, row.y + row.h / 2.0));
    let menu = app.overlays.context_menu.as_ref().map(|m| m.target.clone());
    assert!(matches!(menu, Some(MenuTarget::BranchOps(_))), "{menu:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// 设置里的「日志位置」：改为编辑区时已打开的日志变成编辑区的标签，并写入配置；启动时按配置
/// 决定日志在哪里。
#[test]
fn the_log_placement_setting_moves_the_logs_and_is_remembered() {
    use winc_config::LogPlacement;

    let Some((mut app, root)) = panel_app("git-panel-setting", false) else {
        return;
    };
    app.set_log_placement(LogPlacement::Editor);
    assert!(!app.git.panel.docked && !app.git_panel_shown());
    assert!(app.editor.active().unwrap().log.is_some());
    app.set_log_placement(LogPlacement::Panel);
    assert!(app.git_panel_shown());
    // 另一个窗口改了配置文件：本窗口随之移动日志。
    let mut config = app.config.clone();
    config.git_log_placement = Some(LogPlacement::Editor);
    app.adopt_config(config);
    assert!(!app.git.panel.docked);
    // 另一个窗口改回面板：日志移回面板，但不抢本窗口的焦点。
    app.focus = Focus::Editor;
    let mut config = app.config.clone();
    config.git_log_placement = Some(LogPlacement::Panel);
    app.adopt_config(config);
    assert!(app.git_panel_shown());
    assert_eq!(app.focus, Focus::Editor);
    app.set_log_placement(LogPlacement::Editor);
    assert!(app.editor.active().unwrap().log.is_some());

    let config = Config {
        git_log_placement: Some(LogPlacement::Editor),
        ..Config::default()
    };
    let fresh = App::for_test(Editor::default(), config);
    assert!(!fresh.git.panel.docked);
    let fresh = App::for_test(Editor::default(), Config::default());
    assert!(fresh.git.panel.docked);
    let _ = std::fs::remove_dir_all(&root);
}

/// 焦点不在面板上时，编辑区的后退、前进不被面板中的日志接走；焦点在面板上时 `⌘W` 关的是面板
/// 中的日志，没有编辑区标签时也不改为关闭窗口。
#[test]
fn editor_keys_stay_with_the_editor_unless_the_panel_has_focus() {
    let Some((mut app, root)) = panel_app("git-panel-keys", false) else {
        return;
    };
    let oid = app.log_view().unwrap().commits[2].oid.clone();
    app.git.log.back.push(oid);
    app.focus = Focus::Editor;
    assert!(!app.log_navigate(false));
    assert_eq!(app.git.log.back.len(), 1);
    app.focus = Focus::GitPanel;
    assert!(app.log_navigate(false));

    assert!(app.editor.documents.is_empty());
    assert_eq!(app.keyboard_action(Action::CloseTab), Action::CloseTab);
    app.focus = Focus::LogFilter;
    app.run_action(Action::CloseTab);
    assert!(app.git.panel.docs.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// 关闭目录时面板中的日志一同关闭，面板隐藏。
#[test]
fn closing_the_folder_closes_the_panel_logs() {
    let Some((mut app, root)) = panel_app("git-panel-close-folder", false) else {
        return;
    };
    app.git_file_history(&root.join("src/main.rs"));
    assert_eq!(app.git.panel.docs.len(), 2);
    app.close_folder_now();
    assert!(app.git.panel.docs.is_empty());
    assert!(!app.git_panel_shown() && !app.git.panel.open);
    let _ = std::fs::remove_dir_all(&root);
}

/// 截图：窗口底部的 Git 面板（`git-panel`、`git-panel-dark`），选中一个提交，打开着一个
/// 文件历史的标签；状态栏的面板开关（`git-panel-status`）；设置中的「日志位置」
/// （`git-panel-settings`）。
///
/// 运行：`WINC_SNAPSHOT_DIR=… cargo test -p winc-app shoot_git_panel -- --ignored`。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_git_panel() {
    for dark in [false, true] {
        let name = if dark { "git-panel-dark" } else { "git-panel" };
        let Some((mut app, root)) = panel_app(name, dark) else {
            return;
        };
        app.open_path(&root.join("src/main.rs"));
        app.git_file_history(&root.join("src/main.rs"));
        app.press_git_panel(PanelHit::Tab(0));
        app.change_log_query(|q| q.branches.clear());
        paint(&mut app);
        app.press_log(LogTarget::Row(2));
        paint(&mut app);
        shoot(&mut app, name);
        if !dark {
            // 状态栏右端的 Git 面板开关和它的提示。
            let item = crate::app::StatusItem::GitPanel;
            let (pill, _) = *(app.hits.status.iter()).find(|(_, i)| *i == item).unwrap();
            app.on_mouse_move(pill.x + 4.0, pill.y + 4.0);
            app.overlays.tooltip.since = Some(
                std::time::Instant::now()
                    - crate::theme::TOOLTIP_DELAY
                    - crate::app::animation::TOOLTIP_FADE,
            );
            shoot(&mut app, "git-panel-status");
            // 设置 → Git 中的「日志位置」。
            app.open_settings();
            app.settings_show_page(crate::layout::SettingsPage::Git);
            app.settle_animations();
            shoot(&mut app, "git-panel-settings");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
