//! Windows 字体名解析：按字族的常规体（Regular）匹配，避免渲染层按文件名字典序先命中
//! `*-Bold.ttf`、`*-Black.ttf` 等粗体文件。
//!
//! `cpui-render` 在无 fontconfig 的平台上先用文件名做前缀匹配，对按字重拆分且文件名为
//! `Family-Bold.ttf` / `Family-Regular.ttf` 的字体，字典序中 `Bold`、`Black` 排在
//! `Regular` 之前，导致填字体名时常规文字直接以粗体加载。本模块只对命中前缀的候选文件
//! 读取 SFNT 表目录、`OS/2` 与 `name` 表，挑选最接近 Regular 的直立字形文件。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Windows 字体目录下按路径排序的文件索引：（规范化文件名，完整路径）。
static FONT_FILES: LazyLock<Vec<(String, PathBuf)>> = LazyLock::new(|| scan_dirs(&font_dirs()));

/// 按字体名查找 Windows 上该字体的常规体文件路径。
///
/// 仅在存在规范化文件名以 `name` 开头的单字体文件（`.ttf` / `.otf`）时介入：优先选择
/// 字族名与 `name` 一致的候选，再按与常规直立字重（Regular）的距离取最优者。未命中或
/// 仅存在 `.ttc` / `.otc` 集合时返回 `None`，交由渲染层继续按字体名处理。
pub fn resolve_regular_font(name: &str) -> Option<PathBuf> {
    resolve_in_files(&FONT_FILES, name)
}

/// 在已扫描的文件列表 `files` 中查找 `name` 对应的常规体文件路径。
fn resolve_in_files(files: &[(String, PathBuf)], name: &str) -> Option<PathBuf> {
    let target = normalize(name);
    if target.is_empty() {
        return None;
    }

    let mut best: Option<(CandidateRank, &PathBuf)> = None;
    for (stem, path) in files {
        if !stem.starts_with(&target) {
            continue;
        }
        let Some(meta) = read_face_meta(path) else {
            continue;
        };
        let rank = CandidateRank {
            family_mismatch: !meta.matches_family(&target),
            distance: meta.distance_from_regular(),
        };
        let better = best
            .as_ref()
            .is_none_or(|(best_rank, best_path)| (rank, path) < (*best_rank, *best_path));
        if better {
            best = Some((rank, path));
        }
    }
    best.map(|(_, path)| path.clone())
}

/// 候选字体文件的排序键：字族精确匹配优先，其次距离 Regular 更近。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct CandidateRank {
    family_mismatch: bool,
    distance: u32,
}

/// 从单个 SFNT 字体文件中提取的元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
struct FaceMeta {
    /// 排版字族名（name ID 16），缺失时为 `None`。
    typographic_family: Option<String>,
    /// 基础字族名（name ID 1）。
    family: Option<String>,
    /// 排版子族名（name ID 17），缺失时为 `None`。
    typographic_subfamily: Option<String>,
    /// 基础子族名（name ID 2）。
    subfamily: Option<String>,
    /// `OS/2` 表的 `usWeightClass`，缺失时默认为 400。
    weight: u16,
    /// `OS/2` 表的 `fsSelection` 是否标记了斜体（ITALIC 或 OBLIQUE）。
    italic: bool,
}

impl FaceMeta {
    /// 返回字族名规范化后是否与 `target` 一致。
    fn matches_family(&self, target: &str) -> bool {
        let primary = self
            .typographic_family
            .as_deref()
            .or(self.family.as_deref());
        primary.is_some_and(|name| normalize(name) == target)
            || self
                .family
                .as_deref()
                .is_some_and(|name| normalize(name) == target)
    }

    /// 返回与常规直立字重（Regular）的距离；斜体在字重差之外额外惩罚 1000。
    ///
    /// 部分字体的 `Regular` 变体 `OS/2` 字重并非 400（如 MiSans-Regular 为 330、
    /// MiSans-Medium 为 380），子族名为 `Regular` 的直立字形直接视为距离 0，避免选成 Medium。
    fn distance_from_regular(&self) -> u32 {
        let subfamily = self
            .typographic_subfamily
            .as_deref()
            .or(self.subfamily.as_deref());
        if !self.italic && subfamily.is_some_and(|name| name.trim().eq_ignore_ascii_case("regular"))
        {
            return 0;
        }
        let diff = u32::from(self.weight.abs_diff(400));
        if self.italic { diff + 1000 } else { diff }
    }
}

/// 返回 Windows 系统字体目录和当前用户字体目录。
fn font_dirs() -> Vec<PathBuf> {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut dirs = vec![root.join("Fonts")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join(r"Microsoft\Windows\Fonts"));
    }
    dirs
}

/// 扫描 `dirs` 中所有单字体文件（`.ttf` / `.otf`），按路径排序返回。
fn scan_dirs(dirs: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for dir in dirs {
        walk(dir, &mut out, 0);
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// 递归收集 `dir` 下最多 4 层深度的单字体文件路径。
///
/// `.ttc` / `.otc` 集合文件无法通过 `FontSpec::Path` 指定子字体索引，此处跳过，交由渲染层
/// 按字族名处理。
#[allow(clippy::disallowed_methods, reason = "只访问本机：Windows 字体目录")]
fn walk(dir: &Path, out: &mut Vec<(String, PathBuf)>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out, depth + 1);
            continue;
        }
        let is_single_font = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"));
        if !is_single_font {
            continue;
        }
        let Some(stem) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(normalize)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        out.push((stem, path));
    }
}

/// 仅读取字体文件的 SFNT 表目录、`OS/2` 与 `name` 表，提取元数据。
///
/// 文件不可读、不是单字体 SFNT、或缺少 `swash` 可绘制的字形表时返回 `None`。
#[allow(clippy::disallowed_methods, reason = "只访问本机：Windows 字体文件")]
fn read_face_meta(path: &Path) -> Option<FaceMeta> {
    let mut file = File::open(path).ok()?;
    parse_face_meta(&mut file)
}

/// 从可读可定位的 SFNT 流中解析元数据。
fn parse_face_meta<R: Read + Seek>(reader: &mut R) -> Option<FaceMeta> {
    let mut header = [0u8; 12];
    reader.read_exact(&mut header).ok()?;
    // 只处理单字体 SFNT（TrueType 0x00010000 / 'true'，或 OpenType 'OTTO'），跳过 'ttcf' 集合。
    let sfnt = &header[0..4];
    if sfnt != [0, 1, 0, 0] && sfnt != b"OTTO" && sfnt != b"true" {
        return None;
    }
    let num_tables = usize::from(u16::from_be_bytes([header[4], header[5]]));
    if num_tables == 0 || num_tables > 512 {
        return None;
    }

    let mut records = vec![0u8; num_tables * 16];
    reader.read_exact(&mut records).ok()?;

    let mut has_glyphs = false;
    let mut os2_loc: Option<(u32, u32)> = None;
    let mut name_loc: Option<(u32, u32)> = None;

    for record in records.as_chunks::<16>().0 {
        let tag = &record[0..4];
        let offset = u32::from_be_bytes([record[8], record[9], record[10], record[11]]);
        let length = u32::from_be_bytes([record[12], record[13], record[14], record[15]]);
        if matches!(tag, b"glyf" | b"CFF " | b"CFF2" | b"sbix" | b"CBDT") {
            has_glyphs = true;
        } else if tag == b"OS/2" {
            os2_loc = Some((offset, length));
        } else if tag == b"name" {
            name_loc = Some((offset, length));
        }
    }
    if !has_glyphs {
        return None;
    }

    let (weight, italic) = os2_loc
        .and_then(|(offset, length)| read_os2(reader, offset, length))
        .unwrap_or((400, false));
    let names = name_loc
        .and_then(|(offset, length)| read_names(reader, offset, length))
        .unwrap_or_default();

    Some(FaceMeta {
        typographic_family: names.typographic_family,
        family: names.family,
        typographic_subfamily: names.typographic_subfamily,
        subfamily: names.subfamily,
        weight,
        italic,
    })
}

/// 读取 `OS/2` 表的 `usWeightClass`（偏移 4）与 `fsSelection`（偏移 62）斜体标志。
fn read_os2<R: Read + Seek>(reader: &mut R, offset: u32, length: u32) -> Option<(u16, bool)> {
    if length < 64 {
        return None;
    }
    reader.seek(SeekFrom::Start(u64::from(offset))).ok()?;
    let mut buf = [0u8; 64];
    reader.read_exact(&mut buf).ok()?;
    let weight = u16::from_be_bytes([buf[4], buf[5]]);
    let selection = u16::from_be_bytes([buf[62], buf[63]]);
    // bit 0: ITALIC, bit 9: OBLIQUE
    let italic = (selection & (1 | (1 << 9))) != 0;
    Some((weight, italic))
}

/// 从 `name` 表提取的字族名与子族名。
#[derive(Default)]
struct NameFields {
    family: Option<String>,
    subfamily: Option<String>,
    typographic_family: Option<String>,
    typographic_subfamily: Option<String>,
}

/// 最大读取的 `name` 表字节数，避免损坏字体触发过大分配。
const MAX_NAME_TABLE: u32 = 1 << 20;

/// 读取 `name` 表并提取 ID 1、2、16、17；优先 Windows Unicode 英文记录，再退回其他可解码记录。
fn read_names<R: Read + Seek>(reader: &mut R, offset: u32, length: u32) -> Option<NameFields> {
    if !(6..=MAX_NAME_TABLE).contains(&length) {
        return None;
    }
    reader.seek(SeekFrom::Start(u64::from(offset))).ok()?;
    let mut table = vec![0u8; length as usize];
    reader.read_exact(&mut table).ok()?;

    let count = usize::from(u16::from_be_bytes([table[2], table[3]]));
    let storage_offset = usize::from(u16::from_be_bytes([table[4], table[5]]));
    let records_end = 6usize.checked_add(count.checked_mul(12)?)?;
    if records_end > table.len() || storage_offset > table.len() {
        return None;
    }

    let mut best: [(u8, Option<String>); 4] = Default::default();
    for rec in table[6..records_end].as_chunks::<12>().0 {
        let platform = u16::from_be_bytes([rec[0], rec[1]]);
        let encoding = u16::from_be_bytes([rec[2], rec[3]]);
        let language = u16::from_be_bytes([rec[4], rec[5]]);
        let name_id = u16::from_be_bytes([rec[6], rec[7]]);
        let str_len = usize::from(u16::from_be_bytes([rec[8], rec[9]]));
        let str_off = usize::from(u16::from_be_bytes([rec[10], rec[11]]));

        let slot = match name_id {
            1 => 0,
            2 => 1,
            16 => 2,
            17 => 3,
            _ => continue,
        };
        let Some(priority) = name_priority(platform, encoding, language) else {
            continue;
        };
        if best[slot].0 >= priority {
            continue;
        }
        let Some(start) = storage_offset.checked_add(str_off) else {
            continue;
        };
        let Some(end) = start.checked_add(str_len) else {
            continue;
        };
        let Some(raw) = table.get(start..end) else {
            continue;
        };
        let Some(decoded) = decode_name(platform, encoding, raw) else {
            continue;
        };
        let trimmed = decoded.trim();
        if !trimmed.is_empty() {
            best[slot] = (priority, Some(trimmed.to_owned()));
        }
    }

    let [
        (_, family),
        (_, subfamily),
        (_, typographic_family),
        (_, typographic_subfamily),
    ] = best;
    Some(NameFields {
        family,
        subfamily,
        typographic_family,
        typographic_subfamily,
    })
}

/// 返回一条 `name` 记录的优先级（越大越优先），不支持的编码返回 `None`。
fn name_priority(platform: u16, encoding: u16, language: u16) -> Option<u8> {
    match (platform, encoding, language) {
        // Windows Unicode BMP / full repertoire, English (US)
        (3, 1 | 10, 0x0409) => Some(5),
        // Unicode platform
        (0, _, _) => Some(4),
        // Windows Unicode, other languages
        (3, 1 | 10, _) => Some(3),
        // Macintosh Roman, English
        (1, 0, 0) => Some(2),
        (1, 0, _) => Some(1),
        _ => None,
    }
}

/// 解码 `name` 记录的原始字节。
fn decode_name(platform: u16, encoding: u16, raw: &[u8]) -> Option<String> {
    match (platform, encoding) {
        (0, _) | (3, 1 | 10) => {
            if !raw.len().is_multiple_of(2) {
                return None;
            }
            let units: Vec<u16> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_be_bytes(pair))
                .collect();
            String::from_utf16(&units).ok()
        }
        (1, 0) => Some(raw.iter().map(|&b| char::from(b)).collect()),
        _ => None,
    }
}

/// 小写化并去掉空格、连字符和下划线，与 `cpui-render` 的字体名规范化保持一致。
fn normalize(name: &str) -> String {
    name.to_ascii_lowercase().replace([' ', '-', '_'], "")
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// 构造一个包含 `glyf`、`OS/2` 和 `name` 表的最小 SFNT 字体，供解析测试使用。
    fn minimal_sfnt(
        family: &str,
        subfamily: &str,
        typographic_family: Option<&str>,
        typographic_subfamily: Option<&str>,
        weight: u16,
        italic: bool,
    ) -> Vec<u8> {
        let mut os2 = vec![0u8; 64];
        os2[4..6].copy_from_slice(&weight.to_be_bytes());
        let selection: u16 = if italic { 1 } else { 1 << 6 };
        os2[62..64].copy_from_slice(&selection.to_be_bytes());

        let mut entries: Vec<(u16, &str)> = vec![(1, family), (2, subfamily)];
        if let Some(tf) = typographic_family {
            entries.push((16, tf));
        }
        if let Some(ts) = typographic_subfamily {
            entries.push((17, ts));
        }
        let mut storage = Vec::new();
        let mut name_table = Vec::new();
        let storage_offset = (6 + entries.len() * 12) as u16;
        name_table.extend_from_slice(&0u16.to_be_bytes());
        name_table.extend_from_slice(&(entries.len() as u16).to_be_bytes());
        name_table.extend_from_slice(&storage_offset.to_be_bytes());
        for (id, text) in entries {
            let start = storage.len() as u16;
            for unit in text.encode_utf16() {
                storage.extend_from_slice(&unit.to_be_bytes());
            }
            let len = storage.len() as u16 - start;
            for v in [3u16, 1, 0x0409, id, len, start] {
                name_table.extend_from_slice(&v.to_be_bytes());
            }
        }
        name_table.extend_from_slice(&storage);

        let tables: [(&[u8; 4], &[u8]); 3] = [
            (b"OS/2", &os2),
            (b"glyf", &[0, 0, 0, 0]),
            (b"name", &name_table),
        ];
        let mut out = Vec::new();
        out.extend_from_slice(&[0, 1, 0, 0]);
        out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
        out.extend_from_slice(&[0u8; 6]);
        let mut offset = 12 + tables.len() * 16;
        for (tag, data) in tables {
            out.extend_from_slice(tag);
            out.extend_from_slice(&0u32.to_be_bytes());
            out.extend_from_slice(&(offset as u32).to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            offset += data.len();
        }
        for (_, data) in tables {
            out.extend_from_slice(data);
        }
        out
    }

    #[test]
    fn parses_sfnt_weight_italic_and_typographic_names() {
        let bytes = minimal_sfnt(
            "MiSans Medium",
            "Regular",
            Some("MiSans"),
            Some("Medium"),
            380,
            false,
        );
        let meta = parse_face_meta(&mut Cursor::new(bytes)).unwrap();
        assert_eq!(meta.typographic_family.as_deref(), Some("MiSans"));
        assert_eq!(meta.typographic_subfamily.as_deref(), Some("Medium"));
        assert_eq!(meta.weight, 380);
        assert!(!meta.italic);
        assert_eq!(meta.distance_from_regular(), 20);
    }

    #[test]
    fn regular_subfamily_beats_medium_even_when_regular_weight_is_not_400() {
        let regular = FaceMeta {
            typographic_family: None,
            family: Some("MiSans".into()),
            typographic_subfamily: None,
            subfamily: Some("Regular".into()),
            weight: 330,
            italic: false,
        };
        let medium = FaceMeta {
            typographic_family: Some("MiSans".into()),
            family: Some("MiSans Medium".into()),
            typographic_subfamily: Some("Medium".into()),
            subfamily: Some("Regular".into()),
            weight: 380,
            italic: false,
        };
        let bold = FaceMeta {
            typographic_family: None,
            family: Some("MiSans".into()),
            typographic_subfamily: None,
            subfamily: Some("Bold".into()),
            weight: 630,
            italic: false,
        };
        assert_eq!(regular.distance_from_regular(), 0);
        assert!(regular.distance_from_regular() < medium.distance_from_regular());
        assert!(medium.distance_from_regular() < bold.distance_from_regular());
    }

    #[test]
    fn prefers_regular_over_lexicographically_earlier_bold_file() {
        let dir = std::env::temp_dir().join(format!("winc-win-font-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let bold = dir.join("MiSans-Bold.ttf");
        let medium = dir.join("MiSans-Medium.ttf");
        let regular = dir.join("MiSans-Regular.ttf");
        std::fs::write(
            &bold,
            minimal_sfnt("MiSans", "Bold", None, None, 630, false),
        )
        .unwrap();
        std::fs::write(
            &medium,
            minimal_sfnt(
                "MiSans Medium",
                "Regular",
                Some("MiSans"),
                Some("Medium"),
                380,
                false,
            ),
        )
        .unwrap();
        std::fs::write(
            &regular,
            minimal_sfnt("MiSans", "Regular", None, None, 330, false),
        )
        .unwrap();

        let files = scan_dirs(std::slice::from_ref(&dir));
        assert_eq!(resolve_in_files(&files, "MiSans"), Some(regular));
        assert_eq!(resolve_in_files(&files, "Missing Font"), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exact_family_match_beats_longer_family_sharing_prefix() {
        let dir = std::env::temp_dir().join(format!("winc-win-font-prefix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let base = dir.join("JetBrainsMono-Regular.ttf");
        let nl = dir.join("JetBrainsMonoNL-Regular.ttf");
        std::fs::write(
            &nl,
            minimal_sfnt("JetBrains Mono NL", "Regular", None, None, 400, false),
        )
        .unwrap();
        std::fs::write(
            &base,
            minimal_sfnt("JetBrains Mono", "Regular", None, None, 400, false),
        )
        .unwrap();

        let files = scan_dirs(std::slice::from_ref(&dir));
        assert_eq!(resolve_in_files(&files, "JetBrains Mono"), Some(base));
        assert_eq!(resolve_in_files(&files, "JetBrains Mono NL"), Some(nl));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
