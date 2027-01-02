//! Git 后端：直接复用无界面 `winc-editor::git`、`winc-core::graph` 与 `winc-core::diff`。
//!
//! 同时支持本机 `local` 主机与 SSH 远端主机（`winc-backend` 虚拟路径透明路由）。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use winc_core::diff::{inline_changes, line_hunks_with};
use winc_core::graph::{Graph, GraphRow, Segment};
use winc_editor::git::{
    BranchScope, Change, Commit, CommitFile, CommitOptions, Git, Head, LogQuery, Ref,
    UntrackedLines, find_repositories, is_commit_hash,
};
use winc_editor::shell::{Cancel, Shell};

use crate::error::ApiError;
use crate::paths::{self, ResolveKind};
use crate::remote::ConnectionInfo;
use crate::state::AppState;

/// 单次日志接口最大批量。
const MAX_LOG_LIMIT: usize = 5000;
/// 差异文本单侧最大字节数（2 MiB）。
const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;
/// 跳过的前导提交 + 当批最大扫描数上限（防止无限内存）。
const MAX_LOG_SCAN: usize = 50_000;

/// 共享的 Git 客户端包装（懒加载登录 shell 与 `git` 程序）。
pub struct GitService {
    shell: Shell,
    client: Mutex<Option<Git>>,
}

impl Default for GitService {
    fn default() -> Self {
        Self {
            shell: Shell::default(),
            client: Mutex::new(None),
        }
    }
}

impl GitService {
    /// 获取或初始化共享的 [`Git`] 实例。
    ///
    /// # Errors
    ///
    /// 未安装 `git` 时返回 503/500 错误。
    pub fn client(&self) -> Result<Git, ApiError> {
        let mut guard = self.client.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(git) = guard.as_ref() {
            return Ok(git.clone());
        }
        let git = Git::find(&self.shell)
            .map_err(|err| ApiError::internal(format!("Git 不可用：{err}")))?;
        *guard = Some(git.clone());
        Ok(git)
    }

    /// 标记信任某个仓库指纹。
    ///
    /// # Errors
    ///
    /// Git 不可用时返回错误。
    pub fn trust(&self, root: &Path, fingerprint: u64) -> Result<(), ApiError> {
        let git = self.client()?;
        git.trust(root, fingerprint);
        Ok(())
    }
}

fn change_str(change: Change) -> &'static str {
    match change {
        Change::Modified => "modified",
        Change::Added => "added",
        Change::Deleted => "deleted",
        Change::Renamed => "renamed",
        Change::Untracked => "untracked",
        Change::Conflicted => "conflicted",
    }
}

fn rel_string(path: &Path, root: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(root) {
        return rel.to_string_lossy().replace('\\', "/");
    }
    winc_backend::relative_lossy(path, root)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
        .replace('\\', "/")
}

fn repo_root_for(
    state: &AppState,
    host: &str,
    repo_rel: Option<&str>,
) -> Result<(ConnectionInfo, PathBuf), ApiError> {
    let info = state.hosts.connection_info(host)?;
    let _session = info.capture_session()?;
    let rel = repo_rel.unwrap_or("").trim_matches('/');
    if !rel.is_empty() {
        paths::validate_rel(rel, true)?;
        if paths::touches_git(rel.as_bytes()) {
            return Err(ApiError::forbidden("不能直接访问 .git 目录"));
        }
    }
    let wire = paths::join_wire(&info.root_real, rel);
    let resolved = paths::resolve_in(&info, &wire)?;
    if resolved.kind != ResolveKind::Dir {
        return Err(ApiError::not_found("仓库目录不存在"));
    }
    if paths::rel_under(&resolved.path, &info.root_real).is_none() {
        return Err(ApiError::forbidden("仓库目录越出工作区根目录"));
    }
    let vpath = info.path_for_wire(&resolved.path);
    Ok((info, vpath))
}

fn resolve_repo_and_file(
    info: &ConnectionInfo,
    repo_root: &Path,
    file_rel: &str,
) -> Result<PathBuf, ApiError> {
    paths::validate_rel(file_rel, false)?;
    if paths::touches_git(file_rel.as_bytes()) {
        return Err(ApiError::forbidden("不允许操作 .git 路径"));
    }
    let ws_root = info.path_for_wire(&info.root_real);
    let repo_rel = repo_root
        .strip_prefix(&ws_root)
        .ok()
        .and_then(|p| p.to_str())
        .unwrap_or("")
        .trim_matches('/');
    let full_rel = if repo_rel.is_empty() {
        file_rel.to_owned()
    } else {
        format!("{repo_rel}/{file_rel}")
    };
    let wire = paths::join_wire(&info.root_real, &full_rel);
    let resolved = paths::resolve_in(info, &wire)?;
    if paths::rel_under(&resolved.path, &info.root_real).is_none() {
        return Err(ApiError::forbidden("路径超出工作区根目录"));
    }
    Ok(info.path_for_wire(&resolved.path))
}

fn find_primary_repo(
    state: &AppState,
    host: &str,
    repo_rel: Option<&str>,
) -> Result<(ConnectionInfo, PathBuf), ApiError> {
    if let Some(rel) = repo_rel.filter(|s| !s.is_empty()) {
        return repo_root_for(state, host, Some(rel));
    }
    let info = state.hosts.connection_info(host)?;
    let _session = info.capture_session()?;
    let ws_root = info.path_for_wire(&info.root_real);
    let repos = find_repositories(&ws_root);
    if let Some(first) = repos.into_iter().next() {
        Ok((info, first))
    } else {
        Err(ApiError::not_found("当前工作区不是 Git 仓库"))
    }
}

fn git_root_name(root: &Path) -> String {
    root.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned())
}

// ---------- DTO ----------

/// 工作区内的仓库条目。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRepoInfoDto {
    /// 仓库根目录（服务端路径或虚拟路径显示名）。
    pub root: String,
    /// 仓库名称。
    pub name: String,
    /// 相对于工作区根目录的路径（当前工作区本身为空字符串）。
    pub rel: String,
    /// 是否就是当前工作区根目录。
    pub is_current: bool,
    /// 是否已受信任。
    pub trusted: bool,
    /// 未受信任时检测到的风险项。
    pub risks: Vec<String>,
    /// 风险指纹（字符串避免 JS 精度丢失）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
}

/// 仓库列表响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitReposResponse {
    /// 工作区发现的全部仓库。
    pub repos: Vec<GitRepoInfoDto>,
}

/// 状态条目。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusEntryDto {
    /// 完整路径字符串。
    pub path: String,
    /// 相对仓库根路径。
    pub rel: String,
    /// 改名前的相对路径。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// 已暂存状态。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staged: Option<&'static str>,
    /// 未暂存状态。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unstaged: Option<&'static str>,
    /// 文件树显示状态。
    pub shown: &'static str,
    /// 状态单字母。
    pub letter: String,
    /// 是否为未跟踪目录。
    pub is_dir: bool,
    /// 是否为子模块。
    pub is_submodule: bool,
    /// 新增行数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<usize>,
    /// 删除行数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<usize>,
}

/// 最近一次提交简要信息。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastCommitDto {
    /// 提交号。
    pub oid: String,
    /// 首行说明。
    pub subject: String,
    /// 本地时间。
    pub local: String,
}

/// `GET /api/git/status` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusResponse {
    /// 仓库相对工作区的路径。
    pub repo_root: String,
    /// 当前分支名（非分离 HEAD 时）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_branch: Option<String>,
    /// 分离 HEAD 时的短提交号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_detached: Option<String>,
    /// 当前 HEAD 完整提交号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_oid: Option<String>,
    /// 领先上游提交数。
    pub ahead: u32,
    /// 落后上游提交数。
    pub behind: u32,
    /// 当前生效的 user.email。
    pub user_email: String,
    /// 正在进行中的冲突操作（合并/变基/拣选/还原）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    /// 变更条目。
    pub entries: Vec<GitStatusEntryDto>,
    /// 文件及各级目录相对工作区根的聚合状态。
    pub decorations: BTreeMap<String, &'static str>,
    /// 被忽略的相对工作区路径列表。
    pub ignored: Vec<String>,
    /// 是否截断。
    pub truncated: bool,
    /// 是否存在未信任的危险配置。
    pub untrusted: bool,
    /// 风险说明。
    pub risks: Vec<String>,
    /// 风险指纹。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// 远程仓库名列表。
    pub remotes: Vec<String>,
    /// 最近一次提交。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_commit: Option<LastCommitDto>,
}

/// 分支条目。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchDto {
    /// 分支名（远程含 `origin/`）。
    pub name: String,
    /// 完整引用名。
    pub full_ref: String,
    /// 是否远程分支。
    pub remote: bool,
    /// 是否当前检出分支。
    pub current: bool,
    /// 上游分支名。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    /// 上游是否已删除。
    pub gone: bool,
    /// 目标提交号。
    pub oid: String,
    /// 提交时间（Unix 秒）。
    pub time: i64,
    /// 本地时间。
    pub local: String,
    /// 领先数。
    pub ahead: u16,
    /// 落后数。
    pub behind: u16,
}

/// 储藏条目。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStashDto {
    /// 名称（如 `stash@{0}`）。
    pub name: String,
    /// 对象号。
    pub oid: String,
    /// 时间（Unix 秒）。
    pub time: i64,
    /// 本地时间。
    pub local: String,
    /// 说明。
    pub message: String,
}

/// 工作树条目。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktreeDto {
    /// 目录名（或路径尾段）。
    pub name: String,
    /// 完整路径。
    pub path: String,
    /// 签出的分支名（游离时为空）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// 游离时的短提交号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detached: Option<String>,
    /// 是否当前工作区打开的工作树。
    pub current: bool,
    /// 是否主工作树。
    pub main: bool,
    /// 是否已锁定。
    pub locked: bool,
    /// 目录是否已缺失。
    pub prunable: bool,
}

/// `GET /api/git/branches` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchesResponse {
    /// 分支列表。
    pub branches: Vec<GitBranchDto>,
    /// 标签列表。
    pub tags: Vec<String>,
    /// 远程名列表。
    pub remotes: Vec<String>,
    /// 储藏列表。
    pub stashes: Vec<GitStashDto>,
    /// 工作树列表。
    pub worktrees: Vec<GitWorktreeDto>,
}

/// 提交上的引用徽章。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRefBadgeDto {
    /// 种类：`head`/`detached`/`branch`/`remote`/`tag`。
    pub kind: &'static str,
    /// 显示名。
    pub name: String,
    /// 若与同名远程分支合并，记录远程名（如 `origin`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged_remote: Option<String>,
}

/// 提交图的一段线。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSegmentDto {
    /// 起点车道。
    pub from: usize,
    /// 终点车道。
    pub to: usize,
    /// 颜色编号（0..COLORS）。
    pub color: u8,
    /// 线条编号。
    pub line: u32,
    /// 是否跨越了被筛选省略的提交。
    pub skips: bool,
}

/// 单行提交图数据。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRowDto {
    /// 提交节点所在车道。
    pub lane: usize,
    /// 节点颜色编号。
    pub color: u8,
    /// 节点线条编号。
    pub line: u32,
    /// 上半行线段。
    pub up: Vec<GraphSegmentDto>,
    /// 下半行线段。
    pub down: Vec<GraphSegmentDto>,
    /// 这一行使用的最大车道宽度。
    pub width: usize,
}

/// 单条提交。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitDto {
    /// 完整提交号。
    pub oid: String,
    /// 7 位短提交号。
    pub short_oid: String,
    /// 父提交列表。
    pub parents: Vec<String>,
    /// 作者名。
    pub author: String,
    /// 作者邮箱。
    pub email: String,
    /// 作者时间（Unix 秒）。
    pub time: i64,
    /// 本地时间。
    pub local: String,
    /// 提交者时间（Unix 秒）。
    pub committed: i64,
    /// 提交者本地时间。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub committed_local: Option<String>,
    /// 合并后的引用徽章。
    pub refs: Vec<GitRefBadgeDto>,
    /// 首行说明。
    pub subject: String,
    /// 是否为 HEAD。
    pub is_head: bool,
    /// 泳道图行数据（无图模式时省略）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph: Option<GraphRowDto>,
}

/// `POST /api/git/log` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitLogRequest {
    /// 主机 id。
    pub host: String,
    /// 可选：子仓库相对工作区的路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 筛选文本或提交号。
    #[serde(default)]
    pub text: Option<String>,
    /// 分支筛选列表。
    #[serde(default)]
    pub branches: Vec<String>,
    /// 分支范围：`all`、`local`、`remote`。
    #[serde(default)]
    pub branch_scope: Option<String>,
    /// 作者筛选列表。
    #[serde(default)]
    pub authors: Vec<String>,
    /// 最近几天。
    #[serde(default)]
    pub since_days: Option<u32>,
    /// 路径规格筛选。
    #[serde(default)]
    pub paths: Vec<String>,
    /// 单文件历史路径（相对仓库根）。
    #[serde(default)]
    pub file_path: Option<String>,
    /// 仅第一父提交。
    #[serde(default)]
    pub first_parent: bool,
    /// 是否固定主干泳道在车道 0。
    #[serde(default = "default_true")]
    pub pin_trunk: bool,
    /// 跳过条数。
    #[serde(default)]
    pub skip: usize,
    /// 本批条数（默认 500）。
    #[serde(default)]
    pub limit: Option<usize>,
}

fn default_true() -> bool {
    true
}

/// `POST /api/git/log` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitLogResponse {
    /// 本批提交。
    pub commits: Vec<GitCommitDto>,
    /// 是否已全部读取完成。
    pub complete: bool,
    /// 截止当前批的累计条数。
    pub total_loaded: usize,
    /// 是否还有更多提交。
    pub has_more: bool,
    /// 是否为无图模式（如单文件历史）。
    pub graphless: bool,
    /// 固定的主干尖端提交号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trunk_oid: Option<String>,
    /// 仓库显示名。
    pub repo_name: String,
}

/// 提交变更文件 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitFileDto {
    /// 完整路径。
    pub path: String,
    /// 相对仓库根路径。
    pub rel: String,
    /// 改名前的相对路径。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// 变更类型。
    pub change: &'static str,
    /// 新增行数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<usize>,
    /// 删除行数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<usize>,
    /// 是否二进制文件。
    pub binary: bool,
}

/// `GET /api/git/commit` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitDetailsResponse {
    /// 完整提交号。
    pub oid: String,
    /// 短提交号。
    pub short_oid: String,
    /// 父提交列表。
    pub parents: Vec<String>,
    /// 作者名。
    pub author: String,
    /// 作者邮箱。
    pub email: String,
    /// 本地时间。
    pub local: String,
    /// 完整提交信息。
    pub message: String,
    /// 仓库显示名。
    pub repo_name: String,
    /// 变更文件列表。
    pub files: Vec<GitCommitFileDto>,
    /// 包含该提交的分支。
    pub branches: Vec<String>,
    /// 总新增行数。
    pub total_added: usize,
    /// 总删除行数。
    pub total_removed: usize,
}

/// 差异块 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunkDto {
    /// 旧侧起始行（0 基，含）。
    pub old_start: usize,
    /// 旧侧结束行（0 基，不含）。
    pub old_end: usize,
    /// 新侧起始行（0 基，含）。
    pub new_start: usize,
    /// 新侧结束行（0 基，不含）。
    pub new_end: usize,
    /// 种类：`added`、`deleted`、`modified`。
    pub kind: &'static str,
    /// 旧侧词级改动字符区间（相对 hunk 文本）。
    pub old_inline: Vec<[usize; 2]>,
    /// 新侧词级改动字符区间（相对 hunk 文本）。
    pub new_inline: Vec<[usize; 2]>,
}

/// `GET /api/git/diff` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffResponse {
    /// 左侧标题。
    pub left_title: String,
    /// 右侧标题。
    pub right_title: String,
    /// 左侧内容。
    pub left_content: String,
    /// 右侧内容。
    pub right_content: String,
    /// 左侧是否二进制。
    pub left_binary: bool,
    /// 右侧是否二进制。
    pub right_binary: bool,
    /// 行与词级差异块。
    pub hunks: Vec<DiffHunkDto>,
    /// 新增行数。
    pub added: usize,
    /// 删除行数。
    pub removed: usize,
    /// 右侧是否工作区可编辑。
    pub editable_right: bool,
    /// 相对工作区文件路径。
    pub path: String,
}

/// 通用 Git 写操作响应。
#[derive(Debug, Serialize)]
pub struct GitActionResponse {
    /// 是否成功。
    pub ok: bool,
    /// 提示输出。
    pub message: String,
}

/// 逐行追溯单行条目。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameCommitDto {
    /// 提交号。
    pub oid: String,
    /// 短提交号。
    pub short_oid: String,
    /// 作者。
    pub author: String,
    /// 时间。
    pub local: String,
    /// 摘要。
    pub summary: String,
}

/// `GET /api/git/blame` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBlameResponse {
    /// 提交表。
    pub commits: Vec<BlameCommitDto>,
    /// 每行对应的 `commits` 下标（0 基）。
    pub lines: Vec<u32>,
}

/// 筛选作者与路径候选响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFiltersResponse {
    /// 作者候选（含邮箱）。
    pub authors: Vec<String>,
    /// 路径候选（截断至前 1000 条）。
    pub paths: Vec<String>,
}

// ---------- 请求参数 ----------

/// 基础仓库查询参数。
#[derive(Debug, Deserialize)]
pub struct RepoQuery {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
}

/// 提交详情查询参数。
#[derive(Debug, Deserialize)]
pub struct CommitQuery {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 提交号。
    pub oid: String,
    /// 可选父提交号。
    #[serde(default)]
    pub parent: Option<String>,
}

/// 差异查询参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffQuery {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 模式：`worktree`、`staged`、`unstaged`、`commit`、`range`。
    #[serde(default = "default_diff_mode")]
    pub mode: String,
    /// 文件相对仓库根路径。
    pub path: String,
    /// 可选旧路径（改名时）。
    #[serde(default)]
    pub from: Option<String>,
    /// 左侧提交/引用。
    #[serde(default)]
    pub left: Option<String>,
    /// 右侧提交/引用。
    #[serde(default)]
    pub right: Option<String>,
}

fn default_diff_mode() -> String {
    "worktree".to_owned()
}

/// Blame 查询参数。
#[derive(Debug, Deserialize)]
pub struct BlameQuery {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 文件相对仓库根路径。
    pub path: String,
    /// 可选提交号。
    #[serde(default)]
    pub rev: Option<String>,
}

/// 信任仓库请求。
#[derive(Debug, Deserialize)]
pub struct TrustRequest {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 风险指纹（十进制字符串）。
    pub fingerprint: String,
}

/// 路径批量写操作（stage/unstage/discard）。
#[derive(Debug, Deserialize)]
pub struct PathsActionRequest {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 文件相对仓库根路径列表。
    pub paths: Vec<String>,
}

/// 提交请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitRequest {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 提交信息。
    pub message: String,
    /// 是否修改上一次提交。
    #[serde(default)]
    pub amend: bool,
    /// 是否签署。
    #[serde(default)]
    pub sign_off: bool,
    /// 是否跳过钩子。
    #[serde(default)]
    pub no_verify: bool,
}

/// 分支操作请求（checkout/create/delete/merge/rebase/cherry-pick）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefActionRequest {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 目标分支名/引用/提交号。
    pub name: String,
    /// 创建分支时的起点。
    #[serde(default)]
    pub base: Option<String>,
    /// 删除分支时是否强制。
    #[serde(default)]
    pub force: bool,
}

/// 同步操作请求（fetch/pull/push/sync）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    /// 主机 id。
    pub host: String,
    /// 子仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 操作：`fetch`、`pull`、`push`、`sync`。
    pub op: String,
    /// 是否 rebase 拉取。
    #[serde(default)]
    pub rebase: Option<bool>,
}

// ---------- 实现 ----------

fn seg_to_dto(s: Segment) -> GraphSegmentDto {
    GraphSegmentDto {
        from: s.from,
        to: s.to,
        color: s.color,
        line: s.line,
        skips: s.skips,
    }
}

fn graph_row_to_dto(row: GraphRow) -> GraphRowDto {
    GraphRowDto {
        lane: row.lane,
        color: row.color,
        line: row.line,
        up: row.up.into_iter().map(seg_to_dto).collect(),
        down: row.down.into_iter().map(seg_to_dto).collect(),
        width: row.width,
    }
}

fn ref_badges(commit: &Commit) -> Vec<GitRefBadgeDto> {
    commit
        .labels()
        .into_iter()
        .map(|(r, remote)| {
            let (kind, name) = match r {
                Ref::Head(n) => ("head", n.clone()),
                Ref::Detached => ("detached", "HEAD".to_owned()),
                Ref::Branch(n) => ("branch", n.clone()),
                Ref::Remote(n) => ("remote", n.clone()),
                Ref::Tag(n) => ("tag", n.clone()),
            };
            GitRefBadgeDto {
                kind,
                name,
                merged_remote: remote.map(str::to_owned),
            }
        })
        .collect()
}

fn short_oid(oid: &str) -> String {
    oid.chars().take(7).collect()
}

fn commit_to_dto(commit: &Commit, graph: Option<GraphRow>) -> GitCommitDto {
    GitCommitDto {
        short_oid: short_oid(&commit.oid),
        is_head: commit.is_head(),
        refs: ref_badges(commit),
        oid: commit.oid.clone(),
        parents: commit.parents.clone(),
        author: commit.author.clone(),
        email: commit.email.clone(),
        time: commit.time,
        local: commit.local.clone(),
        committed: commit.committed,
        committed_local: commit.committed_local.clone(),
        subject: commit.subject.clone(),
        graph: graph.map(graph_row_to_dto),
    }
}

fn decode_diff_bytes(bytes: Option<Vec<u8>>) -> (String, bool) {
    let Some(bytes) = bytes else {
        return (String::new(), false);
    };
    if bytes.len() > MAX_DIFF_BYTES {
        let truncated = String::from_utf8_lossy(&bytes[..MAX_DIFF_BYTES]).into_owned();
        return (truncated, false);
    }
    if bytes.contains(&0) {
        return (String::new(), true);
    }
    match String::from_utf8(bytes) {
        Ok(text) => (text.replace("\r\n", "\n"), false),
        Err(err) => {
            let raw = err.into_bytes();
            let sample = &raw[..raw.len().min(4096)];
            if sample.iter().filter(|&&b| b < 0x09).count() > sample.len() / 8 {
                (String::new(), true)
            } else {
                (String::from_utf8_lossy(&raw).replace("\r\n", "\n"), false)
            }
        }
    }
}

fn join_lines(lines: &[&str], start: usize, end: usize) -> String {
    lines[start..end].join("\n")
}

/// 列出工作区内的 Git 仓库。
///
/// # Errors
///
/// 主机未连接或路径非法时返回错误。
pub fn repos(state: &AppState, host: &str) -> Result<GitReposResponse, ApiError> {
    let info = state.hosts.connection_info(host)?;
    let _session = info.capture_session()?;
    let ws_root = info.path_for_wire(&info.root_real);
    let found = find_repositories(&ws_root);
    let git = state.git.client().ok();
    let mut out = Vec::new();
    for repo in found {
        let rel = rel_string(&repo, &ws_root);
        let is_current = rel.is_empty();
        let (trusted, risks, fingerprint) = match &git {
            Some(g) => match g.untrusted(&repo) {
                Some(r) => (false, r.items.clone(), Some(r.fingerprint.to_string())),
                None => (true, Vec::new(), None),
            },
            None => (true, Vec::new(), None),
        };
        out.push(GitRepoInfoDto {
            root: rel.clone(),
            name: git_root_name(&repo),
            rel,
            is_current,
            trusted,
            risks,
            fingerprint,
        });
    }
    Ok(GitReposResponse { repos: out })
}

/// 读取仓库状态、文件树装饰与忽略规则。
///
/// # Errors
///
/// 工作区不是仓库或 Git 运行失败时返回错误。
pub fn status(
    state: &AppState,
    host: &str,
    repo_rel: Option<&str>,
) -> Result<GitStatusResponse, ApiError> {
    let (info, repo_root) = find_primary_repo(state, host, repo_rel)?;
    let ws_root = info.path_for_wire(&info.root_real);
    let git = state.git.client()?;
    let cancel = Cancel::default();
    let status = git
        .status(&repo_root, &cancel)
        .map_err(|err| ApiError::internal(format!("git status 失败：{err}")))?;
    let counts = git.line_counts(&repo_root, &status, &UntrackedLines::default(), &cancel);
    let remotes = git.remotes(&repo_root, &cancel).unwrap_or_default();
    let untrusted_info = git.untrusted(&repo_root);

    let (head_branch, head_detached) = match &status.head {
        Some(Head::Branch(name)) => (Some(name.clone()), None),
        Some(Head::Detached(short)) => (None, Some(short.clone())),
        None => (None, None),
    };

    let entries = status
        .entries
        .iter()
        .map(|entry| {
            let line = counts.whole_of(entry);
            GitStatusEntryDto {
                path: rel_string(&entry.path, &ws_root),
                rel: rel_string(&entry.path, &repo_root),
                from: entry.from.as_ref().map(|p| rel_string(p, &repo_root)),
                staged: entry.staged.map(change_str),
                unstaged: entry.unstaged.map(change_str),
                shown: change_str(entry.shown()),
                letter: entry.shown().letter().to_string(),
                is_dir: entry.is_dir,
                is_submodule: entry.is_submodule,
                added: line.map(|l| l.0),
                removed: line.map(|l| l.1),
            }
        })
        .collect();

    let mut decorations = BTreeMap::new();
    for (p, c) in status.decorations(&repo_root) {
        let key = rel_string(&p, &ws_root);
        if !key.is_empty() {
            decorations.insert(key, change_str(c));
        }
    }
    let ignored = status
        .ignored
        .iter()
        .map(|p| rel_string(p, &ws_root))
        .filter(|s| !s.is_empty())
        .collect();

    let last_commit = status.oid.as_ref().and_then(|oid| {
        let msg = git.commit_message(&repo_root, oid, &cancel).ok()?;
        let subject = msg.lines().next().unwrap_or("").to_owned();
        Some(LastCommitDto {
            oid: oid.clone(),
            subject,
            local: String::new(),
        })
    });

    Ok(GitStatusResponse {
        repo_root: rel_string(&repo_root, &ws_root),
        head_branch,
        head_detached,
        head_oid: status.oid,
        ahead: status.ahead,
        behind: status.behind,
        user_email: status.user_email,
        operation: status.operation.map(|op| op.label().to_owned()),
        entries,
        decorations,
        ignored,
        truncated: status.truncated,
        untrusted: untrusted_info.is_some(),
        risks: untrusted_info
            .as_ref()
            .map(|r| r.items.clone())
            .unwrap_or_default(),
        fingerprint: untrusted_info.as_ref().map(|r| r.fingerprint.to_string()),
        remotes,
        last_commit,
    })
}

/// 读取分支、标签、远程与储藏列表。
///
/// # Errors
///
/// Git 运行失败时返回错误。
pub fn branches(
    state: &AppState,
    host: &str,
    repo_rel: Option<&str>,
) -> Result<GitBranchesResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, host, repo_rel)?;
    let git = state.git.client()?;
    let cancel = Cancel::default();
    let branches = git
        .branches(&repo_root, &cancel)
        .map_err(|err| ApiError::internal(format!("git branches 失败：{err}")))?
        .into_iter()
        .map(|b| GitBranchDto {
            full_ref: b.full_ref(),
            name: b.name,
            remote: b.remote,
            current: b.current,
            upstream: b.upstream,
            gone: b.gone,
            oid: b.oid,
            time: b.time,
            local: b.local,
            ahead: b.ahead,
            behind: b.behind,
        })
        .collect();
    let tags = git.tags(&repo_root, &cancel).unwrap_or_default();
    let remotes = git.remotes(&repo_root, &cancel).unwrap_or_default();
    let stashes = git
        .stashes(&repo_root, &cancel)
        .unwrap_or_default()
        .into_iter()
        .map(|s| GitStashDto {
            name: s.name,
            oid: s.oid,
            time: s.time,
            local: s.local,
            message: s.message,
        })
        .collect();
    let worktrees = git
        .worktrees(&repo_root, &cancel)
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(idx, w)| {
            let current = w.path == repo_root;
            let (branch, detached) = match w.head {
                Some(Head::Branch(name)) => (Some(name), None),
                Some(Head::Detached(oid)) => (None, Some(oid.chars().take(7).collect())),
                None => (None, None),
            };
            GitWorktreeDto {
                name: git_root_name(&w.path),
                path: w.path.to_string_lossy().into_owned(),
                branch,
                detached,
                current,
                main: idx == 0,
                locked: w.locked,
                prunable: w.prunable,
            }
        })
        .collect();
    Ok(GitBranchesResponse {
        branches,
        tags,
        remotes,
        stashes,
        worktrees,
    })
}

/// 读取筛选候选（作者与路径）。
///
/// # Errors
///
/// Git 运行失败时返回错误。
pub fn filters(
    state: &AppState,
    host: &str,
    repo_rel: Option<&str>,
) -> Result<GitFiltersResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, host, repo_rel)?;
    let git = state.git.client()?;
    let cancel = Cancel::default();
    let authors = git.log_authors(&repo_root, &cancel).unwrap_or_default();
    let mut paths = git.log_paths(&repo_root, &cancel).unwrap_or_default();
    paths.truncate(1000);
    Ok(GitFiltersResponse { authors, paths })
}

/// 分批读取提交日志，并使用 `winc_core::graph::Graph` 精确计算每行泳道连线。
///
/// # Errors
///
/// Git 运行失败或参数无效时返回错误。
pub fn log(state: &AppState, req: &GitLogRequest) -> Result<GitLogResponse, ApiError> {
    let (info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let cancel = Cancel::default();

    let scope = match req.branch_scope.as_deref() {
        Some("local") => BranchScope::Local,
        Some("remote") => BranchScope::Remote,
        _ => BranchScope::All,
    };
    let file_path = match &req.file_path {
        Some(rel) if !rel.trim().is_empty() => {
            Some(resolve_repo_and_file(&info, &repo_root, rel.trim())?)
        }
        _ => None,
    };
    let query = LogQuery {
        text: req.text.clone().unwrap_or_default(),
        branches: req.branches.clone(),
        repository_branches: Vec::new(),
        branch_scope: scope,
        authors: req.authors.clone(),
        path: file_path,
        lines: None,
        pin: None,
        since_days: req.since_days,
        paths: req.paths.clone(),
        first_parent: req.first_parent,
    };

    let limit = req.limit.unwrap_or(500).clamp(1, MAX_LOG_LIMIT);
    let total_need = req.skip.saturating_add(limit).min(MAX_LOG_SCAN);

    let trunk_oid = if req.pin_trunk && !query.graphless() && query.branches.is_empty() {
        git.branches(&repo_root, &cancel).ok().and_then(|list| {
            list.iter()
                .find(|b| !b.remote && b.name == "main")
                .or_else(|| list.iter().find(|b| !b.remote && b.name == "master"))
                .or_else(|| list.iter().find(|b| !b.remote && b.current))
                .map(|b| b.oid.clone())
        })
    } else {
        None
    };

    let mut stream = git
        .log_stream_cancellable(&repo_root, &query, &cancel)
        .map_err(|err| ApiError::internal(format!("git log 失败：{err}")))?;
    // 读取 total_need + 1 条以判断 complete/hasMore。
    let want = total_need.saturating_add(1);
    let mut all = Vec::with_capacity(want.min(2048));
    let mut complete = false;
    while all.len() < want {
        let ask = (want - all.len()).min(2000);
        let batch = stream
            .next(ask)
            .map_err(|err| ApiError::internal(format!("读取 git log 失败：{err}")))?;
        if batch.len() < ask {
            complete = true;
            all.extend(batch);
            break;
        }
        all.extend(batch);
    }
    let has_more = all.len() > total_need;
    if has_more {
        all.truncate(total_need);
    } else {
        complete = true;
    }

    let graphless = query.graphless();
    let mut graph = if graphless {
        None
    } else {
        Some(Graph::with_trunk(trunk_oid.clone()))
    };
    let mut graph_rows: Vec<Option<GraphRow>> = Vec::with_capacity(all.len());
    for commit in &all {
        let row = match &mut graph {
            Some(g) => {
                if let Some(links) = &commit.links {
                    Some(g.push_links(&commit.oid, links))
                } else {
                    Some(g.push(&commit.oid, &commit.parents))
                }
            }
            None => None,
        };
        graph_rows.push(row);
    }

    let start = req.skip.min(all.len());
    let commits: Vec<GitCommitDto> = all[start..]
        .iter()
        .zip(graph_rows[start..].iter())
        .map(|(c, g)| commit_to_dto(c, g.clone()))
        .collect();

    Ok(GitLogResponse {
        total_loaded: start + commits.len(),
        commits,
        complete,
        has_more,
        graphless,
        trunk_oid,
        repo_name: git_root_name(&repo_root),
    })
}

/// 读取单个提交详情（完整说明、文件统计、所属分支）。
///
/// # Errors
///
/// 提交号非法或 Git 运行失败时返回错误。
pub fn commit_details(
    state: &AppState,
    query: &CommitQuery,
) -> Result<GitCommitDetailsResponse, ApiError> {
    if !is_commit_hash(&query.oid) {
        return Err(ApiError::invalid("无效的提交号"));
    }
    let (_info, repo_root) = find_primary_repo(state, &query.host, query.repo.as_deref())?;
    let git = state.git.client()?;
    let cancel = Cancel::default();

    // 使用 log_stream 精确读取该提交元数据（含作者/邮箱/时间/父提交）。
    let meta_query = LogQuery {
        pin: Some(query.oid.clone()),
        ..LogQuery::default()
    };
    let mut stream = git
        .log_stream_cancellable(&repo_root, &meta_query, &cancel)
        .map_err(|err| ApiError::internal(format!("读取提交信息失败：{err}")))?;
    let meta = stream
        .take_pinned()
        .ok_or_else(|| ApiError::not_found("提交不存在"))?;

    let parent = query
        .parent
        .as_deref()
        .or_else(|| meta.parents.first().map(String::as_str));
    let message = git
        .commit_message(&repo_root, &query.oid, &cancel)
        .unwrap_or_else(|_| meta.subject.clone());
    let files: Vec<CommitFile> = git
        .commit_files(&repo_root, parent, &query.oid, &cancel)
        .map_err(|err| ApiError::internal(format!("读取提交文件失败：{err}")))?;
    let branches = git
        .containing_branches(&repo_root, &query.oid, &cancel)
        .unwrap_or_default();

    let mut total_added = 0usize;
    let mut total_removed = 0usize;
    let file_dtos = files
        .into_iter()
        .map(|f| {
            let (added, removed, binary) = match f.lines {
                Some((a, r)) => {
                    total_added += a;
                    total_removed += r;
                    (Some(a), Some(r), false)
                }
                None => (None, None, true),
            };
            GitCommitFileDto {
                path: rel_string(&f.path, &repo_root),
                rel: rel_string(&f.path, &repo_root),
                from: f.from.as_ref().map(|p| rel_string(p, &repo_root)),
                change: change_str(f.change),
                added,
                removed,
                binary,
            }
        })
        .collect();

    Ok(GitCommitDetailsResponse {
        short_oid: short_oid(&meta.oid),
        oid: meta.oid,
        parents: meta.parents,
        author: meta.author,
        email: meta.email,
        local: meta.local,
        message,
        repo_name: git_root_name(&repo_root),
        files: file_dtos,
        branches,
        total_added,
        total_removed,
    })
}

/// 读取并排 Diff 内容及 `winc_core::diff` 计算的行级/词级差异块。
///
/// # Errors
///
/// 参数无效或读取失败时返回错误。
pub fn diff(state: &AppState, query: &DiffQuery) -> Result<GitDiffResponse, ApiError> {
    let (info, repo_root) = find_primary_repo(state, &query.host, query.repo.as_deref())?;
    let ws_root = info.path_for_wire(&info.root_real);
    let git = state.git.client()?;
    let cancel = Cancel::default();
    let target = resolve_repo_and_file(&info, &repo_root, &query.path)?;
    let old_target = match &query.from {
        Some(from) if !from.is_empty() => resolve_repo_and_file(&info, &repo_root, from)?,
        _ => target.clone(),
    };

    let (left_title, right_title, left_bytes, right_bytes, editable_right) =
        match query.mode.as_str() {
            "staged" => (
                "HEAD".to_owned(),
                "暂存区".to_owned(),
                git.head_content(&repo_root, &old_target, &cancel)
                    .unwrap_or(None),
                git.index_content(&repo_root, &target, &cancel)
                    .unwrap_or(None),
                false,
            ),
            "unstaged" => (
                "暂存区".to_owned(),
                "工作区".to_owned(),
                git.index_content(&repo_root, &old_target, &cancel)
                    .unwrap_or(None),
                winc_backend::fs::read(&target).ok(),
                true,
            ),
            "commit" => {
                let rev = query
                    .right
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| ApiError::invalid("缺少 commit oid"))?;
                let left_rev = query.left.as_deref().filter(|s| !s.is_empty());
                let left_bytes = match left_rev {
                    Some(l) => git
                        .content_at(&repo_root, l, &old_target, &cancel)
                        .unwrap_or(None),
                    None => None,
                };
                let right_bytes = git
                    .content_at(&repo_root, rev, &target, &cancel)
                    .map_err(|err| ApiError::internal(format!("读取提交文件失败：{err}")))?;
                (
                    left_rev.map(short_oid).unwrap_or_else(|| "空".to_owned()),
                    short_oid(rev),
                    left_bytes,
                    right_bytes,
                    false,
                )
            }
            "range" => {
                let left_rev = query
                    .left
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("HEAD");
                let right_rev = query.right.as_deref().filter(|s| !s.is_empty());
                let left_bytes = git
                    .content_at(&repo_root, left_rev, &old_target, &cancel)
                    .unwrap_or(None);
                let (right_title, right_bytes, editable) = match right_rev {
                    Some(r) => (
                        short_oid(r),
                        git.content_at(&repo_root, r, &target, &cancel)
                            .unwrap_or(None),
                        false,
                    ),
                    None => (
                        "工作区".to_owned(),
                        winc_backend::fs::read(&target).ok(),
                        true,
                    ),
                };
                (
                    short_oid(left_rev),
                    right_title,
                    left_bytes,
                    right_bytes,
                    editable,
                )
            }
            _ => (
                "HEAD".to_owned(),
                "工作区".to_owned(),
                git.head_content(&repo_root, &old_target, &cancel)
                    .unwrap_or(None),
                winc_backend::fs::read(&target).ok(),
                true,
            ),
        };

    let (left_content, left_binary) = decode_diff_bytes(left_bytes);
    let (right_content, right_binary) = decode_diff_bytes(right_bytes);

    let mut hunks = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;
    if !left_binary && !right_binary {
        let old_lines: Vec<&str> = if left_content.is_empty() {
            Vec::new()
        } else {
            left_content.split('\n').collect()
        };
        let new_lines: Vec<&str> = if right_content.is_empty() {
            Vec::new()
        } else {
            right_content.split('\n').collect()
        };
        for h in line_hunks_with(&left_content, &right_content, true) {
            let kind = if h.old.is_empty() {
                "added"
            } else if h.new.is_empty() {
                "deleted"
            } else {
                "modified"
            };
            removed += h.old.len();
            added += h.new.len();
            let (old_inline, new_inline) =
                if kind == "modified" && h.old.len() <= 80 && h.new.len() <= 80 {
                    let old_end = h.old.end.min(old_lines.len());
                    let new_end = h.new.end.min(new_lines.len());
                    let old_slice = join_lines(&old_lines, h.old.start.min(old_end), old_end);
                    let new_slice = join_lines(&new_lines, h.new.start.min(new_end), new_end);
                    let (li, ri) = inline_changes(&old_slice, &new_slice);
                    (
                        li.into_iter().map(|r| [r.start, r.end]).collect(),
                        ri.into_iter().map(|r| [r.start, r.end]).collect(),
                    )
                } else {
                    (Vec::new(), Vec::new())
                };
            hunks.push(DiffHunkDto {
                old_start: h.old.start,
                old_end: h.old.end,
                new_start: h.new.start,
                new_end: h.new.end,
                kind,
                old_inline,
                new_inline,
            });
        }
    }

    Ok(GitDiffResponse {
        left_title,
        right_title,
        left_content,
        right_content,
        left_binary,
        right_binary,
        hunks,
        added,
        removed,
        editable_right,
        path: rel_string(&target, &ws_root),
    })
}

/// 逐行追溯。
///
/// # Errors
///
/// Git 运行失败时返回错误。
pub fn blame(state: &AppState, query: &BlameQuery) -> Result<GitBlameResponse, ApiError> {
    let (info, repo_root) = find_primary_repo(state, &query.host, query.repo.as_deref())?;
    let git = state.git.client()?;
    let cancel = Cancel::default();
    let target = resolve_repo_and_file(&info, &repo_root, &query.path)?;
    let rev = query.rev.as_deref().filter(|s| !s.is_empty());
    let data = match rev {
        Some(rev) => git.blame_revision(&repo_root, &target, rev, &cancel),
        None => {
            let bytes = winc_backend::fs::read(&target).map_err(|err| ApiError::from_io(&err))?;
            git.blame(&repo_root, &target, bytes, &cancel)
        }
    }
    .map_err(|err| ApiError::internal(format!("git blame 失败：{err}")))?;

    let commits = data
        .commits
        .into_iter()
        .map(|c| BlameCommitDto {
            short_oid: short_oid(&c.oid),
            oid: c.oid,
            author: c.author,
            local: c.time.to_string(),
            summary: c.summary,
        })
        .collect();
    Ok(GitBlameResponse {
        commits,
        lines: data.lines,
    })
}

/// 标记信任某个仓库。
///
/// # Errors
///
/// 指纹格式错误时返回 400。
pub fn trust_repo(state: &AppState, req: &TrustRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let fingerprint: u64 = req
        .fingerprint
        .parse()
        .map_err(|_| ApiError::invalid("无效的指纹"))?;
    state.git.trust(&repo_root, fingerprint)?;
    Ok(GitActionResponse {
        ok: true,
        message: "已信任仓库".to_owned(),
    })
}

/// 暂存文件。
///
/// # Errors
///
/// 路径非法或 Git 失败时返回错误。
pub fn stage(state: &AppState, req: &PathsActionRequest) -> Result<GitActionResponse, ApiError> {
    let (info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let paths: Vec<PathBuf> = req
        .paths
        .iter()
        .map(|p| resolve_repo_and_file(&info, &repo_root, p))
        .collect::<Result<_, _>>()?;
    let msg = git
        .stage(&repo_root, &paths)
        .map_err(|err| ApiError::internal(format!("暂存失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// 取消暂存文件。
///
/// # Errors
///
/// 路径非法或 Git 失败时返回错误。
pub fn unstage(state: &AppState, req: &PathsActionRequest) -> Result<GitActionResponse, ApiError> {
    let (info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let paths: Vec<PathBuf> = req
        .paths
        .iter()
        .map(|p| resolve_repo_and_file(&info, &repo_root, p))
        .collect::<Result<_, _>>()?;
    git.unstage(&repo_root, &paths)
        .map_err(|err| ApiError::internal(format!("取消暂存失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: String::new(),
    })
}

/// 放弃工作区未暂存改动（已跟踪恢复为暂存区，未跟踪需显式删除）。
///
/// # Errors
///
/// 路径非法或 Git 失败时返回错误。
pub fn discard(state: &AppState, req: &PathsActionRequest) -> Result<GitActionResponse, ApiError> {
    let (info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let cancel = Cancel::default();
    let status = git
        .status(&repo_root, &cancel)
        .map_err(ApiError::internal)?;
    let untracked: HashMap<PathBuf, bool> = status
        .entries
        .iter()
        .map(|e| (e.path.clone(), e.untracked()))
        .collect();
    let mut tracked = Vec::new();
    for p in &req.paths {
        let abs = resolve_repo_and_file(&info, &repo_root, p)?;
        if untracked.get(&abs).copied().unwrap_or(false) {
            winc_backend::fs::remove_all(&abs).map_err(|err| ApiError::from_io(&err))?;
        } else {
            tracked.push(abs);
        }
    }
    if !tracked.is_empty() {
        git.discard_unstaged(&repo_root, &tracked)
            .map_err(|err| ApiError::internal(format!("放弃更改失败：{err}")))?;
    }
    Ok(GitActionResponse {
        ok: true,
        message: "已放弃更改".to_owned(),
    })
}

/// 执行提交。
///
/// # Errors
///
/// 提交信息为空或 Git 失败时返回错误。
pub fn commit(state: &AppState, req: &CommitRequest) -> Result<GitActionResponse, ApiError> {
    if req.message.trim().is_empty() {
        return Err(ApiError::invalid("提交信息不能为空"));
    }
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let options = CommitOptions {
        amend: req.amend,
        sign_off: req.sign_off,
        no_verify: req.no_verify,
    };
    let oid = git
        .commit_with(&repo_root, &req.message, options)
        .map_err(|err| ApiError::internal(format!("提交失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: oid,
    })
}

/// 签出分支或提交。
///
/// # Errors
///
/// Git 失败时返回错误。
pub fn checkout(state: &AppState, req: &RefActionRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let msg = git
        .operate(&repo_root, &["checkout", "--end-of-options", &req.name])
        .map_err(|err| ApiError::internal(format!("签出失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// 新建分支。
///
/// # Errors
///
/// Git 失败时返回错误。
pub fn create_branch(
    state: &AppState,
    req: &RefActionRequest,
) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let name = req.name.trim();
    if name.is_empty() {
        return Err(ApiError::invalid("分支名不能为空"));
    }
    let msg = match req.base.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(base) => git.operate(&repo_root, &["branch", "--end-of-options", name, base]),
        None => git.operate(&repo_root, &["branch", "--end-of-options", name]),
    }
    .map_err(|err| ApiError::internal(format!("创建分支失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// 删除分支。
///
/// # Errors
///
/// 分支未合并（返回 409）或 Git 失败时返回错误。
pub fn delete_branch(
    state: &AppState,
    req: &RefActionRequest,
) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    match git.delete_branch(&repo_root, req.name.trim(), req.force) {
        Ok(winc_editor::git::BranchDeleted::Done(msg)) => Ok(GitActionResponse {
            ok: true,
            message: msg,
        }),
        Ok(winc_editor::git::BranchDeleted::NeedsForce) => Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "notMerged",
            "分支尚未完全合并，请确认是否强制删除",
            false,
            None,
        )),
        Err(err) => Err(ApiError::internal(format!("删除分支失败：{err}"))),
    }
}

/// 合并分支。
///
/// # Errors
///
/// Git 失败时返回错误。
pub fn merge(state: &AppState, req: &RefActionRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let msg = git
        .operate(&repo_root, &["merge", "--end-of-options", req.name.trim()])
        .map_err(|err| ApiError::internal(format!("合并失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// 变基当前分支到目标分支。
///
/// # Errors
///
/// Git 失败时返回错误。
pub fn rebase(state: &AppState, req: &RefActionRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let msg = git
        .operate(&repo_root, &["rebase", "--end-of-options", req.name.trim()])
        .map_err(|err| ApiError::internal(format!("变基失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// 拣选（cherry-pick）提交。
///
/// # Errors
///
/// Git 失败时返回错误。
pub fn cherry_pick(
    state: &AppState,
    req: &RefActionRequest,
) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let msg = git
        .operate(
            &repo_root,
            &["cherry-pick", "--end-of-options", req.name.trim()],
        )
        .map_err(|err| ApiError::internal(format!("拣选失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// 远程同步（fetch / pull / push / sync）。
///
/// # Errors
///
/// Git 失败时返回错误。
pub fn sync(state: &AppState, req: &SyncRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let message = match req.op.as_str() {
        "fetch" => git.fetch_unattended(&repo_root),
        "pull" => git.pull(&repo_root, req.rebase),
        "push" => git.push(&repo_root, true),
        "sync" => git.sync(&repo_root, false, req.rebase).map(|s| match s {
            winc_editor::git::Synced::Done(m) => m,
            winc_editor::git::Synced::NeedsForce(n) => {
                format!("需要强制推送（上游有 {n} 个提交将被替换）")
            }
        }),
        other => return Err(ApiError::invalid(format!("不支持的同步操作：{other}"))),
    }
    .map_err(|err| ApiError::internal(format!("同步失败：{err}")))?;
    Ok(GitActionResponse { ok: true, message })
}

// ---------- Extended Git Operations (full PC parity) ----------

/// `POST /api/git/stash` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashRequest {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 操作：`push` / `apply` / `pop` / `drop` / `clear`。
    pub op: String,
    /// 目标储藏 oid（apply/pop/drop 必填）。
    #[serde(default)]
    pub oid: Option<String>,
    /// push 说明。
    #[serde(default)]
    pub message: Option<String>,
    /// push 指定文件路径（相对仓库根）。
    #[serde(default)]
    pub paths: Vec<String>,
}

/// 储藏操作。
///
/// # Errors
///
/// 参数无效或 Git 执行失败时返回错误。
pub fn stash_op(state: &AppState, req: &StashRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let msg = match req.op.as_str() {
        "apply" | "pop" | "drop" => {
            let oid = req
                .oid
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::invalid("缺少储藏提交号"))?;
            git.stash(&repo_root, req.op.as_str(), oid)
        }
        "clear" => git.operate(&repo_root, &["stash", "clear"]),
        "push" => {
            let mut args: Vec<String> =
                vec!["stash".to_owned(), "push".to_owned(), "-u".to_owned()];
            if let Some(m) = req
                .message
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                args.push("-m".to_owned());
                args.push(m.to_owned());
            }
            if !req.paths.is_empty() {
                args.push("--".to_owned());
                for p in &req.paths {
                    paths::validate_rel(p, false)?;
                    if paths::touches_git(p.as_bytes()) {
                        return Err(ApiError::forbidden("不允许操作 .git 路径"));
                    }
                    args.push(p.clone());
                }
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            git.operate(&repo_root, &refs)
        }
        other => return Err(ApiError::invalid(format!("不支持的储藏操作：{other}"))),
    }
    .map_err(|err| ApiError::internal(format!("储藏操作失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// `POST /api/git/reset` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetRequest {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 重置模式：`soft` / `mixed` / `hard`。
    pub mode: String,
    /// 目标提交号。
    pub oid: String,
}

/// 重置当前分支到指定提交。
///
/// # Errors
///
/// 模式无效、提交号非法或 Git 失败时返回错误。
pub fn reset(state: &AppState, req: &ResetRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let flag = match req.mode.as_str() {
        "soft" => "--soft",
        "mixed" => "--mixed",
        "hard" => "--hard",
        other => return Err(ApiError::invalid(format!("无效的重置模式：{other}"))),
    };
    let oid = req.oid.trim();
    if !is_commit_hash(oid) {
        return Err(ApiError::invalid("无效的提交号"));
    }
    let git = state.git.client()?;
    let msg = git
        .operate(&repo_root, &["reset", flag, "--end-of-options", oid])
        .map_err(|err| ApiError::internal(format!("重置失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// `POST /api/git/revert` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OidRequest {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 提交号。
    pub oid: String,
}

/// 还原（revert）指定提交。
///
/// # Errors
///
/// 提交号非法或 Git 失败时返回错误。
pub fn revert(state: &AppState, req: &OidRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let oid = req.oid.trim();
    if !is_commit_hash(oid) {
        return Err(ApiError::invalid("无效的提交号"));
    }
    let git = state.git.client()?;
    let msg = git
        .operate(
            &repo_root,
            &["revert", "--no-edit", "--end-of-options", oid],
        )
        .map_err(|err| ApiError::internal(format!("还原失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// `POST /api/git/reword` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewordRequest {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// HEAD 提交号。
    pub oid: String,
    /// 新提交信息。
    pub message: String,
}

/// 修改 HEAD 提交说明。
///
/// # Errors
///
/// 参数无效或 Git 失败时返回错误。
pub fn reword(state: &AppState, req: &RewordRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let message = req.message.trim();
    if message.is_empty() {
        return Err(ApiError::invalid("提交信息不能为空"));
    }
    let git = state.git.client()?;
    git.reword_head(&repo_root, req.oid.trim(), message)
        .map_err(|err| ApiError::internal(format!("修改提交说明失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: "已更新提交说明".to_owned(),
    })
}

/// `POST /api/git/tag` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRequest {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 操作：`create` / `delete`。
    pub op: String,
    /// 标签名。
    pub name: String,
    /// 可选目标提交号。
    #[serde(default)]
    pub target: Option<String>,
    /// 附注说明。
    #[serde(default)]
    pub message: Option<String>,
}

/// 创建或删除标签。
///
/// # Errors
///
/// 参数无效或 Git 失败时返回错误。
pub fn tag_op(state: &AppState, req: &TagRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let name = req.name.trim();
    if name.is_empty() || name.starts_with('-') || name.contains("..") {
        return Err(ApiError::invalid("无效的标签名"));
    }
    let git = state.git.client()?;
    let msg = match req.op.as_str() {
        "create" => {
            let mut args: Vec<String> = vec!["tag".to_owned()];
            if let Some(m) = req
                .message
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                args.push("-a".to_owned());
                args.push("-m".to_owned());
                args.push(m.to_owned());
            }
            args.push("--end-of-options".to_owned());
            args.push(name.to_owned());
            if let Some(t) = req
                .target
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if !is_commit_hash(t) {
                    return Err(ApiError::invalid("无效的目标提交号"));
                }
                args.push(t.to_owned());
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            git.operate(&repo_root, &refs)
        }
        "delete" => git.operate(&repo_root, &["tag", "-d", "--end-of-options", name]),
        other => return Err(ApiError::invalid(format!("不支持的标签操作：{other}"))),
    }
    .map_err(|err| ApiError::internal(format!("标签操作失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// `POST /api/git/ignore` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreRequest {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 目标文件：`gitignore` 或 `exclude`。
    pub file: String,
    /// 忽略规则。
    pub pattern: String,
}

/// 将规则追加到 `.gitignore` 或 `.git/info/exclude`。
///
/// # Errors
///
/// 规则非法或写入失败时返回错误。
pub fn add_ignore(state: &AppState, req: &IgnoreRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let pattern = req.pattern.trim();
    if pattern.is_empty() || pattern.contains('\n') || pattern.contains('\r') {
        return Err(ApiError::invalid("无效的忽略规则"));
    }
    let target = match req.file.as_str() {
        "gitignore" => repo_root.join(".gitignore"),
        "exclude" => repo_root.join(".git").join("info").join("exclude"),
        other => return Err(ApiError::invalid(format!("无效的目标文件：{other}"))),
    };
    let existing = winc_backend::fs::read(&target)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    if existing.lines().any(|l| l.trim() == pattern) {
        return Ok(GitActionResponse {
            ok: true,
            message: format!("规则已存在：{pattern}"),
        });
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(pattern);
    updated.push('\n');
    winc_backend::fs::write(&target, updated.as_bytes()).map_err(|err| ApiError::from_io(&err))?;
    Ok(GitActionResponse {
        ok: true,
        message: format!("已添加忽略规则：{pattern}"),
    })
}

/// `POST /api/git/worktree` 请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRequest {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 操作：`add` / `remove` / `lock` / `unlock`。
    pub op: String,
    /// 工作树路径（add 时可省略，默认按分支自动计算）。
    #[serde(default)]
    pub path: Option<String>,
    /// 分支名（add 时必填）。
    #[serde(default)]
    pub branch: Option<String>,
    /// 是否新建分支（add）。
    #[serde(default)]
    pub create_branch: bool,
}

/// 工作树操作（新建 / 移除 / 锁定 / 解锁）。
///
/// # Errors
///
/// 参数无效或 Git 失败时返回错误。
pub fn worktree_op(state: &AppState, req: &WorktreeRequest) -> Result<GitActionResponse, ApiError> {
    let (info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let msg = match req.op.as_str() {
        "add" => {
            let branch = req
                .branch
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::invalid("缺少分支名"))?;
            if branch.starts_with('-') || branch.contains("..") || branch.contains('\0') {
                return Err(ApiError::invalid("无效的分支名"));
            }
            let dir = match req.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(p) => {
                    if p.starts_with('-') {
                        return Err(ApiError::invalid("无效的工作树路径"));
                    }
                    paths::validate_rel(p, false)?;
                    let wire = paths::join_wire(&info.root_real, p);
                    let resolved = paths::resolve_in(&info, &wire)?;
                    if paths::rel_under(&resolved.path, &info.root_real).is_none() {
                        return Err(ApiError::forbidden("工作树路径超出授权根目录"));
                    }
                    info.path_for_wire(&resolved.path)
                }
                None => winc_editor::git::worktree_dir(&repo_root, None, None, branch),
            };
            let dir_s = dir.to_string_lossy().into_owned();
            if req.create_branch {
                git.operate(&repo_root, &["worktree", "add", "-b", branch, "--", &dir_s])
            } else {
                git.operate(&repo_root, &["worktree", "add", "--", &dir_s, branch])
            }
        }
        "remove" | "lock" | "unlock" => {
            let p = req
                .path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::invalid("缺少工作树路径"))?;
            if p.starts_with('-') {
                return Err(ApiError::invalid("无效的工作树路径"));
            }
            let listed = git
                .operate(&repo_root, &["worktree", "list", "--porcelain"])
                .map_err(|err| ApiError::internal(format!("读取工作树列表失败：{err}")))?;
            let known = listed
                .lines()
                .filter_map(|line| line.strip_prefix("worktree "))
                .any(|wt| wt == p);
            if !known {
                return Err(ApiError::forbidden("只能操作当前仓库已登记的工作树"));
            }
            git.operate(&repo_root, &["worktree", req.op.as_str(), "--", p])
        }
        other => return Err(ApiError::invalid(format!("不支持的工作树操作：{other}"))),
    }
    .map_err(|err| ApiError::internal(format!("工作树操作失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: msg,
    })
}

/// 将 git remote URL 转为网页 base URL（支持 HTTPS / SSH `git@host:owner/repo.git`）。
fn remote_to_web_base(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let stripped = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    if stripped.starts_with("https://") || stripped.starts_with("http://") {
        return Some(stripped.to_owned());
    }
    if let Some(rest) = stripped.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        return Some(format!("https://{host}/{path}"));
    }
    if let Some(rest) = stripped.strip_prefix("ssh://git@") {
        let (host, path) = rest.split_once('/')?;
        let host = host.split(':').next().unwrap_or(host);
        return Some(format!("https://{host}/{path}"));
    }
    None
}

/// `GET /api/git/web-url` 查询参数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebUrlQuery {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
    /// 可选提交号。
    #[serde(default)]
    pub oid: Option<String>,
    /// 可选相对文件路径。
    #[serde(default)]
    pub path: Option<String>,
    /// 可选起始行（1-based）。
    #[serde(default)]
    pub line: Option<usize>,
}

/// `GET /api/git/web-url` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebUrlResponse {
    /// 网页地址。
    pub url: String,
    /// 远程名称。
    pub remote: String,
}

/// 计算仓库提交或代码行对应的网页 URL。
///
/// # Errors
///
/// 没有可用远程或远程 URL 无法映射为网页链接时返回 404。
pub fn web_url(state: &AppState, query: &WebUrlQuery) -> Result<WebUrlResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &query.host, query.repo.as_deref())?;
    let git = state.git.client()?;
    let cancel = Cancel::default();
    let remotes = git.remote_urls(&repo_root, &cancel).unwrap_or_default();
    let remote = remotes
        .iter()
        .find(|r| r.name == "origin")
        .or(remotes.first())
        .ok_or_else(|| ApiError::not_found("未配置远程仓库"))?;
    let base = remote_to_web_base(&remote.url)
        .ok_or_else(|| ApiError::not_found("无法将该远程地址转换为网页链接"))?;
    let url = if let Some(oid) = query.oid.as_deref().filter(|s| is_commit_hash(s)) {
        format!("{base}/commit/{oid}")
    } else if let Some(path) = query.path.as_deref().filter(|s| !s.is_empty()) {
        paths::validate_rel(path, false)?;
        let rev = match query
            .oid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(o) if is_commit_hash(o) => o,
            Some(_) => return Err(ApiError::invalid("无效的提交号")),
            None => "HEAD",
        };
        let suffix = query.line.map(|l| format!("#L{l}")).unwrap_or_default();
        format!("{base}/blob/{rev}/{path}{suffix}")
    } else {
        base
    };
    Ok(WebUrlResponse {
        url,
        remote: remote.name.clone(),
    })
}

/// `POST /api/git/patch` 响应。
#[derive(Debug, Serialize)]
pub struct PatchResponse {
    /// 邮件补丁文本。
    pub patch: String,
}

/// 获取指定提交的补丁文本。
///
/// # Errors
///
/// 提交号非法或 Git 失败时返回错误。
pub fn commit_patch(state: &AppState, req: &OidRequest) -> Result<PatchResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let oid = req.oid.trim();
    if !is_commit_hash(oid) {
        return Err(ApiError::invalid("无效的提交号"));
    }
    let git = state.git.client()?;
    let patch = git
        .operate(
            &repo_root,
            &["show", "--stat", "--patch", "--end-of-options", oid],
        )
        .map_err(|err| ApiError::internal(format!("生成补丁失败：{err}")))?;
    Ok(PatchResponse { patch })
}

/// 仅针对当前仓库的请求体（无需额外引用名）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoActionRequest {
    /// 主机 id。
    pub host: String,
    /// 可选仓库相对路径。
    #[serde(default)]
    pub repo: Option<String>,
}

/// 撤销最近一次提交（保留更改在暂存区）。
///
/// # Errors
///
/// 若当前为根提交或 Git 失败时返回错误。
pub fn undo_commit(
    state: &AppState,
    req: &RepoActionRequest,
) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let git = state.git.client()?;
    let has_parent = git
        .operate(&repo_root, &["rev-parse", "--verify", "--quiet", "HEAD~1"])
        .is_ok();
    if !has_parent {
        return Err(ApiError::invalid("当前为根提交，无法继续撤销到 HEAD~1"));
    }
    let msg = git
        .operate(&repo_root, &["reset", "--soft", "HEAD~1"])
        .map_err(|err| ApiError::internal(format!("撤销上次提交失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: if msg.is_empty() {
            "已撤销上次提交，改动已保留在暂存区".to_owned()
        } else {
            msg
        },
    })
}

/// 丢弃（drop）单个提交。
///
/// # Errors
///
/// 提交号非法、为根提交或发生冲突时返回错误。
pub fn drop_commit(state: &AppState, req: &OidRequest) -> Result<GitActionResponse, ApiError> {
    let (_info, repo_root) = find_primary_repo(state, &req.host, req.repo.as_deref())?;
    let oid = req.oid.trim();
    if !is_commit_hash(oid) {
        return Err(ApiError::invalid("无效的提交号"));
    }
    let git = state.git.client()?;
    let onto = format!("{oid}^");
    if git
        .operate(&repo_root, &["rev-parse", "--verify", "--quiet", &onto])
        .is_err()
    {
        return Err(ApiError::invalid("不能丢弃没有父提交的根提交"));
    }
    let msg = git
        .operate(&repo_root, &["rebase", "--onto", &onto, oid])
        .map_err(|err| ApiError::internal(format!("丢弃提交失败：{err}")))?;
    Ok(GitActionResponse {
        ok: true,
        message: if msg.is_empty() {
            format!("已丢弃提交 {}", short_oid(oid))
        } else {
            msg
        },
    })
}

/// `GET /api/git/combined-diff` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombinedDiffResponse {
    /// 各文件的差异结果（最多前 40 个文件）。
    pub files: Vec<GitDiffResponse>,
    /// 是否截断。
    pub truncated: bool,
}

/// 返回未提交更改的合并差异列表（`Combined Diff`）。
///
/// # Errors
///
/// 读取仓库状态或差异失败时返回错误。
pub fn combined_diff(
    state: &AppState,
    host: &str,
    repo_rel: Option<&str>,
) -> Result<CombinedDiffResponse, ApiError> {
    let status_res = status(state, host, repo_rel)?;
    let tracked: Vec<_> = status_res
        .entries
        .into_iter()
        .filter(|e| e.shown != "untracked" && !e.is_dir && !e.is_submodule)
        .collect();
    let truncated = tracked.len() > 40;
    let mut files = Vec::new();
    for entry in tracked.into_iter().take(40) {
        let mode = if entry.staged.is_some() && entry.unstaged.is_none() {
            "staged"
        } else {
            "unstaged"
        };
        if let Ok(d) = diff(
            state,
            &DiffQuery {
                host: host.to_owned(),
                repo: repo_rel.map(str::to_owned),
                mode: mode.to_owned(),
                path: entry.rel,
                from: entry.from,
                left: None,
                right: None,
            },
        ) && !d.left_binary
            && !d.right_binary
        {
            files.push(d);
        }
    }
    Ok(CombinedDiffResponse { files, truncated })
}
