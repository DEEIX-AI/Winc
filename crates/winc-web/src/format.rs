//! 文档格式化：调用本机或环境中的标准格式化器（`rustfmt`、`gofmt`、`ruff`、`black`、`prettier`）。

use std::io::Write;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::error::ApiError;

/// `POST /api/format` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatRequest {
    /// 文件名（用于推断格式化器）。
    pub name: String,
    /// 待格式化的文本。
    pub content: String,
    /// 可选缩进宽度。
    #[serde(default)]
    pub tab_width: Option<usize>,
    /// 可选自定义工具名（白名单：`rustfmt`/`gofmt`/`ruff`/`black`/`prettier`/`jq`/`shfmt`/`clang-format`）。
    #[serde(default)]
    pub tool: Option<String>,
}

/// `POST /api/format` 响应。
#[derive(Debug, Serialize)]
pub struct FormatResponse {
    /// 格式化后的文本。
    pub content: String,
    /// 实际调用的工具名。
    pub tool: String,
}

const ALLOWED_TOOLS: &[&str] = &[
    "rustfmt",
    "gofmt",
    "ruff",
    "black",
    "prettier",
    "jq",
    "shfmt",
    "clang-format",
];

fn safe_filename(raw: &str) -> Result<&str, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err(ApiError::invalid("无效的文件名"));
    }
    Ok(trimmed)
}

fn args_for_tool(tool: &str, name: &str, tab_width: usize) -> Vec<String> {
    match tool {
        "rustfmt" => vec!["--emit".into(), "stdout".into()],
        "ruff" => vec!["format".into(), "--stdin-filename".into(), name.to_owned()],
        "black" => vec!["-q".into(), "-".into()],
        "prettier" => vec![
            "--stdin-filepath".into(),
            name.to_owned(),
            "--tab-width".into(),
            tab_width.to_string(),
        ],
        "jq" => vec![".".into()],
        _ => Vec::new(),
    }
}

fn pick_formatter(
    name: &str,
    tab_width: usize,
    override_tool: Option<&str>,
) -> Option<(String, Vec<String>)> {
    if let Some(t) = override_tool.map(str::trim).filter(|s| !s.is_empty()) {
        if !ALLOWED_TOOLS.contains(&t) {
            return None;
        }
        return Some((t.to_owned(), args_for_tool(t, name, tab_width)));
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    let tool = match ext.as_str() {
        "rs" => "rustfmt",
        "go" => "gofmt",
        "py" => "ruff",
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "json" | "jsonc" | "css"
        | "scss" | "html" | "md" | "yaml" | "yml" => "prettier",
        "sh" | "bash" => "shfmt",
        "c" | "cc" | "cpp" | "h" | "hpp" => "clang-format",
        _ => return None,
    };
    Some((tool.to_owned(), args_for_tool(tool, name, tab_width)))
}

/// 运行格式化器并返回格式化结果。
///
/// # Errors
///
/// 未找到对应工具或格式化失败时返回错误。
pub fn format_text(req: &FormatRequest) -> Result<FormatResponse, ApiError> {
    if req.content.len() > 2 * 1024 * 1024 {
        return Err(ApiError::too_large("超过 2 MiB 格式化上限"));
    }
    let safe_name = safe_filename(&req.name)?;
    let width = req.tab_width.unwrap_or(4).clamp(1, 16);
    let Some((tool, args)) = pick_formatter(safe_name, width, req.tool.as_deref()) else {
        return Err(ApiError::invalid(
            "当前文件类型暂无内置格式化规则或工具不在白名单内",
        ));
    };
    let mut cmd = Command::new(&tool);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|err| ApiError::not_found(format!("未找到格式化工具 {tool}：{err}")))?;
    let input_bytes = req.content.as_bytes().to_vec();
    let writer_handle = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input_bytes);
        })
    });
    let output = child
        .wait_with_output()
        .map_err(|err| ApiError::internal(format!("执行 {tool} 失败：{err}")))?;
    if let Some(handle) = writer_handle {
        let _ = handle.join();
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ApiError::internal(format!(
            "{tool} 执行失败：{}",
            stderr.trim()
        )));
    }
    let content = String::from_utf8(output.stdout)
        .map_err(|_| ApiError::internal(format!("{tool} 输出非 UTF-8")))?;
    Ok(FormatResponse { content, tool })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_validation_rejects_flags_and_paths() {
        assert_eq!(safe_filename("main.py").unwrap(), "main.py");
        assert!(safe_filename("").is_err());
        assert!(safe_filename("--config").is_err());
        assert!(safe_filename("../main.py").is_err());
        assert!(safe_filename("dir/main.py").is_err());
        assert!(safe_filename("a\\b.py").is_err());
    }
}
