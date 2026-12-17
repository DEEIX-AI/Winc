//! 图片差异的公共部分：读取图片的大小上限、解码为差异的一侧，以及构造并排预览视图。

use std::sync::Arc;

use winc_editor::diff_view::{DiffSide, DiffView, ImageDiff, ImageSide};
use winc_i18n::t;

/// 图片差异读取图片的大小上限（字节，64 MiB）：比文本差异的上限大，常见截图和照片都能读取。
pub(in crate::app) const IMAGE_LIMIT: u64 = 64 << 20;

/// 图片原始字节的指纹（FNV-1a），用于判断两次读取的内容是否相同。
fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// 解码图片字节为差异的一侧；解码失败时保留原因，另一侧仍可正常显示。
pub(in crate::app) fn decoded_side(bytes: &[u8]) -> ImageSide {
    let fingerprint = Some(fingerprint(bytes));
    match winc_preview::image::load_bytes(bytes) {
        Ok(picture) => ImageSide {
            picture: Some(Arc::new(picture)),
            error: None,
            fingerprint,
        },
        Err(error) => ImageSide {
            picture: None,
            error: Some(error),
            fingerprint,
        },
    }
}

/// 由图片字节构造一侧：`None` 表示该版本中没有这个文件，超过上限时返回说明原因的文字。
pub(in crate::app) fn side_from_bytes(
    bytes: Option<&[u8]>,
    name: &str,
) -> Result<ImageSide, String> {
    match bytes {
        None => Ok(ImageSide {
            picture: None,
            error: None,
            fingerprint: None,
        }),
        Some(bytes) if bytes.len() as u64 > IMAGE_LIMIT => {
            Err(t!("git-diff-too-large", name = name))
        }
        Some(bytes) => Ok(decoded_side(bytes)),
    }
}

/// 用两侧的图片内容与说明构造图片差异视图。
pub(in crate::app) fn diff_view(
    old: DiffSide,
    new: DiffSide,
    old_side: ImageSide,
    new_side: ImageSide,
    same: bool,
    indent_heuristic: bool,
) -> DiffView {
    let mut view = DiffView::new_with(old, new, indent_heuristic);
    view.image = Some(ImageDiff::new(old_side, new_side, same));
    view
}
