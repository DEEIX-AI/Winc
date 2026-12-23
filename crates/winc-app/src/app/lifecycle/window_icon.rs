//! Linux 上窗口自身的图标：X11 的停靠栏找不到桌面项 `winc.desktop` 时显示该图标。
//!
//! 窗口和 Linux 安装包使用同一张 256 像素的 PNG。

use std::sync::OnceLock;

/// 返回窗口图标；图标文件损坏时返回 `None`，窗口不设图标。
///
/// 首次调用时解码，之后各窗口复用解码结果。
pub(super) fn window_icon() -> Option<winit::window::Icon> {
    static ICON: OnceLock<Option<winit::window::Icon>> = OnceLock::new();
    ICON.get_or_init(|| {
        let (pixels, width, height) = decode(include_bytes!("../../../assets/winc.png"))?;
        winit::window::Icon::from_rgba(pixels, width, height).ok()
    })
    .clone()
}

/// 把 PNG 解码为 8 位 RGBA 像素，返回（像素，宽，高）；其他颜色格式返回 `None`。
fn decode(png: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    let rgba = (frame.color_type, frame.bit_depth) == (png::ColorType::Rgba, png::BitDepth::Eight);
    pixels.truncate(frame.buffer_size());
    rgba.then_some((pixels, frame.width, frame.height))
}
