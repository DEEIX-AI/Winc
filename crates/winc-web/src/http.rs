//! HTTP 路由、认证提取器、Origin/CSRF 校验、安全头与内嵌前端资源。

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path, Query, Request, State};
use axum::http::Method;
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::request::Parts;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};

use crate::auth::COOKIE_NAME;
use crate::config::Config;
use crate::error::ApiError;
use crate::protocol::*;
use crate::state::AppState;
use crate::util::constant_time_eq;
use serde::Deserialize;

const INDEX_HTML: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dist/index.html"));
const APP_JS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dist/app.js"));
const APP_CSS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dist/app.css"));
const WINC_ICON_SVG: &[u8] = include_bytes!("../../winc-app/assets/icon.svg");

const CSP: &str = "default-src 'self'; connect-src 'self' ws: wss:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; frame-ancestors 'none'; base-uri 'none'";

fn strip_base_path<'a>(path: &'a str, base: &str) -> Option<&'a str> {
    if base.is_empty() {
        return Some(path);
    }
    if path == base {
        return Some("/");
    }
    path.strip_prefix(base).filter(|rest| rest.starts_with('/'))
}

/// 构造完整的 HTTP 路由（支持可选 `config.base_path` 前缀）。
pub fn router(state: Arc<AppState>) -> Router {
    let max_body = state.config.limits.max_body_bytes();
    let base = crate::config::normalize_base_path(&state.config.base_path).unwrap_or_default();
    let p = |suffix: &str| {
        if base.is_empty() {
            suffix.to_owned()
        } else {
            format!("{base}{suffix}")
        }
    };
    let mut r = Router::new()
        .route(&p("/api/login"), post(login))
        .route(&p("/api/logout"), post(logout))
        .route(&p("/api/me"), get(me))
        .route(&p("/api/themes"), get(get_themes))
        .route(&p("/api/prefs"), get(get_prefs).put(put_prefs))
        .route(&p("/api/hosts"), get(list_hosts))
        .route(&p("/api/hosts/{id}/connect"), post(connect_host))
        .route(&p("/api/hosts/{id}/open"), post(open_host_path))
        .route(&p("/api/fs/list"), get(fs_list))
        .route(&p("/api/fs/read"), get(fs_read))
        .route(&p("/api/fs/write"), put(fs_write))
        .route(&p("/api/fs/mkdir"), post(fs_mkdir))
        .route(&p("/api/fs/new"), post(fs_new))
        .route(&p("/api/fs/rename"), post(fs_rename))
        .route(&p("/api/fs/delete"), post(fs_delete))
        .route(&p("/api/fs/files"), get(fs_files))
        .route(&p("/api/fs/raw"), get(fs_raw))
        .route(&p("/api/fs/lines"), get(fs_lines))
        .route(&p("/api/preview/table"), get(preview_table))
        .route(&p("/api/preview/doc"), get(preview_doc))
        .route(&p("/api/format"), post(format_doc))
        .route(&p("/api/git/repos"), get(git_repos))
        .route(&p("/api/git/status"), get(git_status))
        .route(&p("/api/git/branches"), get(git_branches))
        .route(&p("/api/git/filters"), get(git_filters))
        .route(&p("/api/git/log"), post(git_log))
        .route(
            &p("/api/git/commit"),
            get(git_commit_get).post(git_commit_post),
        )
        .route(&p("/api/git/diff"), get(git_diff))
        .route(&p("/api/git/blame"), get(git_blame))
        .route(&p("/api/git/trust"), post(git_trust))
        .route(&p("/api/git/stage"), post(git_stage))
        .route(&p("/api/git/unstage"), post(git_unstage))
        .route(&p("/api/git/discard"), post(git_discard))
        .route(&p("/api/git/checkout"), post(git_checkout))
        .route(
            &p("/api/git/branch"),
            post(git_create_branch).delete(git_delete_branch),
        )
        .route(&p("/api/git/merge"), post(git_merge))
        .route(&p("/api/git/rebase"), post(git_rebase))
        .route(&p("/api/git/cherry-pick"), post(git_cherry_pick))
        .route(&p("/api/git/sync"), post(git_sync))
        .route(&p("/api/git/stash"), post(git_stash))
        .route(&p("/api/git/reset"), post(git_reset))
        .route(&p("/api/git/revert"), post(git_revert))
        .route(&p("/api/git/reword"), post(git_reword))
        .route(&p("/api/git/tag"), post(git_tag))
        .route(&p("/api/git/ignore"), post(git_ignore))
        .route(&p("/api/git/worktree"), post(git_worktree))
        .route(&p("/api/git/web-url"), get(git_web_url))
        .route(&p("/api/git/patch"), post(git_patch))
        .route(&p("/api/git/undo-commit"), post(git_undo_commit))
        .route(&p("/api/git/drop-commit"), post(git_drop_commit))
        .route(&p("/api/git/combined-diff"), get(git_combined_diff))
        .route(&p("/api/terminal"), post(terminal_create))
        .route(&p("/ws"), get(crate::ws::ws_handler))
        .route(&p("/ws/terminal/{id}"), get(crate::ws::terminal_ws))
        .route(&p("/ws/lsp/{host}/{language}"), get(crate::ws::lsp_ws))
        .route(&p("/"), get(index))
        .route(&p("/app.js"), get(app_js))
        .route(&p("/app.css"), get(app_css))
        .route(&p("/icon.svg"), get(icon_svg))
        .route(&p("/manifest.webmanifest"), get(manifest_webmanifest));
    if !base.is_empty() {
        let redirect_target = format!("{base}/");
        r = r.route(
            &base,
            get(move |uri: axum::http::Uri| {
                let target = redirect_target.clone();
                async move {
                    let loc = match uri.query() {
                        Some(q) if !q.is_empty() => format!("{target}?{q}"),
                        _ => target,
                    };
                    axum::response::Redirect::permanent(&loc)
                }
            }),
        );
    }
    r.fallback(fallback)
        .layer(DefaultBodyLimit::max(max_body))
        .layer(middleware::from_fn_with_state(Arc::clone(&state), guards))
        .with_state(state)
}

/// 已认证的请求：`session_id` 在 `--auth none` 模式下为空。
pub struct Authed {
    /// 会话 id。
    pub session_id: Option<String>,
}

fn is_mutating(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::DELETE | Method::PATCH
    )
}

pub(crate) fn session_cookie(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(text) = value.to_str() else {
            continue;
        };
        for part in text.split(';') {
            let part = part.trim();
            if let Some(rest) = part.strip_prefix(COOKIE_NAME)
                && let Some(value) = rest.strip_prefix('=')
                && !value.is_empty()
            {
                return Some(value.to_owned());
            }
        }
    }
    None
}

impl FromRequestParts<Arc<AppState>> for Authed {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        if state.auth.is_none() {
            return Ok(Self { session_id: None });
        }
        let Some(session_id) = session_cookie(&parts.headers) else {
            return Err(ApiError::unauthenticated());
        };
        let Some(csrf) = state.auth.authenticate(&session_id) else {
            return Err(ApiError::unauthenticated());
        };
        let base = crate::config::normalize_base_path(&state.config.base_path).unwrap_or_default();
        let path = strip_base_path(parts.uri.path(), &base).unwrap_or(parts.uri.path());
        if is_mutating(&parts.method) && path != "/api/logout" {
            let Some(token) = parts
                .headers
                .get("x-csrf-token")
                .and_then(|value| value.to_str().ok())
            else {
                return Err(ApiError::forbidden("缺少 CSRF token"));
            };
            if !constant_time_eq(token.as_bytes(), csrf.as_bytes()) {
                return Err(ApiError::forbidden("CSRF token 无效"));
            }
        }
        Ok(Self {
            session_id: Some(session_id),
        })
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| ApiError::internal(format!("后台任务失败：{error}")))?
}

pub(crate) fn origin_allowed(config: &Config, origin: &str, host: Option<&str>) -> bool {
    let origin = origin.trim().trim_end_matches('/');
    if let Some(expected) = &config.public_origin {
        return origin.eq_ignore_ascii_case(expected.trim().trim_end_matches('/'));
    }
    if let Some(host) = host {
        return origin == format!("http://{host}") || origin == format!("https://{host}");
    }
    false
}

/// WebSocket 握手校验：认证 Cookie（`--auth none` 模式跳过）与 Origin（若浏览器携带）。
pub(crate) fn check_ws_auth(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    if let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    {
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok());
        if !origin_allowed(&state.config, origin, host) {
            return Err(ApiError::forbidden("Origin 不被允许"));
        }
    }
    if !state.auth.is_none() {
        let session_id = session_cookie(headers).ok_or_else(ApiError::unauthenticated)?;
        if state.auth.authenticate(&session_id).is_none() {
            return Err(ApiError::unauthenticated());
        }
    }
    Ok(())
}

async fn guards(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    if is_mutating(&method)
        && let Some(origin) = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
    {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|value| value.to_str().ok());
        if !origin_allowed(&state.config, origin, host) {
            return ApiError::forbidden("Origin 不被允许").into_response();
        }
    }
    let base = crate::config::normalize_base_path(&state.config.base_path).unwrap_or_default();
    let is_raw = strip_base_path(req.uri().path(), &base) == Some("/api/fs/raw");
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if is_raw && content_type == "image/svg+xml" {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self' data:"),
        );
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    } else if is_raw && content_type == "application/pdf" {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; object-src 'self'; frame-ancestors 'self'; base-uri 'none'",
            ),
        );
        headers.insert(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("SAMEORIGIN"),
        );
    } else {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        );
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

async fn login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    if req.password.len() > 1024 {
        return Err(ApiError::invalid("密码过长"));
    }
    let (session_id, csrf) = state.auth.login(&req.password)?;
    let session_id_for_cookie = session_id.clone();
    let mut response = Json(LoginResponse {
        user: "admin".to_owned(),
        csrf_token: csrf,
        auth: if state.auth.is_none() {
            "none"
        } else {
            "password"
        },
    })
    .into_response();
    let cookie = HeaderValue::from_str(&state.auth.cookie_header(&session_id_for_cookie))
        .map_err(|_| ApiError::internal("cookie 头无效"))?;
    response.headers_mut().insert(header::SET_COOKIE, cookie);
    Ok(response)
}

async fn logout(State(state): State<Arc<AppState>>, authed: Authed) -> Result<Response, ApiError> {
    if let Some(session_id) = &authed.session_id {
        state.auth.revoke(session_id);
    }
    let mut response = Json(OkResponse { ok: true }).into_response();
    if let Ok(cookie) = HeaderValue::from_str(&state.auth.clear_cookie_header()) {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    Ok(response)
}

async fn me(
    State(state): State<Arc<AppState>>,
    authed: Authed,
) -> Result<Json<MeResponse>, ApiError> {
    let csrf_token = if state.auth.is_none() {
        String::new()
    } else {
        authed
            .session_id
            .as_deref()
            .and_then(|session_id| state.auth.authenticate(session_id))
            .ok_or_else(ApiError::unauthenticated)?
    };
    Ok(Json(MeResponse {
        user: "admin".to_owned(),
        version: state.version_string(),
        csrf_token,
        auth: if state.auth.is_none() {
            "none"
        } else {
            "password"
        },
    }))
}

async fn get_themes(_auth: Authed) -> Json<crate::themes::ThemesResponse> {
    Json(crate::themes::load_themes())
}

async fn get_prefs(State(state): State<Arc<AppState>>, _auth: Authed) -> Json<serde_json::Value> {
    Json(state.prefs.get())
}

async fn put_prefs(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(patch): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let updated = blocking(move || state.prefs.update(patch)).await?;
    Ok(Json(updated))
}

async fn list_hosts(State(state): State<Arc<AppState>>, _auth: Authed) -> Json<Vec<HostInfo>> {
    Json(state.hosts.snapshot())
}

async fn connect_host(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Path(id): Path<String>,
) -> Result<Json<StateResponse>, ApiError> {
    let current = state.hosts.trigger_connect(&id)?;
    Ok(Json(StateResponse {
        state: current.to_owned(),
    }))
}

async fn open_host_path(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Path(id): Path<String>,
    Json(req): Json<OpenRequest>,
) -> Result<Json<OpenResponse>, ApiError> {
    let (host, file) = blocking(move || state.hosts.open_path(&id, &req.path)).await?;
    Ok(Json(OpenResponse { host, file }))
}

async fn fs_list(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<ListQuery>,
) -> Result<Json<ListResponse>, ApiError> {
    let result = blocking(move || crate::files::list(&state, &query.host, &query.path)).await?;
    Ok(Json(result))
}

async fn fs_read(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<ReadQuery>,
) -> Result<Json<ReadResponse>, ApiError> {
    let result =
        blocking(move || crate::files::read_file(&state, &query.host, &query.path)).await?;
    Ok(Json(result))
}

async fn fs_write(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<WriteRequest>,
) -> Result<Json<WriteResponse>, ApiError> {
    let result = blocking(move || {
        crate::files::write_file(
            &state,
            &req.host,
            &req.path,
            &req.content,
            req.version.as_deref(),
        )
    })
    .await?;
    Ok(Json(result))
}

async fn fs_mkdir(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<PathRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    blocking(move || crate::files::mkdir(&state, &req.host, &req.path)).await?;
    Ok(Json(OkResponse { ok: true }))
}

async fn fs_new(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<PathRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    blocking(move || crate::files::new_file(&state, &req.host, &req.path)).await?;
    Ok(Json(OkResponse { ok: true }))
}

async fn fs_rename(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<RenameRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    blocking(move || crate::files::rename(&state, &req.host, &req.from, &req.to, req.overwrite))
        .await?;
    Ok(Json(OkResponse { ok: true }))
}

async fn fs_delete(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<DeleteRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    blocking(move || crate::files::delete(&state, &req.host, &req.path, req.recursive)).await?;
    Ok(Json(OkResponse { ok: true }))
}

/// 快速打开的文件列表查询参数。
#[derive(Debug, Deserialize)]
struct HostQuery {
    host: String,
}

async fn fs_files(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<HostQuery>,
) -> Result<Json<FilesResponse>, ApiError> {
    let result = blocking(move || crate::files::list_files(&state, &query.host)).await?;
    Ok(Json(result))
}

async fn fs_raw(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::preview::RawQuery>,
) -> Result<Response, ApiError> {
    let (bytes, mime) = blocking(move || crate::preview::raw_file(&state, &query)).await?;
    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(response)
}

async fn fs_lines(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::preview::LinesQuery>,
) -> Result<Json<crate::preview::LinesResponse>, ApiError> {
    let res = blocking(move || crate::preview::read_lines(&state, &query)).await?;
    Ok(Json(res))
}

async fn preview_table(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::preview::TableQuery>,
) -> Result<Json<crate::preview::TablePreviewResponse>, ApiError> {
    let res = blocking(move || crate::preview::table_preview(&state, &query)).await?;
    Ok(Json(res))
}

async fn preview_doc(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::preview::RawQuery>,
) -> Result<Json<crate::preview::DocPreviewResponse>, ApiError> {
    let res = blocking(move || crate::preview::doc_preview(&state, &query)).await?;
    Ok(Json(res))
}

async fn format_doc(
    _auth: Authed,
    Json(req): Json<crate::format::FormatRequest>,
) -> Result<Json<crate::format::FormatResponse>, ApiError> {
    let res = blocking(move || crate::format::format_text(&req)).await?;
    Ok(Json(res))
}

async fn git_repos(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<HostQuery>,
) -> Result<Json<crate::git::GitReposResponse>, ApiError> {
    let res = blocking(move || crate::git::repos(&state, &query.host)).await?;
    Ok(Json(res))
}

async fn git_status(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::git::RepoQuery>,
) -> Result<Json<crate::git::GitStatusResponse>, ApiError> {
    let res =
        blocking(move || crate::git::status(&state, &query.host, query.repo.as_deref())).await?;
    Ok(Json(res))
}

async fn git_branches(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::git::RepoQuery>,
) -> Result<Json<crate::git::GitBranchesResponse>, ApiError> {
    let res =
        blocking(move || crate::git::branches(&state, &query.host, query.repo.as_deref())).await?;
    Ok(Json(res))
}

async fn git_filters(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::git::RepoQuery>,
) -> Result<Json<crate::git::GitFiltersResponse>, ApiError> {
    let res =
        blocking(move || crate::git::filters(&state, &query.host, query.repo.as_deref())).await?;
    Ok(Json(res))
}

async fn git_log(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::GitLogRequest>,
) -> Result<Json<crate::git::GitLogResponse>, ApiError> {
    let res = blocking(move || crate::git::log(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_commit_get(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::git::CommitQuery>,
) -> Result<Json<crate::git::GitCommitDetailsResponse>, ApiError> {
    let res = blocking(move || crate::git::commit_details(&state, &query)).await?;
    Ok(Json(res))
}

async fn git_commit_post(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::CommitRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::commit(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_diff(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::git::DiffQuery>,
) -> Result<Json<crate::git::GitDiffResponse>, ApiError> {
    let res = blocking(move || crate::git::diff(&state, &query)).await?;
    Ok(Json(res))
}

async fn git_blame(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::git::BlameQuery>,
) -> Result<Json<crate::git::GitBlameResponse>, ApiError> {
    let res = blocking(move || crate::git::blame(&state, &query)).await?;
    Ok(Json(res))
}

async fn git_trust(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::TrustRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::trust_repo(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_stage(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::PathsActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::stage(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_unstage(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::PathsActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::unstage(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_discard(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::PathsActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::discard(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_checkout(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::RefActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::checkout(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_create_branch(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::RefActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::create_branch(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_delete_branch(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::RefActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::delete_branch(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_merge(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::RefActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::merge(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_rebase(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::RefActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::rebase(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_cherry_pick(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::RefActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::cherry_pick(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_sync(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::SyncRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::sync(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_stash(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::StashRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::stash_op(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_reset(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::ResetRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::reset(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_revert(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::OidRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::revert(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_reword(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::RewordRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::reword(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_tag(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::TagRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::tag_op(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_ignore(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::IgnoreRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::add_ignore(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_worktree(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::WorktreeRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::worktree_op(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_web_url(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::git::WebUrlQuery>,
) -> Result<Json<crate::git::WebUrlResponse>, ApiError> {
    let res = blocking(move || crate::git::web_url(&state, &query)).await?;
    Ok(Json(res))
}

async fn git_patch(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::OidRequest>,
) -> Result<Json<crate::git::PatchResponse>, ApiError> {
    let res = blocking(move || crate::git::commit_patch(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_undo_commit(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::RepoActionRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::undo_commit(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_drop_commit(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<crate::git::OidRequest>,
) -> Result<Json<crate::git::GitActionResponse>, ApiError> {
    let res = blocking(move || crate::git::drop_commit(&state, &req)).await?;
    Ok(Json(res))
}

async fn git_combined_diff(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Query(query): Query<crate::git::RepoQuery>,
) -> Result<Json<crate::git::CombinedDiffResponse>, ApiError> {
    let res =
        blocking(move || crate::git::combined_diff(&state, &query.host, query.repo.as_deref()))
            .await?;
    Ok(Json(res))
}

async fn terminal_create(
    State(state): State<Arc<AppState>>,
    _auth: Authed,
    Json(req): Json<TerminalCreateRequest>,
) -> Result<Json<TerminalCreateResponse>, ApiError> {
    let (id, expires) = blocking(move || {
        state.terminals.create(
            &state,
            &req.host,
            &req.path,
            req.cols,
            req.rows,
            req.shell.as_deref(),
        )
    })
    .await?;
    Ok(Json(TerminalCreateResponse { id, expires }))
}

fn static_response(bytes: &'static [u8], content_type: &'static str) -> Response {
    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

fn bytes_response(bytes: Vec<u8>, content_type: &'static str) -> Response {
    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

fn render_index_html(base_path: &str) -> Vec<u8> {
    let html = String::from_utf8_lossy(INDEX_HTML);
    let meta = format!(r#"<meta name="winc-base-path" content="{base_path}" />"#);
    let with_meta = html.replacen("</head>", &format!("    {meta}\n  </head>"), 1);
    if base_path.is_empty() {
        return with_meta.into_bytes();
    }
    with_meta
        .replace(
            r#"href="/icon.svg""#,
            &format!(r#"href="{base_path}/icon.svg""#),
        )
        .replace(
            r#"href="/manifest.webmanifest""#,
            &format!(r#"href="{base_path}/manifest.webmanifest""#),
        )
        .replace(r#"src="/app.js""#, &format!(r#"src="{base_path}/app.js""#))
        .replace(
            r#"href="/app.css""#,
            &format!(r#"href="{base_path}/app.css""#),
        )
        .into_bytes()
}

async fn index(State(state): State<Arc<AppState>>) -> Response {
    let base = crate::config::normalize_base_path(&state.config.base_path).unwrap_or_default();
    bytes_response(render_index_html(&base), "text/html; charset=utf-8")
}

async fn app_js() -> Response {
    static_response(APP_JS, "text/javascript; charset=utf-8")
}

async fn app_css() -> Response {
    static_response(APP_CSS, "text/css; charset=utf-8")
}

async fn icon_svg() -> Response {
    static_response(WINC_ICON_SVG, "image/svg+xml")
}

async fn manifest_webmanifest(State(state): State<Arc<AppState>>) -> Response {
    let base = crate::config::normalize_base_path(&state.config.base_path).unwrap_or_default();
    let manifest = serde_json::json!({
        "name": "Winc Web",
        "short_name": "Winc",
        "start_url": format!("{base}/"),
        "display": "standalone",
        "background_color": "#e9ebef",
        "theme_color": "#e9ebef",
        "icons": [{
            "src": format!("{base}/icon.svg"),
            "sizes": "any",
            "type": "image/svg+xml",
            "purpose": "any maskable"
        }]
    });
    bytes_response(
        manifest.to_string().into_bytes(),
        "application/manifest+json; charset=utf-8",
    )
}

async fn fallback(
    State(state): State<Arc<AppState>>,
    method: Method,
    uri: axum::http::Uri,
) -> Response {
    let base = crate::config::normalize_base_path(&state.config.base_path).unwrap_or_default();
    if method == Method::GET
        && let Some(sub) = strip_base_path(uri.path(), &base)
        && !sub.starts_with("/api/")
    {
        return index(State(state)).await;
    }
    ApiError::not_found("接口不存在").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::AuthState;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    fn test_state(auth_none: bool) -> Arc<AppState> {
        let mut config = crate::config::parse(crate::config::CONFIG_TEMPLATE).unwrap();
        config.hosts.push(crate::config::HostConfig {
            id: "devbox".to_owned(),
            label: None,
            target: "dev@example.com".to_owned(),
            root: "/srv/app".to_owned(),
            server_dir: None,
            compression: false,
            identity_file: None,
            env: Default::default(),
            watch: None,
            shell: None,
            lsp: Default::default(),
            forward_ports: Vec::new(),
        });
        let hash = if auth_none {
            None
        } else {
            Some(crate::auth::hash_password("secret").unwrap())
        };
        let auth = AuthState::new(hash, auth_none, false);
        let agents_dir = std::env::temp_dir().join(format!(
            "winc-web-test-agents-{}",
            crate::util::random_hex(8).unwrap()
        ));
        std::fs::create_dir_all(&agents_dir).unwrap();
        let hosts = Arc::new(crate::remote::HostManager::new(&config, agents_dir).unwrap());
        let versions = crate::files::VersionTable::new(std::time::Duration::from_secs(60), 16);
        Arc::new(AppState::new_for_test(config, auth, hosts, versions))
    }

    async fn body_json(response: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn auth_flow_and_csrf() {
        let app = router(test_state(false));
        let response = app
            .clone()
            .oneshot(Request::get("/api/me").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let response = app
            .clone()
            .oneshot(
                Request::post("/api/login")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"password":"secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let body = body_json(response).await;
        let csrf = body["csrfToken"].as_str().unwrap().to_owned();

        let response = app
            .clone()
            .oneshot(
                Request::get("/api/me")
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        // 缺少 CSRF token 的写请求被拒绝。
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/hosts/devbox/connect")
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        // 带 CSRF token 时到达处理函数（主机不存在 → 404）。
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/hosts/missing/connect")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        // 跨站 Origin 被拒绝。
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/logout")
                    .header("cookie", &cookie)
                    .header("origin", "https://evil.example")
                    .header("host", "localhost:8080")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn hosts_are_listed_and_static_assets_served() {
        let app = router(test_state(true));
        let response = app
            .clone()
            .oneshot(Request::get("/api/hosts").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body[0]["id"], "devbox");
        assert_eq!(body[0]["state"], "disconnected");

        let response = app
            .clone()
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .is_some()
        );

        let response = app
            .oneshot(Request::get("/some/spa/path").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn base_path_prefix_routes_redirects_and_rewrites_html() {
        let mut config = crate::config::parse(crate::config::CONFIG_TEMPLATE).unwrap();
        config.base_path = "/code-server".to_owned();
        let hash = crate::auth::hash_password("pw").unwrap();
        let auth = AuthState::new(Some(hash), false, false).with_cookie_path("/code-server");
        let limiter = Arc::new(crate::limit::Limiter::new(1));
        let state = Arc::new(AppState {
            hosts: Arc::new(
                crate::remote::HostManager::new(&config, std::path::PathBuf::from(".")).unwrap(),
            ),
            versions: crate::files::VersionTable::new(std::time::Duration::from_secs(60), 10),
            prefs: Arc::new(crate::prefs::PrefsStore::load(None)),
            git: Arc::new(crate::git::GitService::default()),
            searches: limiter.clone(),
            terminals: crate::terminal::TerminalRegistry::new(limiter.clone()),
            lsp: limiter,
            watches: Arc::new(crate::watch::WatchManager::new(
                std::time::Duration::from_millis(150),
            )),
            config,
            auth,
        });
        let app = router(state);

        // No trailing slash redirects permanently, preserving query string
        let resp = app
            .clone()
            .oneshot(
                Request::get("/code-server?folder=/tmp")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(
            resp.headers().get(header::LOCATION).unwrap(),
            "/code-server/?folder=/tmp"
        );

        // Index injects meta and rewrites assets
        let resp = app
            .clone()
            .oneshot(Request::get("/code-server/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = String::from_utf8(
            axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(body.contains(r#"name="winc-base-path" content="/code-server""#));
        assert!(body.contains(r#"src="/code-server/app.js""#));
        assert!(body.contains(r#"href="/code-server/app.css""#));
        assert!(body.contains(r#"href="/code-server/icon.svg""#));

        // Manifest reflects base_path
        let resp = app
            .clone()
            .oneshot(
                Request::get("/code-server/manifest.webmanifest")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let manifest = body_json(resp).await;
        assert_eq!(manifest["start_url"], "/code-server/");
        assert_eq!(manifest["icons"][0]["src"], "/code-server/icon.svg");

        // Prefixed SPA deep folder path serves rewritten index
        let resp = app
            .clone()
            .oneshot(
                Request::get("/code-server/home/user/proj")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Prefixed API route works; cookie uses Path=/code-server/
        let resp = app
            .clone()
            .oneshot(
                Request::post("/code-server/api/login")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"password":"pw"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let set_cookie = resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(set_cookie.contains("Path=/code-server/"));

        // Unprefixed route and unknown prefixed API return 404
        let resp = app
            .clone()
            .oneshot(Request::get("/api/me").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);

        let resp = app
            .oneshot(
                Request::get("/code-server/api/missing")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn origin_check_uses_public_origin_or_host() {
        let config = crate::config::parse(crate::config::CONFIG_TEMPLATE).unwrap();
        assert!(origin_allowed(
            &config,
            "http://localhost:8080",
            Some("localhost:8080")
        ));
        assert!(!origin_allowed(
            &config,
            "https://evil.example",
            Some("localhost:8080")
        ));
        let mut config = config;
        config.public_origin = Some("https://ide.example.com/".to_owned());
        assert!(origin_allowed(&config, "https://ide.example.com", None));
        assert!(!origin_allowed(
            &config,
            "http://localhost:8080",
            Some("localhost:8080")
        ));
    }
}
