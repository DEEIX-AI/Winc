//! 各平台安装包的 PNG、ICO 图标，均从应用内同一份 SVG 渲染。

use std::path::Path;

use crate::file_icons::{encode_ico, encode_png};
use crate::root;

/// 在 `out` 中生成 Linux 的 `winc.png`（256 像素）和 Windows 的 `winc.ico`（四种尺寸）。
///
/// 两个平台的可执行文件分别嵌入对应的图标。修改图标后运行
/// `cargo xtask icons crates/winc-app/assets`，将生成的文件一并提交。
///
/// # Errors
///
/// 读取、解析 SVG 或写入图标失败时返回原因。
pub fn write(out: &Path) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let text =
        std::fs::read_to_string(root().join("crates/winc-app/assets/icon.svg")).map_err(io)?;
    std::fs::create_dir_all(out).map_err(io)?;

    let linux = winc_preview::svg::load(&text, None, None)?;
    let png = encode_png(256, 256, &linux.render(256, 256).rgba)?;
    std::fs::write(out.join("winc.png"), png).map_err(io)?;

    let windows = winc_preview::svg::load(&windows_svg(&text), None, None)?;
    let mut images = Vec::new();
    for size in [16u32, 32, 48, 256] {
        let pixels = windows.render(size, size);
        images.push((size, encode_png(size, size, &pixels.rgba)?));
    }
    std::fs::write(out.join("winc.ico"), encode_ico(&images)).map_err(io)
}

/// Windows 任务栏只显示丝带。将原图放入 `defs`，复用轮廓和折面，省去底板。
/// 以丝带中心 (502, 564) 为中心取 704 像素的正方形，左右各留约 27 像素。
/// 正面沿用原图右侧折面的蓝色，深浅两个折面让丝带在浅色和深色背景上都清晰可见。
fn windows_svg(icon: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="150 212 704 704">
  <defs>
    {icon}
    <linearGradient id="front" href="#rightFold" gradientUnits="objectBoundingBox"
                    x1="0" y1="0" x2="0" y2="1"/>
    <linearGradient id="middle" x1="0" y1="0.25" x2="1" y2="0.75">
      <stop offset="0" stop-color="#2140a6"/>
      <stop offset="1" stop-color="#3467df"/>
    </linearGradient>
    <linearGradient id="right" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#91d9ff"/>
      <stop offset="1" stop-color="#2691f4"/>
    </linearGradient>
  </defs>
  <use href="#wShape" fill="url(#front)"/>
  <g clip-path="url(#wClip)">
    <use href="#middleFace" fill="url(#middle)"/>
    <use href="#rightFace" fill="url(#right)"/>
  </g>
</svg>"##
    )
}
