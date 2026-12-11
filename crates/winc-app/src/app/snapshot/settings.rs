//! 设置浮层的测试：模态行为、键盘遍历、快捷键打开、分类列表的滚动、窗口位置的记录，以及开始页的
//! 首次设置。

// 格式化设置页的测试用 sh 脚本冒充格式化工具。
mod appearance;
mod plugins;
mod shortcuts;
mod transfer;

use super::*;

#[test]
fn turning_off_window_restore_forgets_the_saved_frame() {
    let dir = sample_folder("settings-window");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.state.window = Some(winc_config::WindowFrame {
        position: Some((10.0, 20.0)),
        width: 900.0,
        height: 600.0,
        scale: 1.0,
        maximized: false,
    });
    assert!(app.switch_on(Setting::RestoreWindow));
    app.settings_toggle(Setting::RestoreWindow);
    assert_eq!(app.config.restore_window, Some(false));
    assert_eq!(app.state.window, None);

    std::fs::remove_dir_all(&dir).unwrap();
}
