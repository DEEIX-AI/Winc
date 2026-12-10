//! `placement` 的测试：显示器变化以后窗口的大小和位置，以及新窗口的层叠位置。

use super::*;

const MAIN: Screen = Screen {
    x: 0.0,
    y: 0.0,
    width: 3840.0,
    height: 2160.0,
    scale: 2.0,
    work: None,
};
const LEFT: Screen = Screen {
    x: -1920.0,
    y: 0.0,
    width: 1920.0,
    height: 1080.0,
    scale: 1.0,
    work: None,
};

fn frame(position: Option<(f64, f64)>, width: f64, height: f64, scale: f64) -> WindowFrame {
    WindowFrame {
        position,
        width,
        height,
        scale,
        maximized: false,
    }
}

/// 回归 #95：从已最小化的窗口打开新窗口时，Windows 报告的位置为 (-32000, -32000)，错开后的位置
/// 不在任何显示器上，校验时不予采用，由系统决定。
#[test]
fn a_window_cascaded_from_a_minimized_one_is_not_placed_off_screen() {
    let at = cascaded((-32000.0, -32000.0), 2.0);
    assert_eq!(at, (-31944.0, -31944.0));
    let placed = place(&frame(Some(at), 1280.0, 820.0, 2.0), &[MAIN, LEFT]);
    assert_eq!(placed.position, None);
    assert_eq!((placed.width, placed.height), (1280.0, 820.0));
}

#[test]
fn a_window_covering_the_usable_area_is_neither_restored_nor_recorded() {
    // 2560 × 1440、缩放 1.5 的显示器，底部的任务栏占 72 物理像素。
    let screen = Screen {
        x: 0.0,
        y: 0.0,
        width: 2560.0,
        height: 1440.0,
        scale: 1.5,
        work: Some((2560.0, 1368.0)),
    };
    // 最大化窗口的矩形：四周各超出可用区域一圈边框。
    let placed = place(&frame(Some((-10.0, 0.0)), 1721.0, 927.0, 1.5), &[screen]);
    assert_eq!(
        (placed.width, placed.height, placed.position),
        (DEFAULT_WIDTH, DEFAULT_HEIGHT, None)
    );
    // 只在一个方向上占满可用区域（贴靠在半边的窗口）、或略小于可用区域的窗口仍然恢复。
    let half = place(&frame(Some((0.0, 0.0)), 853.0, 912.0, 1.5), &[screen]);
    assert_eq!((half.width, half.height), (853.0, 912.0));
    assert_eq!(half.position, Some((0.0, 0.0)));
    let large = place(&frame(Some((30.0, 30.0)), 1600.0, 900.0, 1.5), &[screen]);
    assert_eq!((large.width, large.height), (1600.0, 900.0));
    // 可用区域未知的系统不作此判断，只把大小限制在显示器以内。
    let unknown = Screen {
        work: None,
        ..screen
    };
    let placed = place(&frame(Some((-10.0, 0.0)), 1721.0, 927.0, 1.5), &[unknown]);
    assert_eq!((placed.width, placed.height), (2560.0 / 1.5, 927.0));
    // 记录窗口大小时使用同一判断，单位为物理像素。
    assert!(covers((2581.0, 1390.0), screen.work));
    assert!(!covers((1280.0, 1368.0), screen.work));
    assert!(!covers((2581.0, 1390.0), None));
}

/// 回归 #978：1920 × 1080、150% 的显示器上，默认大小原先盖满可用区域，窗口的大小、位置和最大化
/// 状态都没有记下。
#[test]
fn the_default_size_leaves_room_on_a_scaled_screen() {
    // 底部的任务栏占 60 物理像素；主显示器在右，左边另有一台。
    let laptop = Screen {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
        scale: 1.5,
        work: Some((1920.0, 1020.0)),
    };
    let placed = place_default(&[LEFT, laptop]);
    assert!(!covers(
        (placed.width * 1.5, placed.height * 1.5),
        laptop.work
    ));
    // 记录的大小盖满可用区域时同样换成这个大小。
    let maximized = place(
        &frame(Some((-11.0, -11.0)), 1294.0, 694.0, 1.5),
        &[LEFT, laptop],
    );
    assert_eq!(maximized, placed);
}

#[test]
fn a_scale_change_on_a_restoring_window_keeps_its_normal_size() {
    // 最小化的无边框窗口在还原时处理缩放比例的变化，换算之前的内容区为最小化窗口的 160×28。
    let normal = frame(Some((100.0, 80.0)), 1200.0, 800.0, 1.5);
    let minimized = PhysicalSize::new(160, 28);
    assert_eq!(
        rescaled_size(minimized, false, 1.0, Some(&normal)),
        Some(PhysicalSize::new(1200, 800))
    );
    assert_eq!(
        rescaled_size(minimized, false, 1.5, Some(&normal)),
        Some(PhysicalSize::new(1800, 1200))
    );
    // 系统仍报告最小化时同样改用记录的大小。
    assert_eq!(
        rescaled_size(PhysicalSize::new(1800, 1200), true, 1.0, Some(&normal)),
        Some(PhysicalSize::new(1200, 800))
    );
    // 正常显示的窗口沿用 winit 换算的大小，包括最小尺寸的窗口。
    assert_eq!(
        rescaled_size(PhysicalSize::new(1800, 1200), false, 1.0, Some(&normal)),
        None
    );
    assert_eq!(
        rescaled_size(PhysicalSize::new(960, 630), false, 1.0, Some(&normal)),
        None
    );
}

#[test]
fn a_restored_window_below_the_minimum_size_returns_to_its_normal_size() {
    let normal = frame(Some((100.0, 80.0)), 1200.0, 800.0, 1.0);
    // 在 150% 下最小化、在 100% 下还原后的大小为 160×28 × 100% ÷ 150%。
    assert_eq!(
        restored_size(PhysicalSize::new(107, 19), 1.0, Some(&normal)),
        Some(PhysicalSize::new(1200, 800))
    );
    // 只剩顶栏高度的窗口同样恢复，单位为新缩放比例下的物理像素。
    assert_eq!(
        restored_size(PhysicalSize::new(1800, 42), 1.5, Some(&normal)),
        Some(PhysicalSize::new(1800, 1200))
    );
    // 最小尺寸本身，以及换算时舍入造成的 1 物理像素差值，不视为小于最小尺寸。
    assert_eq!(
        restored_size(PhysicalSize::new(960, 630), 1.5, Some(&normal)),
        None
    );
    assert_eq!(
        restored_size(PhysicalSize::new(1119, 734), 1.75, Some(&normal)),
        None
    );
    assert_eq!(
        restored_size(PhysicalSize::new(1200, 800), 1.0, Some(&normal)),
        None
    );
}

#[cfg(windows)]
#[test]
#[ignore = "creates a temporary window; requires an interactive Windows desktop"]
fn maximizing_immediately_after_a_move_keeps_the_new_normal_frame() {
    use std::sync::Arc;

    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::EventLoop;
    use winit::platform::windows::EventLoopBuilderExtWindows;
    use winit::window::{Window, WindowId};

    struct TestApp(bool);
    impl ApplicationHandler for TestApp {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            let window = Arc::new(
                event_loop
                    .create_window(
                        Window::default_attributes()
                            .with_decorations(false)
                            .with_visible(false)
                            .with_inner_size(winit::dpi::LogicalSize::new(720.0, 480.0)),
                    )
                    .unwrap(),
            );
            let mut app = App::for_test(Default::default(), Default::default());
            app.window.handle = Some(Arc::clone(&window));
            assert!(crate::windows::show_cloaked(&window, false));
            app.note_window_frame();
            let before = app.window.frame.unwrap();
            let (x, y) = before.position.unwrap();
            window.set_outer_position(PhysicalPosition::new(x + 40.0, y + 30.0));
            let pos = window.outer_position().unwrap();
            let moved = (f64::from(pos.x), f64::from(pos.y));
            assert_ne!(moved, (x, y));

            app.window_frame_changed();
            window.set_maximized(true);
            let saved = app.window_frame_now().unwrap();
            assert!(saved.maximized);
            assert_eq!(saved.position, Some(moved));

            self.0 = true;
            event_loop.exit();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    let event_loop = EventLoop::builder().with_any_thread(true).build().unwrap();
    let mut app = TestApp(false);
    event_loop.run_app(&mut app).unwrap();
    assert!(app.0);
}
