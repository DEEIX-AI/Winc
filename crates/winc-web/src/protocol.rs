//! 前后端共享的 HTTP JSON 类型（字段统一 camelCase）。

use serde::{Deserialize, Serialize};

/// 登录请求。
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    /// 登录密码。
    pub password: String,
}

/// 登录响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    /// 当前用户。
    pub user: String,
    /// 写请求要带的 CSRF token。
    pub csrf_token: String,
    /// 认证方式：`password` 或 `none`。
    pub auth: &'static str,
}

/// `/api/me` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeResponse {
    /// 当前用户。
    pub user: String,
    /// 网关版本。
    pub version: String,
    /// 写请求要带的 CSRF token。
    pub csrf_token: String,
    /// 认证方式：`password` 或 `none`。
    pub auth: &'static str,
}

/// 主机信息。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInfo {
    /// 主机 id。
    pub id: String,
    /// 显示名称。
    pub label: String,
    /// 远端根目录（配置写法）。
    pub root: String,
    /// 连接状态：`disconnected`、`connecting`、`connected`、`error`。
    pub state: String,
    /// 连接停滞标记。
    pub stalled: bool,
    /// 连接失败原因或补充说明。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// 已连接时为远端根目录真实路径（用于 LSP file URI 等），未连接时省略。
    #[serde(rename = "rootReal", skip_serializing_if = "Option::is_none")]
    pub root_real: Option<String>,
    /// 配置中为该主机启用的 LSP 语言 id 列表。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lsp: Vec<String>,
    /// 已建立的端口转发。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<ForwardInfo>,
}

/// 触发连接后的响应。
#[derive(Debug, Serialize)]
pub struct StateResponse {
    /// 当前状态。
    pub state: String,
}

/// 目录列表查询参数。
#[derive(Debug, Deserialize)]
pub struct ListQuery {
    /// 主机 id。
    pub host: String,
    /// 相对根目录的路径，默认根目录。
    #[serde(default)]
    pub path: String,
}

/// 读取文件查询参数。
#[derive(Debug, Deserialize)]
pub struct ReadQuery {
    /// 主机 id。
    pub host: String,
    /// 相对根目录的路径。
    pub path: String,
}

/// 目录项。
#[derive(Debug, Clone, Serialize)]
pub struct ListEntry {
    /// 名称（UTF-8；无法解码时为替换后的文本）。
    pub name: String,
    /// 种类：`file`、`dir`、`symlink`、`other`。
    pub kind: &'static str,
    /// 名称无法按 UTF-8 解码时为 `true`，对应条目不可操作。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unrepresentable: Option<bool>,
}

/// 目录列表响应。
#[derive(Debug, Serialize)]
pub struct ListResponse {
    /// 请求的相对路径。
    pub path: String,
    /// 条目。
    pub entries: Vec<ListEntry>,
    /// 是否因超过条数上限被截断。
    pub truncated: bool,
}

/// 读取文件响应。
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ReadResponse {
    /// 可编辑的文本文件。
    #[serde(rename_all = "camelCase")]
    Text {
        /// 文本内容（CRLF 已归一为 LF，BOM 已去除）。
        content: String,
        /// 本次读取对应的版本 token。
        version: String,
        /// 换行风格：`lf`、`crlf`、`mixed`。
        eol: &'static str,
        /// 是否有 UTF-8 BOM。
        bom: bool,
        /// 文件字节数。
        size: u64,
    },
    /// 二进制或无法按 UTF-8 解码的文件。
    Binary {
        /// 文件字节数。
        size: u64,
    },
    /// 超过大小上限的文件。
    #[serde(rename = "tooLarge")]
    TooLarge {
        /// 文件字节数。
        size: u64,
    },
}

/// 写入文件请求。
#[derive(Debug, Deserialize)]
pub struct WriteRequest {
    /// 主机 id。
    pub host: String,
    /// 相对根目录的路径。
    pub path: String,
    /// 要保存的完整文本。
    pub content: String,
    /// 打开文件时得到的版本 token；`null` 表示只允许新建。
    pub version: Option<String>,
}

/// 写入文件响应。
#[derive(Debug, Serialize)]
pub struct WriteResponse {
    /// 保存后的新版本 token。
    pub version: String,
}

/// 新建目录/新建文件请求。
#[derive(Debug, Deserialize)]
pub struct PathRequest {
    /// 主机 id。
    pub host: String,
    /// 相对根目录的路径。
    pub path: String,
}

/// 重命名请求。
#[derive(Debug, Deserialize)]
pub struct RenameRequest {
    /// 主机 id。
    pub host: String,
    /// 源路径。
    pub from: String,
    /// 目标路径。
    pub to: String,
    /// 目标已存在时是否允许覆盖。
    #[serde(default)]
    pub overwrite: bool,
}

/// 删除请求。
#[derive(Debug, Deserialize)]
pub struct DeleteRequest {
    /// 主机 id。
    pub host: String,
    /// 相对根目录的路径。
    pub path: String,
    /// 是否递归删除非空目录。
    #[serde(default)]
    pub recursive: bool,
}

/// 简单成功响应。
#[derive(Debug, Serialize)]
pub struct OkResponse {
    /// 恒为 `true`。
    pub ok: bool,
}

// ---------- 阶段 2/3：搜索、监视、终端、LSP、快速打开 ----------

/// 一条已建立的端口转发（显示用）。
#[derive(Debug, Clone, Serialize)]
pub struct ForwardInfo {
    /// 远端一侧的主机。
    pub host: String,
    /// 远端端口。
    pub port: u16,
    /// 网关本机回环端口。
    pub local: u16,
}

/// 快速打开的文件列表响应。
#[derive(Debug, Serialize)]
pub struct FilesResponse {
    /// 相对根目录的 UTF-8 路径，已排序。
    pub files: Vec<String>,
    /// 是否因超过 `max_quick_open_files` 按层截断。
    pub truncated: bool,
}

/// 创建终端会话请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalCreateRequest {
    /// 主机 id。
    pub host: String,
    /// 起始目录（相对根目录，默认根目录）。
    #[serde(default)]
    pub path: String,
    /// 列数。
    #[serde(default = "default_terminal_cols")]
    pub cols: u16,
    /// 行数。
    #[serde(default = "default_terminal_rows")]
    pub rows: u16,
    /// 可选启动 Shell（白名单：`bash`、`zsh`、`sh`、`python3`）。
    #[serde(default)]
    pub shell: Option<String>,
}

fn default_terminal_cols() -> u16 {
    80
}

fn default_terminal_rows() -> u16 {
    24
}

/// 创建终端会话响应。
#[derive(Debug, Serialize)]
pub struct TerminalCreateResponse {
    /// 一次性会话 id。
    pub id: String,
    /// 有效期（秒）。
    pub expires: u64,
}

/// 搜索查询（字段同 `winc_search::Query`，camelCase）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    /// 查找的文本；`regex` 为真时是正则。
    #[serde(default)]
    pub text: String,
    /// 是否区分大小写。
    #[serde(default)]
    pub case_sensitive: bool,
    /// 全字匹配。
    #[serde(default)]
    pub whole_word: bool,
    /// 正则匹配。
    #[serde(default)]
    pub regex: bool,
    /// 只搜索匹配的文件（逗号分隔 glob）。
    #[serde(default)]
    pub include: String,
    /// 排除匹配的文件（逗号分隔 glob）。
    #[serde(default)]
    pub exclude: String,
    /// 是否搜索被忽略的文件。
    #[serde(default)]
    pub include_ignored: bool,
    /// 每处匹配都必须含有的字面量。
    #[serde(default)]
    pub required: String,
}

/// `/ws`：`search.start` 消息。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchStartMessage {
    /// 请求/订阅标识。
    pub id: String,
    /// 主机 id。
    pub host: String,
    /// 查询条件。
    pub query: SearchQuery,
    /// 请求的匹配上限（服务端会再取较小值）。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `/ws`：`search.cancel` / `watch.stop` 等只有 id 的消息。
#[derive(Debug, Clone, Deserialize)]
pub struct IdMessage {
    /// 请求/订阅标识。
    pub id: String,
}

/// `/ws`：`watch.start` 消息。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchStartMessage {
    /// 订阅标识。
    pub id: String,
    /// 主机 id。
    pub host: String,
    /// 相对根目录的路径；v1 只支持空字符串（工作区根）。
    #[serde(default)]
    pub root: String,
    /// 是否递归监视；`false` 对应单层监视。
    #[serde(default = "default_true")]
    pub recursive: bool,
}

fn default_true() -> bool {
    true
}

/// 一条搜索匹配（`cols` 为 Unicode 标量偏移，`highlight` 为 `preview` 的 UTF-8 字节范围）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatchDto {
    /// 行号（从 0 起）。
    pub line: usize,
    /// `[start, end)` 字符偏移。
    pub cols: [usize; 2],
    /// 该行预览。
    pub preview: String,
    /// 预览中的高亮字节范围。
    pub highlight: [usize; 2],
}

/// 服务端发往浏览器的 `/ws` 消息。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum WsServerMessage {
    /// 一个文件的搜索结果。
    #[serde(rename = "search.result", rename_all = "camelCase")]
    SearchResult {
        /// 搜索标识。
        id: String,
        /// 相对根目录的文件路径。
        file: String,
        /// 匹配列表。
        matches: Vec<SearchMatchDto>,
        /// 是否有无法解码的字节。
        lossy: bool,
    },
    /// 搜索结束。
    #[serde(rename = "search.end", rename_all = "camelCase")]
    SearchEnd {
        /// 搜索标识。
        id: String,
        /// 是否触达上限或被文件大小限制截断。
        truncated: bool,
        /// 是否有行因正则回溯过多被放弃。
        gave_up: bool,
        /// 是否由取消触发。
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        cancelled: bool,
    },
    /// 搜索错误。
    #[serde(rename = "search.error", rename_all = "camelCase")]
    SearchError {
        /// 搜索标识。
        id: String,
        /// 错误码。
        code: &'static str,
        /// 说明。
        message: String,
        /// 是否可重试。
        retryable: bool,
    },
    /// 目录变化（已去抖合并）。
    #[serde(rename = "watch.change", rename_all = "camelCase")]
    WatchChange {
        /// 订阅标识。
        id: String,
        /// 发生变化或删除的路径。
        paths: Vec<String>,
        /// 其中新建/改名到达的路径。
        arrived: Vec<String>,
    },
    /// 通知丢失或出错，需要重新扫描。
    #[serde(rename = "watch.rescan")]
    WatchRescan {
        /// 订阅标识。
        id: String,
    },
    /// 监视警告（如监视数量不足）。
    #[serde(rename = "watch.warning", rename_all = "camelCase")]
    WatchWarning {
        /// 订阅标识。
        id: String,
        /// 警告码。
        code: &'static str,
        /// 说明。
        message: String,
    },
    /// 监视错误（如主机断开）。
    #[serde(rename = "watch.error", rename_all = "camelCase")]
    WatchError {
        /// 订阅标识。
        id: String,
        /// 错误码。
        code: &'static str,
        /// 说明。
        message: String,
        /// 是否可重试。
        retryable: bool,
    },
    /// 主机连接状态变化。
    #[serde(rename = "host.state")]
    HostState {
        /// 主机 id。
        host: String,
        /// 状态。
        state: String,
        /// 是否停滞。
        stalled: bool,
    },
    /// 通用协议错误（未知消息类型、解析失败等）。
    #[serde(rename = "error")]
    Error {
        /// 说明。
        message: String,
    },
}

/// 打开主机上的路径请求（目录成为工作区根；文件则以父目录为根并打开该文件）。
#[derive(Debug, Deserialize)]
pub struct OpenRequest {
    /// 绝对路径（本机支持 `~` 展开；远端主机为远端绝对路径）。
    pub path: String,
}

/// 打开路径响应。
#[derive(Debug, Serialize)]
pub struct OpenResponse {
    /// 更新后的主机信息（`root`/`rootReal` 为新根目录）。
    pub host: HostInfo,
    /// 当路径是文件时，返回相对于新根目录的文件路径。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}
