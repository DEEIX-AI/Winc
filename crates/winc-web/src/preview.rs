//! 预览与大文件分页读取后端：复用 `winc-preview`（CSV/TSV/XLSX/SQLite/DOCX）以及安全二进制流。

use serde::{Deserialize, Serialize};
use winc_backend::fs::{self, FileAccess};
use winc_preview::table;

use crate::error::ApiError;
use crate::paths::{self, ResolveKind};
use crate::state::AppState;

/// 表格单次最多返回的行数。
const MAX_TABLE_ROWS: usize = 500;
/// 原始文件（图片/SVG/PDF）直出最大字节数（25 MiB）。
const MAX_RAW_BYTES: usize = 25 * 1024 * 1024;
/// 大文件分页默认行数。
const DEFAULT_PAGE_LINES: usize = 200;

/// 表格预览查询参数。
#[derive(Debug, Deserialize)]
pub struct TableQuery {
    /// 主机 id。
    pub host: String,
    /// 相对根目录路径。
    pub path: String,
    /// 工作表索引（0 基）。
    #[serde(default)]
    pub sheet: usize,
    /// 起始行（0 基）。
    #[serde(default)]
    pub offset: usize,
    /// 返回行数上限。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 表格预览响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TablePreviewResponse {
    /// 全部工作表/数据表名称。
    pub sheets: Vec<String>,
    /// 当前工作表索引。
    pub active_sheet: usize,
    /// 表头。
    pub headers: Vec<String>,
    /// 数据行。
    pub rows: Vec<Vec<String>>,
    /// 是否截断。
    pub truncated: bool,
    /// 总行数。
    pub total_rows: usize,
}

/// DOCX/EPUB 转换 Markdown 响应。
#[derive(Debug, Serialize)]
pub struct DocPreviewResponse {
    /// 转换后的 Markdown 文本。
    pub markdown: String,
}

/// 原始二进制查询参数。
#[derive(Debug, Deserialize)]
pub struct RawQuery {
    /// 主机 id。
    pub host: String,
    /// 相对根目录路径。
    pub path: String,
}

/// 大文件分页读取参数。
#[derive(Debug, Deserialize)]
pub struct LinesQuery {
    /// 主机 id。
    pub host: String,
    /// 相对根目录路径。
    pub path: String,
    /// 起始行（0 基）。
    #[serde(default)]
    pub start: usize,
    /// 行数（最多 1000）。
    #[serde(default)]
    pub count: Option<usize>,
}

/// 大文件分页响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesResponse {
    /// 起始行（0 基）。
    pub start: usize,
    /// 返回的各行文本。
    pub lines: Vec<String>,
    /// 是否已到达文件末尾。
    pub eof: bool,
    /// 文件字节数。
    pub size: u64,
}

fn resolve_file(
    state: &AppState,
    host: &str,
    rel: &str,
) -> Result<(crate::remote::ConnectionInfo, std::path::PathBuf), ApiError> {
    paths::validate_rel(rel, false)?;
    if paths::touches_git(rel.as_bytes()) {
        return Err(ApiError::forbidden("不允许访问 .git 路径"));
    }
    let info = state.hosts.connection_info(host)?;
    let _session = info.capture_session()?;
    let wire = paths::join_wire(&info.root_real, rel);
    let resolved = paths::resolve_in(&info, &wire)?;
    if resolved.kind != ResolveKind::File {
        return Err(ApiError::not_found("文件不存在"));
    }
    if !paths::strict_inside(&resolved.path, &info.root_real) {
        return Err(ApiError::forbidden("路径越出工作区根目录"));
    }
    let vpath = info.path_for_wire(&resolved.path);
    Ok((info, vpath))
}

/// 读取表格文件（CSV/TSV/XLSX/ODS/SQLite）。
///
/// # Errors
///
/// 路径非法或格式解析失败时返回错误。
pub fn table_preview(
    state: &AppState,
    query: &TableQuery,
) -> Result<TablePreviewResponse, ApiError> {
    let (_info, path) = resolve_file(state, &query.host, &query.path)?;
    let tbl = if table::is_workbook(&path) {
        table::load_workbook(&path)
    } else if table::is_sqlite(&path) {
        table::load_sqlite(&path)
    } else {
        let lower = query.path.to_ascii_lowercase();
        let tabs = lower.ends_with(".tsv");
        table::load_delimited(&path, tabs)
    }
    .map_err(|err| ApiError::internal(format!("解析表格失败：{err}")))?;

    let sheets: Vec<String> = tbl
        .sheets
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if s.name.is_empty() {
                format!("Sheet {}", i + 1)
            } else {
                s.name.clone()
            }
        })
        .collect();
    if tbl.sheets.is_empty() {
        return Ok(TablePreviewResponse {
            sheets,
            active_sheet: 0,
            headers: Vec::new(),
            rows: Vec::new(),
            truncated: false,
            total_rows: 0,
        });
    }
    let active_sheet = query.sheet.min(tbl.sheets.len() - 1);
    let sheet = &tbl.sheets[active_sheet];
    let cols = sheet.columns.min(200);
    let total_rows = sheet.row_count();
    let limit = query
        .limit
        .unwrap_or(MAX_TABLE_ROWS)
        .clamp(1, MAX_TABLE_ROWS);
    let (headers, data_start) = if sheet.has_headers() {
        (sheet.headers.iter().map(|h| h.name.clone()).collect(), 0)
    } else if total_rows > 0 {
        ((0..cols).map(|c| sheet.cell(0, c).to_owned()).collect(), 1)
    } else {
        (Vec::new(), 0)
    };
    let start = data_start + query.offset;
    let end = start.saturating_add(limit).min(total_rows);
    let mut rows = Vec::with_capacity(end.saturating_sub(start));
    for r in start..end {
        rows.push((0..cols).map(|c| sheet.cell(r, c).to_owned()).collect());
    }
    Ok(TablePreviewResponse {
        sheets,
        active_sheet,
        headers,
        rows,
        truncated: end < total_rows || sheet.truncated,
        total_rows: total_rows.saturating_sub(data_start),
    })
}

/// 将 DOCX/EPUB 转换为 Markdown 供前端预览。
///
/// # Errors
///
/// 文件不支持或解析失败时返回错误。
pub fn doc_preview(state: &AppState, query: &RawQuery) -> Result<DocPreviewResponse, ApiError> {
    let (_info, path) = resolve_file(state, &query.host, &query.path)?;
    let lower = query.path.to_ascii_lowercase();
    let markdown = if lower.ends_with(".docx") {
        winc_preview::docx::load(&path)
            .map(|c| c.markdown)
            .map_err(|err| ApiError::internal(format!("解析文档失败：{err}")))?
    } else if lower.ends_with(".epub") {
        winc_preview::epub::load(&path)
            .map(|b| b.markdown)
            .map_err(|err| ApiError::internal(format!("解析文档失败：{err}")))?
    } else {
        return Err(ApiError::invalid("仅支持 docx 与 epub 文档预览"));
    };
    Ok(DocPreviewResponse { markdown })
}

/// 安全读取原始文件字节与 MIME 类型（供图片/SVG/PDF 预览）。
///
/// # Errors
///
/// 路径非法、越界或超过 25 MiB 上限时返回错误。
pub fn raw_file(state: &AppState, query: &RawQuery) -> Result<(Vec<u8>, &'static str), ApiError> {
    let (info, path) = resolve_file(state, &query.host, &query.path)?;
    let session = info.capture_session()?;
    let cancelled = || false;
    let mut version = None;
    let access = FileAccess {
        root: Some(&info.root_real_virtual),
        limit: MAX_RAW_BYTES,
        session: session.as_ref(),
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(30),
        cancelled: &cancelled,
    };
    let bytes = access
        .transfer_checked(&path, None, &mut version)
        .map_err(|err| ApiError::from_io(&err))?;
    let mime = mime_for(&query.path);
    Ok((bytes, mime))
}

/// 分页读取大文件指定行区间（只读流式预览）。
///
/// # Errors
///
/// 路径非法或读取失败时返回错误。
pub fn read_lines(state: &AppState, query: &LinesQuery) -> Result<LinesResponse, ApiError> {
    use std::io::{BufRead, BufReader};
    let (info, path) = resolve_file(state, &query.host, &query.path)?;
    let _session = info.capture_session()?;
    let meta = fs::metadata(&path).map_err(|err| ApiError::from_io(&err))?;
    let size = meta.len;
    let count = query.count.unwrap_or(DEFAULT_PAGE_LINES).clamp(1, 1000);
    let mut lines = Vec::with_capacity(count);
    let mut eof = true;
    if info.is_local() {
        let file = std::fs::File::open(&path).map_err(|err| ApiError::from_io(&err))?;
        let reader = BufReader::new(file);
        for (idx, line_res) in reader.lines().enumerate() {
            let line =
                line_res.map_err(|_| ApiError::invalid("文件不是有效的 UTF-8 文本或读取失败"))?;
            if idx < query.start {
                continue;
            }
            if lines.len() >= count {
                eof = false;
                break;
            }
            lines.push(line);
        }
    } else {
        if size > 32 * 1024 * 1024 {
            return Err(ApiError::too_large("远端文件超过 32 MiB 按行预览上限"));
        }
        let text = fs::read_to_string(&path)
            .map_err(|_| ApiError::invalid("文件不是有效的 UTF-8 文本或过大无法按行预览"))?;
        for (idx, line) in text.lines().enumerate() {
            if idx < query.start {
                continue;
            }
            if lines.len() >= count {
                eof = false;
                break;
            }
            lines.push(line.to_owned());
        }
    }
    Ok(LinesResponse {
        start: query.start,
        lines,
        eof,
        size,
    })
}

fn mime_for(path: &str) -> &'static str {
    let ext = path
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jpe" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}
