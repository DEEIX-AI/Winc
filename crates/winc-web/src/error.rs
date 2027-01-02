//! 统一错误类型与 HTTP 映射。

use std::io;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// 错误响应体中的数据。
#[derive(Debug, Clone, Serialize)]
pub struct ErrorInfo {
    /// 机器可读的错误码。
    pub code: &'static str,
    /// 给用户看的说明。
    pub message: String,
    /// 是否可以通过重试恢复。
    pub retryable: bool,
}

/// 错误响应信封。
#[derive(Debug, Clone, Serialize)]
pub struct ErrorEnvelope {
    /// 错误详情。
    pub error: ErrorInfo,
    /// 仅 `conflict` 时可能出现的当前磁盘态新版本 token。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// API 错误。
#[derive(Debug)]
pub struct ApiError {
    /// HTTP 状态码。
    pub status: StatusCode,
    /// 错误码。
    pub code: &'static str,
    /// 说明。
    pub message: String,
    /// 是否可重试。
    pub retryable: bool,
    /// 冲突时附带的新版本 token。
    pub version: Option<String>,
}

impl ApiError {
    /// 构造错误。
    pub fn new(
        status: StatusCode,
        code: &'static str,
        message: impl Into<String>,
        retryable: bool,
        version: Option<String>,
    ) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            retryable,
            version,
        }
    }

    /// 400 请求无效。
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "invalidRequest",
            message,
            false,
            None,
        )
    }

    /// 403 越权或不允许。
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message, false, None)
    }

    /// 401 未认证。
    pub fn unauthenticated() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "请先登录",
            false,
            None,
        )
    }

    /// 404 不存在。
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "notFound", message, false, None)
    }

    /// 409 冲突，附带当前磁盘态的新版本 token。
    pub fn conflict(version: Option<String>) -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "conflict",
            "文件已被外部修改",
            false,
            version,
        )
    }

    /// 409 目标已存在。
    pub fn exists(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "exists", message, false, None)
    }

    /// 409 版本 token 失效。
    pub fn stale_version() -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "staleVersion",
            "版本已失效，请重新加载文件",
            false,
            None,
        )
    }

    /// 409 目录非空。
    pub fn not_empty(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "notEmpty", message, false, None)
    }

    /// 413 内容过大。
    pub fn too_large(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "tooLarge",
            message,
            false,
            None,
        )
    }

    /// 429 触发限速。
    pub fn rate_limited(retry_after_secs: u64) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rateLimited",
            format!("尝试过于频繁，请在 {retry_after_secs} 秒后重试"),
            true,
            None,
        )
    }

    /// 503 主机未连接。
    pub fn not_connected(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "notConnected",
            message,
            true,
            None,
        )
    }

    /// 500 内部错误。
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            message,
            false,
            None,
        )
    }

    /// 把 Winc 文件与连接层的 [`io::Error`] 映射为 API 错误。
    pub fn from_io(error: &io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::not_found("路径不存在"),
            io::ErrorKind::PermissionDenied => {
                Self::forbidden("没有权限访问该路径（或路径被策略禁止）")
            }
            io::ErrorKind::AlreadyExists => Self::new(
                StatusCode::CONFLICT,
                "conflict",
                "目标已存在或已被外部修改",
                false,
                None,
            ),
            io::ErrorKind::FileTooLarge => Self::too_large("文件超过大小上限"),
            io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => {
                Self::invalid(format!("请求无效：{error}"))
            }
            io::ErrorKind::TimedOut => Self::new(
                StatusCode::GATEWAY_TIMEOUT,
                "timeout",
                "远端操作超时",
                true,
                None,
            ),
            io::ErrorKind::Interrupted => Self::new(
                StatusCode::REQUEST_TIMEOUT,
                "cancelled",
                "操作已取消",
                true,
                None,
            ),
            io::ErrorKind::NotConnected
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::WouldBlock => Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "notConnected",
                "远端连接已断开或尚未连接",
                true,
                None,
            ),
            _ => Self::internal(format!("内部错误：{error}")),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for ApiError {}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if self.status.is_server_error() {
            tracing::error!(code = self.code, message = %self.message, "request failed");
        }
        let body = ErrorEnvelope {
            error: ErrorInfo {
                code: self.code,
                message: self.message,
                retryable: self.retryable,
            },
            version: self.version,
        };
        (self.status, Json(body)).into_response()
    }
}
