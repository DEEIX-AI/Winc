//! 图标字体：读入字体文件，WOFF 还原成 TrueType / OpenType。
//!
//! VS Code 自带的 Seti 等主题用字体中的字符做图标，字体多是 WOFF：每张表单独用 zlib 压缩，
//! 解压后按 sfnt 的格式重新排好即可交给 swash。WOFF2（Brotli 压缩、表经过变换）不支持。

use std::path::Path;

use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;

/// 字体文件的大小上限（字节）。图标字体通常几十 KB。
const FILE_LIMIT: u64 = 8 << 20;

/// 还原后字体的大小上限（字节）。
const SFNT_LIMIT: usize = 32 << 20;

/// WOFF 文件开头的签名 `wOFF`。
const WOFF: u32 = 0x774F_4646;

/// WOFF 文件头的长度（字节）。
const WOFF_HEADER: usize = 44;

/// WOFF 表目录中每项的长度（字节）。
const WOFF_ENTRY: usize = 20;

/// 读入字体文件 `path`，WOFF 还原成 sfnt；读不出、格式不对时返回 `None`。
#[allow(clippy::disallowed_methods, reason = "图标主题安装在本机配置目录")]
pub(super) fn load(path: &Path) -> Option<Vec<u8>> {
    if std::fs::metadata(path).ok()?.len() > FILE_LIMIT {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if u32_at(&bytes, 0)? == WOFF {
        woff_to_sfnt(&bytes)
    } else {
        Some(bytes)
    }
}

/// 把 WOFF（1.0）还原成 sfnt：文件头、按标签排好的表记录、各表的数据（按 4 字节对齐）。
pub(super) fn woff_to_sfnt(woff: &[u8]) -> Option<Vec<u8>> {
    let flavor = u32_at(woff, 4)?;
    let count = usize::from(u16_at(woff, 12)?);
    if count == 0 || WOFF_HEADER + count * WOFF_ENTRY > woff.len() {
        return None;
    }
    let mut tables = Vec::with_capacity(count);
    for i in 0..count {
        let at = WOFF_HEADER + i * WOFF_ENTRY;
        let tag = u32_at(woff, at)?;
        let offset = u32_at(woff, at + 4)? as usize;
        let compressed = u32_at(woff, at + 8)? as usize;
        let length = u32_at(woff, at + 12)? as usize;
        let checksum = u32_at(woff, at + 16)?;
        let data = woff.get(offset..offset.checked_add(compressed)?)?;
        let data = match compressed.cmp(&length) {
            std::cmp::Ordering::Equal => data.to_vec(),
            std::cmp::Ordering::Less => decompress_to_vec_zlib_with_limit(data, length).ok()?,
            std::cmp::Ordering::Greater => return None,
        };
        if data.len() != length {
            return None;
        }
        tables.push((tag, checksum, data));
    }
    tables.sort_by_key(|&(tag, ..)| tag);

    // sfnt 文件头：版本、表数，以及按表数算出的二分查找参数。
    let power = 1usize << (usize::BITS - 1 - count.leading_zeros());
    let search_range = power * 16;
    let header = 12 + count * 16;
    let mut out = Vec::with_capacity(header + tables.iter().map(|t| t.2.len() + 3).sum::<usize>());
    out.extend(flavor.to_be_bytes());
    out.extend((count as u16).to_be_bytes());
    out.extend((search_range as u16).to_be_bytes());
    out.extend((power.trailing_zeros() as u16).to_be_bytes());
    out.extend(((count * 16 - search_range) as u16).to_be_bytes());
    let mut offset = header;
    for (tag, checksum, data) in &tables {
        out.extend(tag.to_be_bytes());
        out.extend(checksum.to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
        out.extend((data.len() as u32).to_be_bytes());
        offset += data.len().next_multiple_of(4);
    }
    if offset > SFNT_LIMIT {
        return None;
    }
    for (_, _, data) in &tables {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(out)
}

/// `bytes` 中 `at` 处的大端 `u16`。
fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

/// `bytes` 中 `at` 处的大端 `u32`。
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}
