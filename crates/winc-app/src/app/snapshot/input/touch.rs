//! 触摸输入的集成测试：在实际布局上验证命中测试、滚动、连击和长按菜单。
//!
//! 离屏渲染的缩放比例为 `SCALE`（两倍），触摸坐标按物理像素传入。

use super::*;
use winit::event::{DeviceId, Touch, TouchPhase};

fn touch(app: &mut App, id: u64, phase: TouchPhase, x: f32, y: f32) {
    app.on_touch(Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: PhysicalPosition::new(f64::from(x * SCALE), f64::from(y * SCALE)),
        force: None,
        id,
    });
}

fn document() -> App {
    let mut app = blank_app(false);
    app.new_file();
    app.run(Command::Insert("hello world\n".repeat(400)));
    app.editor.active_mut().unwrap().selection = winc_core::Selection::point(0);
    app.editor.active_mut().unwrap().scroll_line = 0.0;
    paint(&mut app);
    app
}

#[test]
fn touch_taps_position_the_caret_at_high_dpi_and_double_taps_select() {
    let mut app = document();
    let x = app.layout.text.x + TEXT_PAD + app.metrics.cell * 3.0;
    let y = app.layout.text.y + app.fonts.line_height / 2.0;
    touch(&mut app, 1, TouchPhase::Started, x, y);
    assert_eq!(app.editor.active().unwrap().selection.head, 0);
    touch(&mut app, 1, TouchPhase::Ended, x, y);
    let selected = app.editor.active().unwrap().selection;
    assert!(selected.is_empty());
    assert_eq!(selected.head, 3);
    touch(&mut app, 2, TouchPhase::Started, x, y);
    touch(&mut app, 2, TouchPhase::Ended, x, y);
    assert_eq!(
        app.editor.active().unwrap().selection,
        winc_core::Selection::new(0, 5)
    );
    assert_eq!(app.pointer.drag, Drag::None);
}

#[test]
fn stale_touch_contact_stops_blocking_the_mouse() {
    let mut app = document();
    let text = app.layout.text;
    let (x, y) = (text.x + text.w / 2.0, text.y + text.h / 2.0);
    touch(&mut app, 1, TouchPhase::Started, x, y);
    assert!(
        app.touch_blocks_mouse(),
        "接触点未结束时应忽略由触摸提升的鼠标事件"
    );
    // 模拟抬手事件丢失：超过 `STALE` 没有新的触摸事件时接触点失效，鼠标恢复响应；
    // 随后到达的抬手事件不再定位光标。
    app.touch.last_event = Some(Instant::now() - Duration::from_secs(2));
    assert!(!app.touch_blocks_mouse());
    assert!(!app.touch.active());
    touch(&mut app, 1, TouchPhase::Ended, x, y);
    assert_eq!(
        app.editor.active().unwrap().selection,
        winc_core::Selection::point(0)
    );
}

#[test]
fn the_system_title_bar_leaves_no_window_button_regions_in_the_top_bar() {
    let mut app = document();
    app.window.controls = false;
    app.relayout();
    paint(&mut app);
    // 没有窗口按钮时，左上角控件上方的空白不属于任何控件。
    assert_eq!(app.layout.controls, Rect::default());
    for x in [10.0, 44.0, 74.0] {
        assert!(
            !app.caption_controls().iter().any(|r| r.contains(x, 3.0)),
            "({x}, 3) 处不应有控件"
        );
    }
}

/// 检查顶栏中每一点：系统按标题栏处理（可拖动窗口）的位置与列入客户区的控件恰好互补。
fn verify_caption_controls(app: &App) {
    use crate::app::input::touch::WindowTouch;
    let controls = app.caption_controls();
    let size = app.layout.window;
    for y in (0..TOP_BAR_END as usize).step_by(2) {
        for x in (0..size.w as usize).step_by(2) {
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            // 系统命中测试先判断窗口边缘、后判断控件（`WindowHitTest::hit`），边缘处无须检查。
            let window = app.touch_window_at(x, y);
            if matches!(window, Some(WindowTouch::Resize(_))) {
                continue;
            }
            let caption = window == Some(WindowTouch::Move);
            let control = controls.iter().any(|r| r.contains(x, y));
            assert!(caption || control, "顶栏控件未列入客户区：({x}, {y})");
            assert!(!(caption && control), "顶栏空白处被列入客户区：({x}, {y})");
        }
    }
}

/// 顶栏中的控件都列入客户区，其余空白交给系统拖动窗口：侧栏、多个标签、终端和日志标签栏右端的
/// 「移至面板」各种布局下都成立。
#[test]
fn caption_controls_cover_top_bar_targets() {
    let mut app = document();
    app.window.controls = true;
    app.relayout();
    paint(&mut app);
    verify_caption_controls(&app);
    app.panels.sidebar.visible = true;
    app.relayout();
    paint(&mut app);
    verify_caption_controls(&app);
    app.new_file();
    app.new_file();
    paint(&mut app);
    verify_caption_controls(&app);
    app.open_log_document("Git Log");
    paint(&mut app);
    assert!(app.layout.terminal_return.w > 0.0);
    verify_caption_controls(&app);
    app.config.terminal_enabled = Some(true);
    app.terminal.primary.open = true;
    app.terminal
        .tabs
        .push(crate::app::terminal::TermTab::new(1, app.terminal_size()));
    app.config.terminal_right = Some(true);
    app.relayout();
    paint(&mut app);
    verify_caption_controls(&app);
}

/// 返回左右拆分的窗口：左侧窗格在后台，当前标签为可预览的 `notes.md`，右侧窗格在前台。
#[cfg(windows)]
fn split_with_background_preview(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    std::fs::write(dir.join("notes.md"), "# Notes\n").unwrap();
    let mut app = app_with(&dir.join("short.rs"), false);
    app.window.controls = true;
    app.open_path(&dir.join("notes.md"));
    app.run_action(crate::keymap::Action::SplitRight);
    app.open_path(&dir.join("short.rs"));
    paint(&mut app);
    paint(&mut app);
    (app, dir)
}

#[test]
fn touch_scroll_stays_in_the_panel_where_it_started() {
    let dir = sample_folder("touch-scroll-tree");
    for i in 0..80 {
        std::fs::write(dir.join(format!("file-{i:02}.txt")), "hello").unwrap();
    }
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let tree = app.layout.tree;
    // 在文件树右侧（滚动条以左）落指，竖直滑动 100 逻辑像素的同时越过边界进入编辑区；竖直位移
    // 大于横向位移，按竖直方向滚动。
    let x = tree.right() - 40.0;
    let y = tree.y + tree.h / 2.0;
    assert!(!app.touch_drag_at(x, y));
    let editor_x = app.layout.editor.x + 10.0;
    assert!(editor_x - x < 100.0);
    touch(&mut app, 1, TouchPhase::Started, x, y);
    touch(&mut app, 1, TouchPhase::Moved, editor_x, y - 100.0);
    touch(&mut app, 1, TouchPhase::Ended, x, y - 100.0);
    assert_eq!(app.panels.tree.scroll, 100.0);
    assert!(app.editor.documents.is_empty());
    assert!(app.panels.tree.drag.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn touch_long_press_opens_a_menu_once_and_release_keeps_it_open() {
    let mut app = document();
    let x = app.layout.text.x + 100.0;
    let y = app.layout.text.y + 100.0;
    touch(&mut app, 1, TouchPhase::Started, x, y);
    let due = app.touch_tick(Instant::now()).unwrap();
    assert!(app.popup().is_none());
    assert_eq!(app.touch_tick(due), None);
    assert!(app.popup().is_some());
    touch(&mut app, 1, TouchPhase::Ended, x, y);
    assert!(app.popup().is_some());
    assert_eq!(app.pointer.drag, Drag::None);
}

#[test]
fn cancelled_or_interrupted_touch_never_places_the_caret() {
    let mut app = document();
    let x = app.layout.text.x + 100.0;
    let y = app.layout.text.y + 100.0;
    for cancel in [true, false] {
        touch(&mut app, 1, TouchPhase::Started, x, y);
        if cancel {
            touch(&mut app, 1, TouchPhase::Cancelled, x, y);
        } else {
            app.cancel_touch();
        }
        touch(&mut app, 1, TouchPhase::Ended, x, y);
        assert_eq!(app.editor.active().unwrap().selection.head, 0);
        assert_eq!(app.pointer.drag, Drag::None);
        assert!(!app.touch.active());
    }
}

#[test]
fn touch_closes_a_tab_only_on_tap_not_swipe_or_cancel() {
    let mut app = blank_app(false);
    app.new_file();
    paint(&mut app);
    let close = app.hits.tabs[0].close;
    let x = close.x + close.w / 2.0;
    let y = close.y + close.h / 2.0;
    touch(&mut app, 1, TouchPhase::Started, x, y);
    assert_eq!(app.editor.documents.len(), 1);
    touch(&mut app, 1, TouchPhase::Cancelled, x, y);
    assert_eq!(app.editor.documents.len(), 1);
    touch(&mut app, 2, TouchPhase::Started, x, y);
    touch(&mut app, 2, TouchPhase::Moved, x - 30.0, y);
    touch(&mut app, 2, TouchPhase::Ended, x, y);
    assert_eq!(app.editor.documents.len(), 1);
    touch(&mut app, 3, TouchPhase::Started, x, y);
    touch(&mut app, 3, TouchPhase::Ended, x, y);
    assert!(app.editor.documents.is_empty());
}

#[test]
fn additional_fingers_end_a_scrollbar_drag_without_starting_a_new_action() {
    let mut app = document();
    let editor = app.layout.editor;
    let x = editor.right() - 4.0;
    let y = editor.y + editor.h / 2.0;
    touch(&mut app, 1, TouchPhase::Started, x, y);
    assert!(matches!(app.pointer.drag, Drag::Scrollbar { .. }));
    touch(&mut app, 2, TouchPhase::Started, x - 100.0, y);
    assert_eq!(app.pointer.drag, Drag::None);
    let scroll = app.editor.active().unwrap().scroll_line;
    touch(&mut app, 1, TouchPhase::Ended, x, y);
    touch(&mut app, 2, TouchPhase::Moved, x - 100.0, y - 100.0);
    touch(&mut app, 2, TouchPhase::Ended, x - 100.0, y - 100.0);
    assert_eq!(app.editor.active().unwrap().scroll_line, scroll);
    assert!(app.popup().is_none());
    assert!(!app.touch.active());
}

#[test]
fn touch_drags_exposed_search_scrollbars_while_the_picker_is_open() {
    use crate::layout::{ResultList, Scrollbar};

    let dir = sample_folder("touch-search-scrollbars");
    std::fs::write(dir.join("matches.txt"), "search_scroll_marker\n".repeat(40)).unwrap();
    let mut app = app_with(&dir, false);
    app.search_dialog.frame = Some(Rect::new(20.0, 335.0, 500.0, 420.0));
    app.open_search_dialog_with(Some("search_scroll_marker".to_owned()));
    app.search_dialog.engine.wait();
    app.poll_search_dialog(Instant::now());

    for list in [ResultList::SearchDialog, ResultList::SearchDock] {
        if list == ResultList::SearchDock {
            app.dock_search_results();
            app.terminal.height = 180.0;
        }
        app.open_palette();
        paint(&mut app);
        let geometry = app.search_results_geometry(list).unwrap();
        let thumb = geometry.thumb().unwrap();
        let x = thumb.x + thumb.w / 2.0;
        let y = thumb.y + thumb.h / 2.0;
        assert!(!app.layout.picker.contains(x, y));

        touch(&mut app, 1, TouchPhase::Started, x, y);
        assert!(matches!(
            app.pointer.drag,
            Drag::Scrollbar {
                bar: Scrollbar::Results(dragged),
                ..
            } if dragged == list
        ));
        let end = geometry.list.bottom() - 1.0;
        touch(&mut app, 1, TouchPhase::Moved, x, end);
        touch(&mut app, 1, TouchPhase::Ended, x, end);
        assert_eq!(app.search_dialog.scroll, geometry.max_scroll());
        assert_eq!(app.pointer.drag, Drag::None);
        assert!(app.overlays.picker.open);
        app.close_picker();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn touch_title_bar_starts_on_contact_without_scrolling_or_long_press() {
    let mut app = document();
    app.window.controls = true;
    app.relayout();
    paint(&mut app);
    let x = app.layout.window.w / 2.0;
    let y = ISLAND_MARGIN + TOP_BAR / 2.0;
    assert_eq!(
        app.touch_window_at(x, y),
        Some(crate::app::input::touch::WindowTouch::Move)
    );
    touch(&mut app, 1, TouchPhase::Started, x, y);
    assert!(
        app.pointer.title_click.is_some(),
        "顶栏按下应在落指时记录，而非等到抬手"
    );
    assert!(
        app.touch.active(),
        "抬手前应保留接触点，以忽略由触摸提升的鼠标事件"
    );
    assert_eq!(
        app.touch_tick(Instant::now() + Duration::from_secs(1)),
        None
    );
    touch(&mut app, 1, TouchPhase::Moved, x, y - 100.0);
    touch(&mut app, 1, TouchPhase::Ended, x, y);
    assert!(!app.touch.active());
    assert!(
        app.pointer.title_click.is_some(),
        "抬手不应再记录一次顶栏按下"
    );
    assert_eq!(app.editor.active().unwrap().scroll_line, 0.0);
    assert_eq!(app.pointer.drag, Drag::None);
    // 第二次落指构成双击，并清除前一次按下的记录。
    touch(&mut app, 2, TouchPhase::Started, x, y);
    assert!(app.pointer.title_click.is_none());
}

#[cfg(windows)]
#[test]
fn native_touch_caption_matches_application_targets() {
    use crate::app::input::touch::WindowTouch;
    use windows_sys::Win32::UI::WindowsAndMessaging::{HTCAPTION, HTCLIENT};
    let verify = |app: &App| {
        let native = app.window_hit_test();
        let size = app.layout.window;
        // 原生命中测试的坐标只除以系统 DPI，仍包含应用缩放。
        let zoom = app.zoom();
        for (rect, control) in app.window_control_rects() {
            for part in [0.1, 0.5, 0.9] {
                let (x, y) = (rect.x + rect.w * part, rect.y + rect.h * part);
                assert_eq!(
                    native.hit(x * zoom, y * zoom, size.w * zoom, size.h * zoom, false),
                    HTCLIENT,
                    "窗口按钮被系统拦截：{control:?}, 缩放 {zoom}, ({x}, {y})"
                );
            }
        }
        for y in (0..TOP_BAR_END as usize).step_by(2) {
            for x in (0..size.w as usize).step_by(2) {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                let hit = native.hit(x * zoom, y * zoom, size.w * zoom, size.h * zoom, false);
                let target = app.touch_window_at(x, y);
                assert_eq!(
                    hit == HTCAPTION,
                    target == Some(WindowTouch::Move),
                    "标题栏判定不一致：({x}, {y})"
                );
                assert_eq!(
                    hit == HTCLIENT,
                    target.is_none(),
                    "客户区判定不一致：({x}, {y})"
                );
            }
        }
    };
    let mut app = document();
    app.window.controls = true;
    app.relayout();
    paint(&mut app);
    verify(&app);
    app.panels.sidebar.visible = true;
    app.relayout();
    paint(&mut app);
    verify(&app);
    app.new_file();
    app.new_file();
    paint(&mut app);
    verify(&app);
    app.config.terminal_enabled = Some(true);
    app.terminal.primary.open = true;
    app.terminal
        .tabs
        .push(crate::app::terminal::TermTab::new(1, app.terminal_size()));
    app.config.terminal_right = Some(true);
    app.relayout();
    paint(&mut app);
    verify(&app);
    for zoom in [125, 150, 200, 70, 100] {
        app.set_zoom(zoom);
        paint(&mut app);
        verify(&app);
    }
    app.open_settings();
    verify(&app);

    let (app, dir) = split_with_background_preview("native-caption-split");
    verify(&app);
    let _ = std::fs::remove_dir_all(&dir);
}
