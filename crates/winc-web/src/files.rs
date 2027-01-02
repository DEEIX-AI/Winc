//! 文件与目录操作：版本 token 表、文本解码、根边界校验后的远端读写与目录管理。

use std::collections::HashMap;
use std::io::ErrorKind;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use winc_backend::fs::{self, FileAccess, Kind, Metadata};

use crate::error::ApiError;
use crate::paths::{self, ResolveKind};
use crate::protocol::{FilesResponse, ListEntry, ListResponse, ReadResponse, WriteResponse};
use crate::state::AppState;
use crate::util::random_hex;

/// 单次远端文件请求的时限。
const ACCESS_TIMEOUT: Duration = Duration::from_secs(30);
/// 版本 token 表的默认容量上限。
pub const VERSION_TABLE_CAPACITY: usize = 100_000;
/// 单个版本 token 的随机字节数。
const VERSION_TOKEN_BYTES: usize = 24;

struct VersionEntry {
    host: String,
    path: String,
    metadata: Metadata,
    expires: Instant,
    seq: u64,
}

struct VersionInner {
    map: HashMap<String, VersionEntry>,
    seq: u64,
}

/// 版本 token 表：`token -> (host, path, Metadata 快照)`。
///
/// 映射必须指向**快照**而不是按路径保存“当前 Metadata”，这样多个标签页中旧 token 保存时会
/// 得到 409 冲突，不会静默覆盖。
pub struct VersionTable {
    inner: Mutex<VersionInner>,
    ttl: Duration,
    capacity: usize,
}

impl VersionTable {
    /// 创建版本表；`ttl` 为 token 有效期，`capacity` 为最多保留的条目数。
    pub fn new(ttl: Duration, capacity: usize) -> Self {
        Self {
            inner: Mutex::new(VersionInner {
                map: HashMap::new(),
                seq: 0,
            }),
            ttl,
            capacity: capacity.max(1),
        }
    }

    /// 为一次读取得到的 `Metadata` 快照签发随机 token。
    ///
    /// # Errors
    ///
    /// 系统随机数不可用时返回 500。
    pub fn issue(&self, host: &str, path: &str, metadata: Metadata) -> Result<String, ApiError> {
        let token = random_hex(VERSION_TOKEN_BYTES)
            .map_err(|error| ApiError::internal(format!("随机数不可用：{error}")))?;
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.seq = inner.seq.wrapping_add(1);
        let seq = inner.seq;
        if inner.map.len() >= self.capacity || seq.is_multiple_of(256) {
            inner.map.retain(|_, entry| entry.expires > now);
        }
        while inner.map.len() >= self.capacity {
            let Some(oldest) = inner
                .map
                .iter()
                .min_by_key(|(_, entry)| entry.seq)
                .map(|(token, _)| token.clone())
            else {
                break;
            };
            inner.map.remove(&oldest);
        }
        inner.map.insert(
            token.clone(),
            VersionEntry {
                host: host.to_owned(),
                path: path.to_owned(),
                metadata,
                expires: now + self.ttl,
                seq,
            },
        );
        Ok(token)
    }

    /// 查找 token 对应的 `(host, path, Metadata 快照)`；过期或不存在时返回 `None`。
    pub fn lookup(&self, token: &str) -> Option<(String, String, Metadata)> {
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let expired = match inner.map.get(token) {
            None => return None,
            Some(entry) if entry.expires <= now => true,
            Some(entry) => {
                return Some((entry.host.clone(), entry.path.clone(), entry.metadata));
            }
        };
        if expired {
            inner.map.remove(token);
        }
        None
    }
}

/// 文本解码结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    /// 可编辑的 UTF-8 文本。
    Text {
        /// 内容（CRLF 已归一为 LF，BOM 已去除）。
        content: String,
        /// 是否有 UTF-8 BOM。
        bom: bool,
        /// 换行风格：`lf`、`crlf`、`mixed`。
        eol: &'static str,
    },
    /// 二进制或无法按 UTF-8 解码。
    Binary,
}

/// 判定并解码文件内容：含 NUL 或非法 UTF-8 视为二进制；识别 BOM 与换行风格。
pub fn decode_text(bytes: &[u8]) -> Decoded {
    let (bom, rest) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (true, rest)
    } else {
        (false, bytes)
    };
    if rest.contains(&0) {
        return Decoded::Binary;
    }
    let Ok(text) = std::str::from_utf8(rest) else {
        return Decoded::Binary;
    };
    let raw = text.as_bytes();
    let (mut crlf, mut cr, mut lf) = (0usize, 0usize, 0usize);
    let mut i = 0;
    while i < raw.len() {
        match raw[i] {
            b'\r' => {
                if i + 1 < raw.len() && raw[i + 1] == b'\n' {
                    crlf += 1;
                    i += 2;
                    continue;
                }
                cr += 1;
            }
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    if crlf > 0 && lf == 0 && cr == 0 {
        Decoded::Text {
            content: text.replace("\r\n", "\n"),
            bom,
            eol: "crlf",
        }
    } else if crlf == 0 && cr == 0 {
        Decoded::Text {
            content: text.to_owned(),
            bom,
            eol: "lf",
        }
    } else {
        Decoded::Text {
            content: text.to_owned(),
            bom,
            eol: "mixed",
        }
    }
}

fn access_deadline() -> Instant {
    Instant::now() + ACCESS_TIMEOUT
}

fn lstat(virtual_path: &std::path::Path) -> Result<Option<Metadata>, ApiError> {
    match fs::symlink_metadata(virtual_path) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(ApiError::from_io(&error)),
    }
}

/// 列目录：解析真实路径并校验在根内后，对真实路径调用 `read_dir`。
///
/// # Errors
///
/// 路径非法、主机未连接、越界或远端失败时返回错误。
pub fn list(state: &AppState, host: &str, rel: &str) -> Result<ListResponse, ApiError> {
    paths::validate_rel(rel, true)?;
    let info = state.hosts.connection_info(host)?;
    let target_wire = paths::join_wire(&info.root_real, rel);
    let resolved = paths::resolve_in(&info, &target_wire)?;
    let real = match resolved.kind {
        ResolveKind::Dir => resolved.path,
        ResolveKind::File => return Err(ApiError::invalid("目标不是目录")),
        ResolveKind::Missing => return Err(ApiError::not_found("目录不存在")),
    };
    if paths::rel_under(&real, &info.root_real).is_none() {
        return Err(ApiError::forbidden("路径超出根目录范围"));
    }
    let dir_virtual = info.path_for_wire(&real);
    let iter = fs::read_dir(&dir_virtual).map_err(|error| ApiError::from_io(&error))?;
    let max = state.config.limits.max_list_entries;
    let mut entries = Vec::new();
    let mut truncated = false;
    for item in iter {
        let entry = item.map_err(|error| ApiError::from_io(&error))?;
        if entries.len() >= max {
            truncated = true;
            break;
        }
        entries.push(convert_entry(entry));
    }
    entries.sort_by(|a, b| {
        let dir_a = a.kind == "dir";
        let dir_b = b.kind == "dir";
        dir_b
            .cmp(&dir_a)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(ListResponse {
        path: rel.to_owned(),
        entries,
        truncated,
    })
}

fn convert_entry(entry: fs::Entry) -> ListEntry {
    let kind = match entry.kind {
        Kind::File => "file",
        Kind::Dir => "dir",
        Kind::Symlink => "symlink",
        _ => "other",
    };
    match entry.name.into_string() {
        Ok(name) => ListEntry {
            name,
            kind,
            unrepresentable: None,
        },
        Err(name) => ListEntry {
            name: name.to_string_lossy().into_owned(),
            kind,
            unrepresentable: Some(true),
        },
    }
}

/// 读取文本文件；超出上限、二进制或无法解码时返回对应的响应种类。
///
/// # Errors
///
/// 路径非法、主机未连接、越界或远端失败时返回错误。
pub fn read_file(state: &AppState, host: &str, rel: &str) -> Result<ReadResponse, ApiError> {
    paths::validate_rel(rel, false)?;
    let info = state.hosts.connection_info(host)?;
    let session = info.capture_session()?;
    let file_virtual = winc_backend::join(&info.root_real_virtual, rel);
    let cancelled = || false;
    let max = state.config.limits.max_file_bytes;

    // 先用不限制大小的 FileAccess 校验根边界并取得元数据。
    let inspect_access = FileAccess {
        root: Some(&info.root_real_virtual),
        limit: usize::MAX,
        session: session.as_ref(),
        deadline: access_deadline(),
        cancelled: &cancelled,
    };
    let (_real, meta) = match inspect_access.inspect(&file_virtual) {
        Ok(value) => value,
        Err(error) if error.kind() == ErrorKind::InvalidInput => {
            return Err(ApiError::invalid("目标不是普通文件"));
        }
        Err(error) => return Err(ApiError::from_io(&error)),
    };
    if meta.len > max as u64 {
        return Ok(ReadResponse::TooLarge { size: meta.len });
    }

    let access = FileAccess {
        root: Some(&info.root_real_virtual),
        limit: max,
        session: session.as_ref(),
        deadline: access_deadline(),
        cancelled: &cancelled,
    };
    let mut version: Option<Metadata> = None;
    let bytes = match access.transfer_checked(&file_virtual, None, &mut version) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::FileTooLarge => {
            return Ok(ReadResponse::TooLarge { size: meta.len });
        }
        Err(error) => return Err(ApiError::from_io(&error)),
    };
    let Some(snapshot) = version else {
        return Err(ApiError::internal("读取未返回文件版本"));
    };
    let size = bytes.len() as u64;
    match decode_text(&bytes) {
        Decoded::Binary => Ok(ReadResponse::Binary { size }),
        Decoded::Text { content, bom, eol } => {
            let token = state.versions.issue(host, rel, snapshot)?;
            Ok(ReadResponse::Text {
                content,
                version: token,
                eol,
                bom,
                size,
            })
        }
    }
}

fn current_conflict_token(
    access: &FileAccess<'_>,
    file_virtual: &std::path::Path,
    host: &str,
    rel: &str,
    versions: &VersionTable,
) -> Option<String> {
    let (_real, meta) = access.inspect(file_virtual).ok()?;
    versions.issue(host, rel, meta).ok()
}

/// 保存文本文件：按 token 对应的快照核对版本并原子保存。
///
/// `version` 为 `None` 表示只允许新建。
///
/// # Errors
///
/// 版本不符返回 409 `conflict`（附带当前磁盘态的新 token）；新建已存在返回 409 `exists`；
/// token 无效返回 409 `staleVersion`；其余错误按 [`ApiError::from_io`] 映射。
pub fn write_file(
    state: &AppState,
    host: &str,
    rel: &str,
    content: &str,
    version: Option<&str>,
) -> Result<WriteResponse, ApiError> {
    paths::validate_rel(rel, false)?;
    let bytes = content.as_bytes();
    let max = state.config.limits.max_file_bytes;
    if bytes.len() > max {
        return Err(ApiError::too_large(format!(
            "内容超过大小上限（{} 字节）",
            max
        )));
    }
    let info = state.hosts.connection_info(host)?;
    let session = info.capture_session()?;
    let file_virtual = winc_backend::join(&info.root_real_virtual, rel);

    let expected: Option<Metadata> = match version {
        Some(token) => match state.versions.lookup(token) {
            Some((entry_host, entry_path, metadata)) if entry_host == host && entry_path == rel => {
                Some(metadata)
            }
            _ => return Err(ApiError::stale_version()),
        },
        None => None,
    };

    let cancelled = || false;
    let access = FileAccess {
        root: Some(&info.root_real_virtual),
        limit: max,
        session: session.as_ref(),
        deadline: access_deadline(),
        cancelled: &cancelled,
    };
    let mut snapshot = expected;
    match access.transfer_checked(&file_virtual, Some(bytes), &mut snapshot) {
        Ok(_) => {
            let Some(new_meta) = snapshot else {
                return Err(ApiError::internal("保存未返回新版本"));
            };
            let token = state.versions.issue(host, rel, new_meta)?;
            Ok(WriteResponse { version: token })
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            if version.is_none() {
                return Err(ApiError::exists("文件已存在"));
            }
            let fresh = current_conflict_token(&access, &file_virtual, host, rel, &state.versions);
            Err(ApiError::conflict(fresh))
        }
        Err(error) => Err(ApiError::from_io(&error)),
    }
}

struct ParentTarget {
    candidate_wire: Vec<u8>,
    candidate_virtual: std::path::PathBuf,
}

/// 解析父目录的真实路径（必须存在且为目录、位于根内），并拼出目标的真实路径虚拟表示。
///
/// 最后一段不解析符号链接：删除/重命名操作作用于条目本身，符号链接指向根外也不能借父目录逃逸。
fn resolve_parent(
    info: &crate::remote::ConnectionInfo,
    rel: &str,
) -> Result<ParentTarget, ApiError> {
    let (parent_rel, leaf) = paths::split_parent(rel);
    let parent_wire = paths::join_wire(&info.root_real, parent_rel);
    let resolved = paths::resolve_in(info, &parent_wire)?;
    let parent_real = match resolved.kind {
        ResolveKind::Dir => resolved.path,
        ResolveKind::File => return Err(ApiError::invalid("父路径不是目录")),
        ResolveKind::Missing => return Err(ApiError::not_found("父目录不存在")),
    };
    let Some(parent_real_rel) = paths::rel_under(&parent_real, &info.root_real) else {
        return Err(ApiError::forbidden("路径超出根目录范围"));
    };
    if paths::touches_git(parent_real_rel) || paths::touches_git(rel.as_bytes()) {
        return Err(ApiError::forbidden(".git 目录不可修改"));
    }
    let candidate_wire = paths::join_wire(&parent_real, leaf);
    if !paths::strict_inside(&candidate_wire, &info.root_real) {
        return Err(ApiError::forbidden("路径超出根目录范围"));
    }
    let candidate_virtual = info.path_for_wire(&candidate_wire);
    Ok(ParentTarget {
        candidate_wire,
        candidate_virtual,
    })
}

/// 新建目录。
///
/// # Errors
///
/// 目标已存在返回 409 `exists`；路径非法、越界或远端失败时返回错误。
pub fn mkdir(state: &AppState, host: &str, rel: &str) -> Result<(), ApiError> {
    paths::validate_rel(rel, false)?;
    let info = state.hosts.connection_info(host)?;
    let target = resolve_parent(&info, rel)?;
    if lstat(&target.candidate_virtual)?.is_some() {
        return Err(ApiError::exists("目标已存在"));
    }
    fs::create_dir(&target.candidate_virtual).map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => ApiError::exists("目标已存在"),
        _ => ApiError::from_io(&error),
    })
}

/// 新建空文件。
///
/// # Errors
///
/// 目标已存在返回 409 `exists`；路径非法、越界或远端失败时返回错误。
pub fn new_file(state: &AppState, host: &str, rel: &str) -> Result<(), ApiError> {
    paths::validate_rel(rel, false)?;
    let info = state.hosts.connection_info(host)?;
    let target = resolve_parent(&info, rel)?;
    if lstat(&target.candidate_virtual)?.is_some() {
        return Err(ApiError::exists("目标已存在"));
    }
    fs::create_new(&target.candidate_virtual, b"").map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => ApiError::exists("目标已存在"),
        _ => ApiError::from_io(&error),
    })
}

/// 重命名/移动文件或目录。
///
/// # Errors
///
/// 源不存在返回 404；目标已存在且未允许覆盖返回 409 `exists`；越界、`.git` 或远端失败返回错误。
pub fn rename(
    state: &AppState,
    host: &str,
    from: &str,
    to: &str,
    overwrite: bool,
) -> Result<(), ApiError> {
    paths::validate_rel(from, false)?;
    paths::validate_rel(to, false)?;
    let info = state.hosts.connection_info(host)?;
    let source = resolve_parent(&info, from)?;
    let Some(source_meta) = lstat(&source.candidate_virtual)? else {
        return Err(ApiError::not_found("源路径不存在"));
    };
    let destination = resolve_parent(&info, to)?;
    if source.candidate_virtual == destination.candidate_virtual {
        return Ok(());
    }
    if lstat(&destination.candidate_virtual)?.is_some() && !overwrite {
        return Err(ApiError::exists("目标已存在"));
    }
    // 把目录移动到自身之下在 POSIX 上会失败；直接拒绝并给出明确说明。
    if source_meta.is_dir()
        && paths::rel_under(&destination.candidate_wire, &source.candidate_wire)
            .is_some_and(|rel| !rel.is_empty())
    {
        return Err(ApiError::invalid("不能把目录移动到自身内部"));
    }
    fs::rename(&source.candidate_virtual, &destination.candidate_virtual).map_err(|error| {
        match error.kind() {
            ErrorKind::AlreadyExists => ApiError::exists("目标已存在"),
            ErrorKind::DirectoryNotEmpty => ApiError::not_empty("目标目录非空"),
            _ => ApiError::from_io(&error),
        }
    })
}

/// 删除文件、符号链接或目录。
///
/// # Errors
///
/// 路径不存在返回 404；非空目录未递归返回 409 `notEmpty`；越界、`.git` 或远端失败返回错误。
pub fn delete(state: &AppState, host: &str, rel: &str, recursive: bool) -> Result<(), ApiError> {
    paths::validate_rel(rel, false)?;
    let info = state.hosts.connection_info(host)?;
    let target = resolve_parent(&info, rel)?;
    let Some(meta) = lstat(&target.candidate_virtual)? else {
        return Err(ApiError::not_found("路径不存在"));
    };
    if meta.is_dir() {
        if recursive {
            fs::remove_all(&target.candidate_virtual).map_err(|error| ApiError::from_io(&error))
        } else {
            let mut iter = fs::read_dir(&target.candidate_virtual)
                .map_err(|error| ApiError::from_io(&error))?;
            if iter.next().is_some() {
                return Err(ApiError::not_empty("目录非空，需递归删除"));
            }
            fs::remove_all(&target.candidate_virtual).map_err(|error| ApiError::from_io(&error))
        }
    } else {
        // 文件、符号链接（删除链接本身）与其他类型。
        fs::remove_file(&target.candidate_virtual).map_err(|error| ApiError::from_io(&error))
    }
}

/// 快速打开：经远端 `winc-server files` 列出根目录下的文件（遵守忽略规则）。
///
/// # Errors
///
/// 主机未连接或远端列出失败时返回错误。
fn list_files_local(root_real: &[u8], limit: usize) -> Result<FilesResponse, ApiError> {
    let root_path = paths::wire_to_local(root_real);
    let filter = winc_search::Filter::new(&root_path, "", "")
        .map_err(|error| ApiError::invalid(error.to_string()))?;
    let scope = winc_search::Scope::Tree {
        dirs: vec![root_path.clone()],
        filter,
        ignored: false,
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut files = Vec::new();
    let mut truncated = false;
    for path in scope.paths(&cancel) {
        let Some(rel) = path.strip_prefix(&root_path).ok().and_then(|p| p.to_str()) else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        if files.len() >= limit {
            truncated = true;
            break;
        }
        files.push(rel.to_owned());
    }
    files.sort();
    Ok(FilesResponse { files, truncated })
}

pub fn list_files(state: &AppState, host: &str) -> Result<FilesResponse, ApiError> {
    let info = state.hosts.connection_info(host)?;
    let limit = state.config.limits.max_quick_open_files;
    if info.is_local() {
        return list_files_local(&info.root_real, limit);
    }
    let listing = winc_search::host::Listing {
        root: info.root_real.clone(),
        paths: vec![String::new()],
        layers: None,
        limit: Some(limit),
        exclude: winc_search::host::Exclusion::of(&info.root_real_virtual),
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let outcome = winc_backend::remote::with_listing(
        &info.root_real_virtual,
        listing.encode(),
        true,
        &cancel,
        |reader| -> Option<(winc_search::Probe, Option<usize>)> {
            let mut input = std::io::BufReader::new(reader);
            let probe = winc_search::host::read_probe(&mut input).ok()??;
            let layers = winc_search::host::read_layers(&mut input).ok()?;
            Some((probe, layers))
        },
    );
    let (probe, layers) = match outcome {
        Ok(Some(value)) => value,
        Ok(None) => return Err(ApiError::internal("远端文件列表返回为空")),
        Err(error) => return Err(ApiError::from_io(&error)),
    };
    let mut files = match probe {
        winc_search::Probe::Dir { files, .. } => files,
        _ => return Err(ApiError::internal("远端文件列表格式不符")),
    };
    files.retain(|name| !name.is_empty() && !name.starts_with('/'));
    files.sort();
    Ok(FilesResponse {
        files,
        truncated: layers.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_backend::fs::Stamp;

    fn meta(len: u64) -> Metadata {
        Metadata {
            kind: Kind::File,
            len,
            modified: Some(Stamp { secs: 1, nanos: 0 }),
            readonly: false,
            identity: Some((1, 2)),
            changed: None,
            unix: None,
        }
    }

    #[test]
    fn decode_text_handles_bom_and_eol() {
        assert_eq!(
            decode_text(b"a\nb\n"),
            Decoded::Text {
                content: "a\nb\n".to_owned(),
                bom: false,
                eol: "lf"
            }
        );
        assert_eq!(
            decode_text(b"\xEF\xBB\xBFa\r\nb\r\n"),
            Decoded::Text {
                content: "a\nb\n".to_owned(),
                bom: true,
                eol: "crlf"
            }
        );
        match decode_text(b"a\r\nb\n") {
            Decoded::Text { content, eol, .. } => {
                assert_eq!(eol, "mixed");
                assert_eq!(content, "a\r\nb\n");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(decode_text(b"a\0b"), Decoded::Binary);
        assert_eq!(decode_text(&[0xFF, 0xFE, 0xFD]), Decoded::Binary);
    }

    #[test]
    fn version_table_maps_token_to_snapshot() {
        let table = VersionTable::new(Duration::from_secs(60), 8);
        let token_a = table.issue("devbox", "a.txt", meta(1)).unwrap();
        let token_b = table.issue("devbox", "a.txt", meta(2)).unwrap();
        assert_ne!(token_a, token_b);
        let (host, path, metadata) = table.lookup(&token_a).unwrap();
        assert_eq!(
            (host.as_str(), path.as_str(), metadata.len),
            ("devbox", "a.txt", 1)
        );
        let (_, _, metadata_b) = table.lookup(&token_b).unwrap();
        assert_eq!(metadata_b.len, 2);
        assert!(table.lookup("missing").is_none());
    }

    #[test]
    fn version_table_expires_and_evicts() {
        let expired = VersionTable::new(Duration::ZERO, 8);
        let token = expired.issue("h", "p", meta(1)).unwrap();
        assert!(expired.lookup(&token).is_none());

        let small = VersionTable::new(Duration::from_secs(60), 2);
        let first = small.issue("h", "p", meta(1)).unwrap();
        let _second = small.issue("h", "p", meta(2)).unwrap();
        let _third = small.issue("h", "p", meta(3)).unwrap();
        assert!(small.lookup(&first).is_none());
    }
}

/// 用进程内的 winc-server 回环（`Connection::over` + `remote::serve`）验证网关对远端文件/目录的
/// 全部操作，不依赖真实 SSH。
#[cfg(all(test, unix))]
mod loopback_tests {
    use super::*;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::Arc;

    use axum::http::StatusCode;
    use winc_backend::Target;
    use winc_backend::remote;

    struct Fixture {
        state: Arc<AppState>,
        base: PathBuf,
        root: PathBuf,
        outside: PathBuf,
        target: Target,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            remote::disconnect(&self.target);
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    fn setup() -> Fixture {
        let nonce = random_hex(6).unwrap();
        let base = std::env::temp_dir().join(format!("winc-web-it-{nonce}"));
        let root = base.join("root");
        let outside = base.join("outside");
        std::fs::create_dir_all(root.join("src/nested")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("src/main.ts"), "const a = 1;\n").unwrap();
        std::fs::write(root.join("crlf.txt"), "a\r\nb\r\n").unwrap();
        std::fs::write(root.join("bin.dat"), b"a\0b").unwrap();
        std::fs::write(root.join("big.txt"), vec![b'a'; 2048]).unwrap();
        std::fs::write(root.join("src/中文.txt"), "你好\n").unwrap();
        std::fs::write(root.join(".git/config"), "[core]\n").unwrap();
        std::fs::write(outside.join("secret.txt"), "secret\n").unwrap();
        std::fs::create_dir_all(outside.join("dir")).unwrap();
        // 指向根外的文件/目录链接、指向根内的目录链接
        symlink(outside.join("secret.txt"), root.join("link_file")).unwrap();
        symlink(&outside, root.join("link_out")).unwrap();
        symlink(root.join("src"), root.join("link_in")).unwrap();
        // 非 UTF-8 文件名
        std::fs::write(root.join(std::ffi::OsStr::from_bytes(b"bad\xffname")), b"x").unwrap();

        let target = Target::new(&format!("u{nonce}@loopback")).unwrap();
        let (requests, to_server) = std::io::pipe().unwrap();
        let (replies, from_server) = std::io::pipe().unwrap();
        std::thread::spawn(move || {
            let _ = remote::serve(requests, from_server);
        });
        let connection = remote::Connection::over(replies, to_server).unwrap();
        remote::register(target.clone(), connection);

        let agents_dir = base.join("agents");
        std::fs::create_dir_all(&agents_dir).unwrap();
        let config_text = format!(
            r#"
listen = "127.0.0.1:0"

[limits]
max_file_bytes = 1024
max_list_entries = 100
version_ttl_secs = 3600

[[hosts]]
id = "devbox"
target = "{}"
root = "{}"
"#,
            target.as_str(),
            root.display()
        );
        let config = crate::config::parse(&config_text).unwrap();
        crate::config::validate(&config).unwrap();
        let hosts = Arc::new(crate::remote::HostManager::new(&config, agents_dir).unwrap());
        let root_real = root.to_string_lossy().as_bytes().to_vec();
        hosts.inject_connected("devbox", &root_real).unwrap();
        let state = Arc::new(AppState::new_for_test(
            config,
            crate::auth::AuthState::new(None, true, false),
            hosts,
            VersionTable::new(Duration::from_secs(3600), 1000),
        ));
        Fixture {
            state,
            base,
            root,
            outside,
            target,
        }
    }

    fn text(resp: ReadResponse) -> (String, String, &'static str, bool, u64) {
        match resp {
            ReadResponse::Text {
                content,
                version,
                eol,
                bom,
                size,
            } => (content, version, eol, bom, size),
            other => panic!("expected text, got {other:?}"),
        }
    }

    #[test]
    fn list_enforces_root_boundary_and_symlinks() {
        let fx = setup();
        let listed = list(&fx.state, "devbox", "").unwrap();
        assert!(!listed.truncated);
        assert!(
            listed
                .entries
                .iter()
                .any(|e| e.name == "src" && e.kind == "dir")
        );
        // 非 UTF-8 文件名标记为不可操作
        assert!(
            listed
                .entries
                .iter()
                .any(|e| e.unrepresentable == Some(true) && e.kind == "file")
        );
        // 指向根内的链接可以列出
        let inner = list(&fx.state, "devbox", "link_in").unwrap();
        assert!(inner.entries.iter().any(|e| e.name == "main.ts"));
        // 指向根外的链接一律拒绝
        for path in ["link_out", "link_out/dir", "src/../../outside"] {
            let error = list(&fx.state, "devbox", path).unwrap_err();
            assert!(
                error.status == StatusCode::FORBIDDEN || error.status == StatusCode::BAD_REQUEST,
                "{path}: {error}"
            );
        }
        assert_eq!(
            list(&fx.state, "devbox", "nope").unwrap_err().status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            list(&fx.state, "devbox", "src/main.ts").unwrap_err().status,
            StatusCode::BAD_REQUEST
        );
        // .git 目录允许列出（只限制写入）
        assert!(list(&fx.state, "devbox", ".git").is_ok());
    }

    #[test]
    fn read_handles_text_binary_large_and_symlinks() {
        let fx = setup();
        let (content, _version, eol, bom, size) =
            text(read_file(&fx.state, "devbox", "src/main.ts").unwrap());
        assert_eq!(content, "const a = 1;\n");
        assert_eq!((eol, bom, size), ("lf", false, 13));

        let (content, _, eol, bom, _) = text(read_file(&fx.state, "devbox", "crlf.txt").unwrap());
        assert_eq!(content, "a\nb\n");
        assert_eq!((eol, bom), ("crlf", false));

        let (content, _, _, _, _) = text(read_file(&fx.state, "devbox", "src/中文.txt").unwrap());
        assert_eq!(content, "你好\n");

        assert!(matches!(
            read_file(&fx.state, "devbox", "bin.dat").unwrap(),
            ReadResponse::Binary { size: 3 }
        ));
        assert!(matches!(
            read_file(&fx.state, "devbox", "big.txt").unwrap(),
            ReadResponse::TooLarge { size: 2048 }
        ));

        // 根内链接可读
        assert!(read_file(&fx.state, "devbox", "link_in/main.ts").is_ok());
        // 根外链接拒绝
        assert_eq!(
            read_file(&fx.state, "devbox", "link_file")
                .unwrap_err()
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            read_file(&fx.state, "devbox", "link_out/secret.txt")
                .unwrap_err()
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            read_file(&fx.state, "devbox", "src").unwrap_err().status,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            read_file(&fx.state, "devbox", "nope.txt")
                .unwrap_err()
                .status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            read_file(&fx.state, "devbox", "../outside/secret.txt")
                .unwrap_err()
                .status,
            StatusCode::BAD_REQUEST
        );
    }

    #[test]
    fn write_conflict_exists_stale_and_force_overwrite() {
        let fx = setup();
        let (_, v1, _, _, _) = text(read_file(&fx.state, "devbox", "src/main.ts").unwrap());

        // 未知 token → staleVersion
        let error = write_file(&fx.state, "devbox", "src/main.ts", "x", Some("bogus")).unwrap_err();
        assert_eq!(error.code, "staleVersion");

        // 正常保存并换发新 token
        let saved = write_file(
            &fx.state,
            "devbox",
            "src/main.ts",
            "const a = 222;\n",
            Some(&v1),
        )
        .unwrap();
        assert_ne!(saved.version, v1);
        assert_eq!(
            std::fs::read_to_string(fx.root.join("src/main.ts")).unwrap(),
            "const a = 222;\n"
        );

        // 旧 token 再保存 → conflict，附带当前磁盘态的新 token
        let error =
            write_file(&fx.state, "devbox", "src/main.ts", "stale write", Some(&v1)).unwrap_err();
        assert_eq!(error.code, "conflict");
        let fresh = error.version.expect("conflict 应附带新 token");
        assert_eq!(
            std::fs::read_to_string(fx.root.join("src/main.ts")).unwrap(),
            "const a = 222;\n"
        );

        // 用冲突返回的新 token 显式覆盖
        let saved =
            write_file(&fx.state, "devbox", "src/main.ts", "forced\n", Some(&fresh)).unwrap();
        assert_eq!(
            std::fs::read_to_string(fx.root.join("src/main.ts")).unwrap(),
            "forced\n"
        );
        assert_ne!(saved.version, fresh);

        // 新建：已存在 → exists；不存在 → 成功
        let error = write_file(&fx.state, "devbox", "crlf.txt", "x", None).unwrap_err();
        assert_eq!(error.code, "exists");
        write_file(&fx.state, "devbox", "src/new.txt", "hello", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(fx.root.join("src/new.txt")).unwrap(),
            "hello"
        );

        // .git 不可写
        let error = write_file(&fx.state, "devbox", ".git/config", "x", None).unwrap_err();
        assert_eq!(error.status, StatusCode::FORBIDDEN);

        // 根外链接不可写
        let error = write_file(&fx.state, "devbox", "link_out/evil.txt", "x", None).unwrap_err();
        assert_eq!(error.status, StatusCode::FORBIDDEN);
        assert!(!fx.outside.join("evil.txt").exists());

        // 超过大小上限
        let big = "a".repeat(1025);
        let error = write_file(&fx.state, "devbox", "src/big2.txt", &big, None).unwrap_err();
        assert_eq!(error.code, "tooLarge");
    }

    #[test]
    fn directory_ops_respect_root_and_git_policy() {
        let fx = setup();

        // mkdir / new
        mkdir(&fx.state, "devbox", "newdir").unwrap();
        assert!(fx.root.join("newdir").is_dir());
        assert_eq!(
            mkdir(&fx.state, "devbox", "newdir").unwrap_err().code,
            "exists"
        );
        assert_eq!(
            mkdir(&fx.state, "devbox", "missing/a").unwrap_err().status,
            StatusCode::NOT_FOUND
        );
        new_file(&fx.state, "devbox", "newdir/a.txt").unwrap();
        assert!(fx.root.join("newdir/a.txt").is_file());
        assert_eq!(
            new_file(&fx.state, "devbox", "newdir/a.txt")
                .unwrap_err()
                .code,
            "exists"
        );

        // 经指向根外的目录链接新建 → 拒绝且不产生副作用
        assert_eq!(
            mkdir(&fx.state, "devbox", "link_out/newdir")
                .unwrap_err()
                .status,
            StatusCode::FORBIDDEN
        );
        assert!(!fx.outside.join("newdir").exists());
        assert_eq!(
            new_file(&fx.state, "devbox", "link_out/evil.txt")
                .unwrap_err()
                .status,
            StatusCode::FORBIDDEN
        );
        assert!(!fx.outside.join("evil.txt").exists());
        // .git 下不可新建
        assert_eq!(
            new_file(&fx.state, "devbox", ".git/evil")
                .unwrap_err()
                .status,
            StatusCode::FORBIDDEN
        );
        assert!(!fx.root.join(".git/evil").exists());

        // 重命名
        rename(&fx.state, "devbox", "newdir/a.txt", "newdir/b.txt", false).unwrap();
        assert!(fx.root.join("newdir/b.txt").is_file());
        std::fs::write(fx.root.join("newdir/c.txt"), "keep").unwrap();
        assert_eq!(
            rename(&fx.state, "devbox", "newdir/b.txt", "newdir/c.txt", false)
                .unwrap_err()
                .code,
            "exists"
        );
        rename(&fx.state, "devbox", "newdir/b.txt", "newdir/c.txt", true).unwrap();
        assert_eq!(
            std::fs::read_to_string(fx.root.join("newdir/c.txt")).unwrap(),
            ""
        );
        assert!(!fx.root.join("newdir/b.txt").exists());
        // 重命名到根外 / .git → 拒绝
        assert_eq!(
            rename(
                &fx.state,
                "devbox",
                "newdir/c.txt",
                "link_out/evil.txt",
                false
            )
            .unwrap_err()
            .status,
            StatusCode::FORBIDDEN
        );
        assert!(!fx.outside.join("evil.txt").exists());
        assert_eq!(
            rename(&fx.state, "devbox", "newdir/c.txt", ".git/evil", false)
                .unwrap_err()
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            rename(&fx.state, "devbox", "missing.txt", "x.txt", false)
                .unwrap_err()
                .status,
            StatusCode::NOT_FOUND
        );
        // 目录移入自身之下 → 400
        mkdir(&fx.state, "devbox", "d1").unwrap();
        mkdir(&fx.state, "devbox", "d1/d2").unwrap();
        assert_eq!(
            rename(&fx.state, "devbox", "d1", "d1/d2/x", false)
                .unwrap_err()
                .status,
            StatusCode::BAD_REQUEST
        );
        // 非空目录不递归删除 → notEmpty；递归删除成功
        assert_eq!(
            delete(&fx.state, "devbox", "d1", false).unwrap_err().code,
            "notEmpty"
        );
        delete(&fx.state, "devbox", "d1", true).unwrap();
        assert!(!fx.root.join("d1").exists());

        // 删除指向根外目录的链接：只删除链接本身，根外目标保持完好
        delete(&fx.state, "devbox", "link_out", false).unwrap();
        assert!(std::fs::symlink_metadata(fx.root.join("link_out")).is_err());
        assert!(fx.outside.join("dir").is_dir());
        assert!(fx.outside.join("secret.txt").is_file());

        // 删除 .git / 根 / 不存在
        assert_eq!(
            delete(&fx.state, "devbox", ".git/config", false)
                .unwrap_err()
                .status,
            StatusCode::FORBIDDEN
        );
        assert!(fx.root.join(".git/config").is_file());
        assert_eq!(
            delete(&fx.state, "devbox", "", false).unwrap_err().status,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            delete(&fx.state, "devbox", "src/missing.txt", false)
                .unwrap_err()
                .status,
            StatusCode::NOT_FOUND
        );
        // 删除普通文件
        delete(&fx.state, "devbox", "crlf.txt", false).unwrap();
        assert!(!fx.root.join("crlf.txt").exists());
    }
}
