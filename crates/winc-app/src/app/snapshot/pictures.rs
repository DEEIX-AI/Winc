//! 图片预览的缩放、滚动和拖动的测试。
//!
//! 操作方式与 PDF 预览相同：滚动平移，按住主修饰键滚动、捏合或 `⌘+`、`⌘−` 缩放。

use super::*;
use winit::event::TouchPhase;

mod copy;

/// 打开一张 8 × 8 的位图：按原大小显示，远小于预览区域。
fn small_image(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("image.jpg");
    std::fs::write(
        &path,
        include_bytes!("../../../../winc-preview/testdata/red-8x8.jpg"),
    )
    .unwrap();
    let mut app = app_with(&path, false);
    app.wait_for_images();
    paint(&mut app);
    (app, dir)
}

/// 一张 1200 × 800 的 SVG 的源码：适应预览区域时已经缩小，放大后超出预览区域。
const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 800">
<rect width="1200" height="800" fill="#e8f0fc"/>
<rect x="40" y="40" width="500" height="320" fill="#367df2"/>
<circle cx="870" cy="390" r="220" fill="#ec704a"/>
<path d="M80 700L1120 100M80 100L1120 700" stroke="#19334d" stroke-width="12"/>
</svg>"##;

/// 以只看预览的方式打开 [`SVG`]。
fn large_image(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("sample.svg");
    std::fs::write(&path, SVG).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(winc_editor::PreviewMode::Preview);
    app.wait_for_images();
    paint(&mut app);
    (app, dir)
}

/// 返回图片当前的位置和预览区域。
fn placed(app: &App) -> (Rect, Rect) {
    let (picture, area) = app.shown_picture().expect("正在显示图片");
    (app.preview.picture_view.rect(picture, area).unwrap(), area)
}

/// 透明 PNG 的弧形边缘：按屏幕缩放放大时逐渐变透明，没有台阶；与原图大小相同、以及放大到
/// 检查单个像素时保持原样。
#[test]
fn a_png_edge_blends_at_display_scale() {
    let dir = sample_folder("picture-transparent-edge");
    let path = dir.join("edge.png");
    let rgba: Vec<u8> = (0..80 * 80)
        .flat_map(|i| {
            let (x, y) = ((i % 80) as f32 - 39.5, (i / 80) as f32 - 39.5);
            if x * x + y * y < 28.0 * 28.0 {
                [255, 0, 0, 255]
            } else {
                [0, 255, 255, 0]
            }
        })
        .collect();
    std::fs::write(
        &path,
        winc_editor::paste::encode_png(80, 80, &rgba).unwrap(),
    )
    .unwrap();
    let mut app = app_with(&path, false);
    // 圆心所在行的右边缘在原图第 68 列。
    for (scale, zoom_in) in [(1.0, false), (1.25, false), (2.0, false), (2.0, true)] {
        app.frame.renderer = Some(offscreen(&app, SIZE, scale));
        app.wait_for_images();
        if zoom_in {
            let (rect, _) = placed(&app);
            app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            for _ in 0..5 {
                zoom(&mut app, true);
            }
        }
        let (rect, _) = placed(&app);
        let frame = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let x = (rect.x * scale).round() as usize;
        let factor = rect.w * scale / 80.0;
        let y = (rect.y * scale).round() as usize + (40.0 * factor) as usize;
        let edge = x + (68.0 * factor) as usize;
        let red = |x: usize| (frame.pixels[y * frame.width as usize + x] >> 16) & 255;
        let (solid, last, first, clear) = (red(edge - 2), red(edge - 1), red(edge), red(edge + 1));
        if scale == 1.0 || zoom_in {
            if zoom_in {
                assert_eq!(rect.w, 4.0 * 80.0);
            }
            assert_eq!((last, first), (solid, clear));
        } else {
            assert!(
                solid > last && last > first && first > clear,
                "{scale}: {solid}, {last}, {first}, {clear}"
            );
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 以一次新的触控板手势滚动 (`dx`, `dy`) 逻辑像素并重绘。
fn scroll(app: &mut App, dx: f32, dy: f32) {
    let delta = PhysicalPosition::new(f64::from(dx * SCALE), f64::from(dy * SCALE));
    app.on_wheel_event(MouseScrollDelta::PixelDelta(delta), TouchPhase::Started);
    paint(app);
}

/// 按住主修饰键把滚轮滚动一格：放大（`up`）或缩小一档，之后等待 SVG 按新的大小绘制完成。
fn zoom(app: &mut App, up: bool) {
    app.pointer.modifiers = command_modifiers();
    let y = if up { 1.0 } else { -1.0 };
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, y), TouchPhase::Moved);
    app.pointer.modifiers = Default::default();
    app.wait_for_images();
    paint(app);
}

#[test]
fn the_view_resets_for_another_document_and_survives_a_reload() {
    let (mut app, dir) = large_image("picture-documents");
    let (fit, area) = placed(&app);
    let center = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    app.on_mouse_move(center.0, center.1);
    for _ in 0..3 {
        zoom(&mut app, true);
    }
    scroll(&mut app, 0.0, -80.0);
    let (rect, _) = placed(&app);

    // 同一文档的图片重新加载：缩放与滚动位置保留。
    let reloaded = (app.editor.active().unwrap().picture().unwrap())
        .as_ref()
        .clone();
    app.editor.active_mut().unwrap().picture = Some(winc_editor::PictureState::Ready(
        std::sync::Arc::new(reloaded),
    ));
    app.wait_for_images();
    assert_eq!(placed(&app).0, rect);

    // 换到其他标签时结束拖动；回到图片时还原为适应预览区域。
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(app.pointer.drag, Drag::Picture { .. }));
    app.new_file();
    app.advance_images();
    assert_eq!(app.pointer.drag, Drag::None);
    assert!(app.shown_picture().is_none());
    // 没有显示图片时 `⌘+` 调整字号。
    assert!(!app.zoom_picture(Some(true), None));
    app.on_mouse_up(MouseButton::Left);
    app.activate_tab(0);
    app.wait_for_images();
    assert_eq!(placed(&app).0, fit);
    std::fs::remove_dir_all(dir).unwrap();
}
