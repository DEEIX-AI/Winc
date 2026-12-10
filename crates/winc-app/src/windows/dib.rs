//! 剪贴板中的位图（从 `BITMAPINFOHEADER` 起的 DIB）转成 RGBA 像素。
//!
//! 系统剪贴板给出的是位图头加紧随其后的像素：`CF_DIBV5` 的头是 `BITMAPV5HEADER`，`CF_DIB` 的头是
//! `BITMAPINFOHEADER`，后者在 `BI_BITFIELDS` 时把三个颜色掩码放在头后面。两者都在这里按像素格式
//! 解码，不经过 arboard 和 image crate。

/// `BITMAPINFOHEADER` 的长度，也是位图头的最小长度。
const INFO_HEADER: usize = 40;
/// `BITMAPV4HEADER`、`BITMAPV5HEADER` 中颜色掩码相对头开始的位置。
const MASKS_AT: usize = 40;
/// `BI_RGB`、`BI_BITFIELDS`。
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;

/// 三个颜色通道和 alpha 通道在像素中的位掩码；没有 alpha 通道时为 0。
struct Masks {
    red: u32,
    green: u32,
    blue: u32,
    alpha: u32,
}

/// `BI_RGB` 的通道顺序：32 位是 BGRX，24 位是 BGR。
const BGR_MASKS: Masks = Masks {
    red: 0x00FF_0000,
    green: 0x0000_FF00,
    blue: 0x0000_00FF,
    alpha: 0,
};

/// 把 `dib` 中的位图转成宽、高和自上而下逐行的 RGBA 字节；格式不认识时返回 `None`。
///
/// 支持 24 位和 32 位的 `BI_RGB` 与 `BI_BITFIELDS`，包括自上而下（高度为负）的位图。`BI_RGB`
/// 的 32 位位图按不透明处理：这种头里的高字节按文档是未使用的，很多程序把它留成 0，照 alpha
/// 解释会得到整张透明的图。
pub(crate) fn to_rgba(dib: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let header = word(dib, 0)? as usize;
    let width = signed(dib, 4)?;
    let height = signed(dib, 8)?;
    let bit_count = half(dib, 14)?;
    let compression = word(dib, 16)?;
    if header < INFO_HEADER || header > dib.len() || width <= 0 || height == 0 {
        return None;
    }
    if !matches!(compression, BI_RGB | BI_BITFIELDS) || !matches!(bit_count, 24 | 32) {
        return None;
    }

    let width = width as usize;
    let (height, top_down) = match height {
        height if height < 0 => (height.unsigned_abs() as usize, true),
        height => (height as usize, false),
    };
    let (masks, start) = match compression == BI_BITFIELDS {
        // V4、V5 头里自带掩码；40 字节的头里没有，它们紧接在头后面。
        true if header >= MASKS_AT + 12 => (masks_at(dib, MASKS_AT, true)?, header),
        true => (masks_at(dib, header, false)?, header + 12),
        // `BI_RGB` 不按掩码解释：V4、V5 头里那四个字段此时可以是 0，也可能是别的值，照掩码取色
        // 会得到整张黑图。
        false => (BGR_MASKS, header),
    };
    let masks = match masks.red | masks.green | masks.blue {
        0 => BGR_MASKS,
        _ => masks,
    };

    let size = (bit_count / 8) as usize;
    let stride = width.checked_mul(bit_count as usize)?.div_ceil(32) * 4;
    let pixels = height.checked_mul(stride)?;
    if dib.len() < start.checked_add(pixels)? {
        return None;
    }

    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        // 自下而上的位图从最后一行的位置开始取，输出永远自上而下。
        let row = if top_down { y } else { height - 1 - y };
        let row = start + row * stride;
        for x in 0..width {
            let at = row + x * size;
            let rgba = match size {
                4 => {
                    let pixel = word(dib, at)?;
                    [
                        channel(pixel, masks.red),
                        channel(pixel, masks.green),
                        channel(pixel, masks.blue),
                        match masks.alpha {
                            0 => u8::MAX,
                            alpha => channel(pixel, alpha),
                        },
                    ]
                }
                _ => [*dib.get(at + 2)?, *dib.get(at + 1)?, *dib.get(at)?, u8::MAX],
            };
            out.extend_from_slice(&rgba);
        }
    }
    Some((width, height, out))
}

/// 读 `offset` 处的 4 个字节；不足 4 个字节时返回 `None`。
fn word(dib: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        dib.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// 读 `offset` 处的 2 个字节；不足时返回 `None`。
fn half(dib: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        dib.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

/// 读 `offset` 处的有符号 4 个字节；不足时返回 `None`。
fn signed(dib: &[u8], offset: usize) -> Option<i32> {
    Some(i32::from_le_bytes(
        dib.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// 读 `offset` 处的颜色掩码；`with_alpha` 为假时不读 alpha 通道，`BI_BITFIELDS` 只有三个。
fn masks_at(dib: &[u8], offset: usize, with_alpha: bool) -> Option<Masks> {
    Some(Masks {
        red: word(dib, offset)?,
        green: word(dib, offset + 4)?,
        blue: word(dib, offset + 8)?,
        alpha: match with_alpha {
            true => word(dib, offset + 12).unwrap_or(0),
            false => 0,
        },
    })
}

/// 取 `pixel` 中掩码 `mask` 选出的通道值，按 8 位放大；没有该通道时为 0。
fn channel(pixel: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    let value = (pixel & mask) >> shift;
    // 掩码不足 8 位时（例如 5 位、6 位的通道）按比例放大，四舍五入；用 u64 免得乘 255 溢出。
    ((u64::from(value) * 255 + u64::from(max) / 2) / u64::from(max)) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 生成 DIB：`header` 为头的长度，`tables` 为头后面的数据（`BI_BITFIELDS` 的掩码），最后是像素。
    fn dib(
        header: usize,
        width: i32,
        height: i32,
        bit_count: u16,
        compression: u32,
        tables: &[u8],
        pixels: &[u8],
    ) -> Vec<u8> {
        let mut out = vec![0u8; header];
        out[0..4].copy_from_slice(&(header as u32).to_le_bytes());
        out[4..8].copy_from_slice(&width.to_le_bytes());
        out[8..12].copy_from_slice(&height.to_le_bytes());
        out[12..14].copy_from_slice(&1u16.to_le_bytes());
        out[14..16].copy_from_slice(&bit_count.to_le_bytes());
        out[16..20].copy_from_slice(&compression.to_le_bytes());
        out.extend_from_slice(tables);
        out.extend_from_slice(pixels);
        out
    }

    /// 三个颜色掩码，写在 40 字节的头后面：`0x00RRGGBB` 的顺序。
    const MASKS_RGB: [u8; 12] = [
        0x00, 0x00, 0xFF, 0x00, // red
        0x00, 0xFF, 0x00, 0x00, // green
        0xFF, 0x00, 0x00, 0x00, // blue
    ];

    #[test]
    fn converts_a_top_down_32_bit_bitmap() {
        // 高度为负：自上而下，第一行就是最上面一行。
        let dib = dib(
            40,
            2,
            -1,
            32,
            BI_RGB,
            &[],
            &[0x10, 0x00, 0x00, 0xFF, 0x20, 0x00, 0x00, 0xFF],
        );
        let (width, height, rgba) = to_rgba(&dib).unwrap();
        assert_eq!((width, height), (2, 1));
        assert_eq!(rgba, [0, 0, 0x10, 0xFF, 0, 0, 0x20, 0xFF]);
    }

    #[test]
    fn ignores_the_colour_masks_of_a_v5_header_in_bi_rgb() {
        // 截图工具写出的形状：V5 头、32 位 BI_RGB、RGB 掩码全 0、alpha 掩码有值、自下而上。
        // 照掩码取色会得到全黑，按 BGR 取色才对；alpha 按文档不使用，结果不透明。
        let mut dib = dib(
            124,
            1,
            2,
            32,
            BI_RGB,
            &[],
            // 自下而上：缓冲里的第一行是最下面一行。
            &[0x10, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00],
        );
        dib[52..56].copy_from_slice(&0xFF00_0000u32.to_le_bytes());
        let (width, height, rgba) = to_rgba(&dib).unwrap();
        assert_eq!((width, height), (1, 2));
        assert_eq!(rgba, [0, 0, 0x20, 0xFF, 0, 0, 0x10, 0xFF]);
    }

    #[test]
    fn converts_32_bit_bitfields_with_the_masks_after_the_header() {
        // 40 字节的头里没有掩码，它们在头后面，像素从再往后 12 字节开始。
        let dib = dib(
            40,
            1,
            1,
            32,
            BI_BITFIELDS,
            &MASKS_RGB,
            &[0x33, 0x22, 0x11, 0x00],
        );
        let (_, _, rgba) = to_rgba(&dib).unwrap();
        assert_eq!(rgba, [0x11, 0x22, 0x33, 0xFF]);
    }

    #[test]
    fn converts_24_bit_bitmaps_and_skips_the_row_padding() {
        // 宽 3 像素、每像素 3 字节：一行 9 字节，补齐到 12 字节。
        let dib = dib(
            40,
            3,
            1,
            24,
            BI_RGB,
            &[],
            &[
                10, 20, 30, 40, 50, 60, 70, 80, 90, // 第一行
                0xAA, 0xBB, 0xCC, // 行尾的填充
            ],
        );
        let (width, height, rgba) = to_rgba(&dib).unwrap();
        assert_eq!((width, height), (3, 1));
        assert_eq!(rgba, [30, 20, 10, 0xFF, 60, 50, 40, 0xFF, 90, 80, 70, 0xFF]);
    }

    #[test]
    fn rejects_formats_and_buffers_it_does_not_decode() {
        // BI_JPEG。
        assert!(to_rgba(&dib(40, 1, 1, 24, 4, &[], &[0; 4])).is_none());
        // 16 位。
        assert!(to_rgba(&dib(40, 1, 1, 16, BI_RGB, &[], &[0; 4])).is_none());
        // 头比数据还长。
        assert!(to_rgba(&[40, 0, 0, 0]).is_none());
        // 像素不够一个整行。
        assert!(to_rgba(&dib(40, 2, 1, 32, BI_RGB, &[], &[0; 4])).is_none());
    }
}
