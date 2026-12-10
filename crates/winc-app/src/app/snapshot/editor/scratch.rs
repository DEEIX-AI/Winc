//! 临时文件的测试：启动页面、新建文件的默认语言、粘贴时识别语言、最近选择的语言。

use super::*;
use winc_config::StartupView;

#[test]
fn the_startup_view_applies_only_when_nothing_is_restored() {
    let mut app = blank_app(false);
    app.show_startup_view();
    assert_eq!(app.editor.tab_count(), 0);
    app.config.startup_view = Some(StartupView::NewFile);
    app.show_startup_view();
    assert_eq!(app.editor.tab_count(), 1);
    assert!(!app.editor.active().unwrap().is_dirty());
    assert!(app.is_blank());
    // 已有标签或打开了目录时不新建。
    app.show_startup_view();
    assert_eq!(app.editor.tab_count(), 1);
    let dir = sample_folder("scratch-startup");
    let mut app = app_with(&dir, false);
    app.config.startup_view = Some(StartupView::NewFile);
    app.show_startup_view();
    assert_eq!(app.editor.tab_count(), 0);
    let _ = std::fs::remove_dir_all(&dir);

    #[cfg(unix)]
    {
        // 终端开在编辑区；终端模块关闭时按开始页处理。
        let dir = sample_folder("scratch-startup-terminal");
        for enabled in [false, true] {
            let mut app = blank_app(false);
            app.config.terminal_enabled = Some(enabled);
            app.config.startup_view = Some(StartupView::Terminal);
            let _helper = app.attach_recording_helper(&dir);
            app.show_startup_view();
            app.open_startup_terminal();
            let opened = app.editor.documents.iter().filter(|doc| doc.terminal);
            assert_eq!(opened.count(), usize::from(enabled), "终端模块：{enabled}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
