//! 截图的测试：设置浮层，以及界面缩放后的窗口与设置。

use super::*;

#[test]
#[ignore = "截图，手动运行"]
fn snapshot_settings() {
    let dir = search_folder("settings-shot");

    for (tag, dark) in [("light", false), ("dark", true)] {
        let mut app = app_with(&dir.join("short.rs"), dark);
        app.theme_choice = ThemeChoice::Auto;
        app.config.editor_font = Some("Menlo".to_owned());
        app.open_settings();
        paint(&mut app);

        // 第一页「外观」，鼠标停在分类栏的「编辑器」上。
        let (x, y) = settings_point(&app, SettingsPart::Page(SettingsPage::Editor));
        app.on_mouse_move(x, y);
        shoot(&mut app, &format!("settings-{tag}"));

        // 切换到「编辑器」页，鼠标停在字号的加号上。
        app.settings_show_page(SettingsPage::Editor);
        let (x, y) = settings_point(&app, SettingsPart::Increase(Setting::EditorSize));
        app.on_mouse_move(x, y);
        shoot(&mut app, &format!("settings-editor-{tag}"));

        // 用键盘移到 Tab 宽度一项上。
        for _ in 0..2 {
            app.settings_move(true);
        }
        app.on_mouse_move(4.0, 4.0);
        shoot(&mut app, &format!("settings-keyboard-{tag}"));

        // 修改字体名，输入系统中不存在的名称。
        app.settings_start_editing(Setting::EditorFont);
        app.edit_field(|f| {
            f.select_all();
            f.insert("Comic Sanz")
        });
        app.settings_commit_field();
        shoot(&mut app, &format!("settings-error-{tag}"));

        // 离开输入框：输入退回原值，出错原因仍留在该行。
        app.settings_leave_field();
        shoot(&mut app, &format!("settings-error-left-{tag}"));

        // 窗口很矮时，卡片缩小到窗口以内，内容区域改为滚动。
        app.settings.error = None;
        app.frame.renderer = Some(offscreen(&app, (820.0, 420.0), SCALE));
        app.relayout();
        shoot(&mut app, &format!("settings-small-{tag}"));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// 截图：界面缩放为 125%、150%、200% 时的窗口和设置（`zoom-<百分比>`、`zoom-<百分比>-settings`）。
///
/// 窗口的物理尺寸不变，界面、编辑区和终端一同放大。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_zoom() {
    let dir = search_folder("zoom-shot");
    for zoom in [125, 150, 200] {
        let mut app = app_with(&dir.join("short.rs"), false);
        app.config.terminal_enabled = Some(true);
        app.set_zoom(zoom);
        app.on_mouse_move(4.0, 4.0);
        shoot(&mut app, &format!("zoom-{zoom}"));
        app.open_settings();
        shoot(&mut app, &format!("zoom-{zoom}-settings"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
