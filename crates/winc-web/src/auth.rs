//! 认证：Argon2id 密码哈希、内存会话、CSRF token 与登录限速。

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::http::StatusCode;

use crate::error::ApiError;
use crate::util::random_hex;

/// Session Cookie 名称。
pub const COOKIE_NAME: &str = "winc_web_session";
/// 会话有效期（空闲滑动过期，8 小时）。
pub const SESSION_TTL: Duration = Duration::from_secs(8 * 60 * 60);
/// 内存中最多保留的会话数。
const MAX_SESSIONS: usize = 64;
/// 限速窗口内允许的失败次数。
const MAX_FAILURES: usize = 10;
/// 登录失败计数的窗口（5 分钟）。
const FAILURE_WINDOW: Duration = Duration::from_secs(5 * 60);

struct Session {
    csrf: String,
    created: Instant,
    expires: Instant,
}

/// 认证状态：密码哈希、会话表与登录失败限速。
pub struct AuthState {
    password_hash: Option<String>,
    auth_none: bool,
    cookie_secure: bool,
    cookie_path: String,
    sessions: Mutex<HashMap<String, Session>>,
    failures: Mutex<VecDeque<Instant>>,
}

impl AuthState {
    /// 创建认证状态。
    pub fn new(password_hash: Option<String>, auth_none: bool, cookie_secure: bool) -> Self {
        Self {
            password_hash,
            auth_none,
            cookie_secure,
            cookie_path: "/".to_owned(),
            sessions: Mutex::new(HashMap::new()),
            failures: Mutex::new(VecDeque::new()),
        }
    }

    /// 设置 Session Cookie 的 `Path` 属性（空前缀对应 `/`）。
    pub fn with_cookie_path(mut self, base_path: &str) -> Self {
        let trimmed = base_path.trim_end_matches('/');
        self.cookie_path = if trimmed.is_empty() {
            "/".to_owned()
        } else {
            format!("{trimmed}/")
        };
        self
    }

    /// 是否处于 `--auth none` 模式（由反向代理负责认证）。
    pub fn is_none(&self) -> bool {
        self.auth_none
    }

    /// 校验密码并创建会话，返回 `(session id, csrf token)`。
    ///
    /// # Errors
    ///
    /// 密码错误返回 401；失败次数过多返回 429。
    pub fn login(&self, password: &str) -> Result<(String, String), ApiError> {
        if self.auth_none {
            return self.create_session();
        }
        self.check_rate_limit()?;
        let valid = self
            .password_hash
            .as_deref()
            .is_some_and(|hash| verify_password(hash, password));
        if !valid {
            self.record_failure();
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "密码错误",
                false,
                None,
            ));
        }
        self.clear_failures();
        self.create_session()
    }

    /// 校验当前是否被限速。
    ///
    /// # Errors
    ///
    /// 窗口内失败次数达到上限时返回 429。
    pub fn check_rate_limit(&self) -> Result<(), ApiError> {
        let now = Instant::now();
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        while failures
            .front()
            .is_some_and(|t| now.duration_since(*t) >= FAILURE_WINDOW)
        {
            failures.pop_front();
        }
        if failures.len() >= MAX_FAILURES {
            let oldest = failures.front().copied().unwrap_or(now);
            let wait = FAILURE_WINDOW
                .saturating_sub(now.duration_since(oldest))
                .as_secs()
                .max(1);
            return Err(ApiError::rate_limited(wait));
        }
        Ok(())
    }

    fn record_failure(&self) {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        failures.push_back(Instant::now());
    }

    fn clear_failures(&self) {
        self.failures
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    fn create_session(&self) -> Result<(String, String), ApiError> {
        let id =
            random_hex(32).map_err(|error| ApiError::internal(format!("随机数不可用：{error}")))?;
        let csrf =
            random_hex(32).map_err(|error| ApiError::internal(format!("随机数不可用：{error}")))?;
        let now = Instant::now();
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.retain(|_, session| session.expires > now);
        if sessions.len() >= MAX_SESSIONS
            && let Some(oldest) = sessions
                .iter()
                .min_by_key(|(_, session)| session.created)
                .map(|(id, _)| id.clone())
        {
            sessions.remove(&oldest);
        }
        sessions.insert(
            id.clone(),
            Session {
                csrf: csrf.clone(),
                created: now,
                expires: now + SESSION_TTL,
            },
        );
        Ok((id, csrf))
    }

    /// 校验会话 id 并滑动续期，返回该会话的 CSRF token。
    pub fn authenticate(&self, session_id: &str) -> Option<String> {
        if self.auth_none {
            return Some(String::new());
        }
        let now = Instant::now();
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        match sessions.get_mut(session_id) {
            Some(session) if session.expires > now => {
                session.expires = now + SESSION_TTL;
                Some(session.csrf.clone())
            }
            Some(_) => {
                sessions.remove(session_id);
                None
            }
            None => None,
        }
    }

    /// 吊销会话。
    pub fn revoke(&self, session_id: &str) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(session_id);
    }

    /// 生成设置 Session Cookie 的 `Set-Cookie` 值。
    pub fn cookie_header(&self, session_id: &str) -> String {
        let mut value = format!(
            "{COOKIE_NAME}={session_id}; Path={}; HttpOnly; SameSite=Strict; Max-Age={}",
            self.cookie_path,
            SESSION_TTL.as_secs()
        );
        if self.cookie_secure {
            value.push_str("; Secure");
        }
        value
    }

    /// 生成清除 Session Cookie 的 `Set-Cookie` 值。
    pub fn clear_cookie_header(&self) -> String {
        let mut value = format!(
            "{COOKIE_NAME}=; Path={}; HttpOnly; SameSite=Strict; Max-Age=0",
            self.cookie_path
        );
        if self.cookie_secure {
            value.push_str("; Secure");
        }
        value
    }
}

/// 生成 Argon2id 密码哈希（PHC 字符串）。
///
/// # Errors
///
/// 系统随机数或 Argon2 失败时返回说明。
pub fn hash_password(password: &str) -> Result<String, String> {
    let salt_bytes =
        crate::util::random_bytes(16).map_err(|error| format!("随机数不可用：{error}"))?;
    let salt =
        SaltString::encode_b64(&salt_bytes).map_err(|error| format!("盐值编码失败：{error}"))?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| format!("密码哈希失败：{error}"))
}

/// 校验密码与 PHC 哈希是否匹配。
pub fn verify_password(hash: &str, password: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify_roundtrip() {
        let hash = hash_password("correct horse battery staple").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password(&hash, "correct horse battery staple"));
        assert!(!verify_password(&hash, "wrong password"));
        assert!(!verify_password("not-a-hash", "anything"));
    }

    #[test]
    fn session_login_authenticate_and_revoke() {
        let hash = hash_password("pw").unwrap();
        let auth = AuthState::new(Some(hash), false, false);
        assert!(auth.login("bad").is_err());
        let (sid, csrf) = auth.login("pw").unwrap();
        assert_eq!(auth.authenticate(&sid).as_deref(), Some(csrf.as_str()));
        assert!(auth.authenticate("unknown").is_none());
        assert!(auth.cookie_header(&sid).contains("HttpOnly"));
        auth.revoke(&sid);
        assert!(auth.authenticate(&sid).is_none());
    }

    #[test]
    fn login_failures_are_rate_limited() {
        let hash = hash_password("pw").unwrap();
        let auth = AuthState::new(Some(hash), false, false);
        for _ in 0..MAX_FAILURES {
            let _ = auth.login("bad");
        }
        let error = auth.login("pw").unwrap_err();
        assert_eq!(error.status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(error.code, "rateLimited");
    }

    #[test]
    fn auth_none_creates_sessions_without_password() {
        let auth = AuthState::new(None, true, false);
        let (sid, csrf) = auth.login("anything").unwrap();
        assert!(!sid.is_empty());
        assert!(!csrf.is_empty());
        assert!(auth.authenticate(&sid).is_some());
        assert_eq!(auth.authenticate("missing").as_deref(), Some(""));
    }
}
