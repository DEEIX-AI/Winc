//! 用户偏好持久化（`GET /api/prefs`、`PUT /api/prefs`）。
//!
//! 保存在配置文件同目录的 `prefs.json` 中（原子替换写入），存储主题、字号、布局、编辑器/终端/Git
//! 偏好、快捷键方案及最近打开的目录。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value};

use crate::error::ApiError;

/// 偏好文件最大字节数（1 MiB）。
const MAX_PREFS_BYTES: usize = 1024 * 1024;

/// 线程安全的用户偏好存储。
pub struct PrefsStore {
    path: Option<PathBuf>,
    data: Mutex<Map<String, Value>>,
}

impl PrefsStore {
    /// 从指定路径加载偏好文件；文件不存在或为空时初始化为空对象。
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut data = Map::new();
        if let Some(p) = &path
            && let Ok(bytes) = std::fs::read(p)
            && bytes.len() <= MAX_PREFS_BYTES
            && let Ok(Value::Object(map)) = serde_json::from_slice(&bytes)
        {
            data = map;
        }
        Self {
            path,
            data: Mutex::new(data),
        }
    }

    /// 根据网关配置文件路径推导偏好文件路径（同目录下的 `prefs.json`）。
    pub fn path_for_config(config_path: &Path) -> PathBuf {
        match config_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join("prefs.json"),
            _ => PathBuf::from("prefs.json"),
        }
    }

    /// 返回当前偏好对象。
    pub fn get(&self) -> Value {
        let guard = self.data.lock().unwrap_or_else(|e| e.into_inner());
        Value::Object(guard.clone())
    }

    /// 合并更新偏好对象（浅合并顶层字段；传 `null` 删除对应键）并原子落盘。
    ///
    /// # Errors
    ///
    /// 输入不是 JSON 对象、序列化后超过 1 MiB，或写入磁盘失败时返回错误。
    pub fn update(&self, patch: Value) -> Result<Value, ApiError> {
        let Value::Object(patch_map) = patch else {
            return Err(ApiError::invalid("偏好设置必须是 JSON 对象"));
        };
        let next = {
            let mut guard = self.data.lock().unwrap_or_else(|e| e.into_inner());
            for (k, v) in patch_map {
                if v.is_null() {
                    guard.remove(&k);
                } else {
                    guard.insert(k, v);
                }
            }
            guard.clone()
        };
        let json = Value::Object(next);
        let bytes = serde_json::to_vec_pretty(&json)
            .map_err(|error| ApiError::internal(format!("序列化偏好失败：{error}")))?;
        if bytes.len() > MAX_PREFS_BYTES {
            return Err(ApiError::too_large("偏好数据超过 1 MiB 上限"));
        }
        if let Some(path) = &self.path {
            write_atomic(path, &bytes)?;
        }
        Ok(json)
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            ApiError::internal(format!("创建偏好目录 {} 失败：{error}", parent.display()))
        })?;
    }
    let suffix = crate::util::random_hex(6).unwrap_or_else(|_| format!("{}", std::process::id()));
    let tmp = path.with_extension(format!("json.tmp.{suffix}"));
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp)
            .map_err(|error| ApiError::internal(format!("创建临时偏好文件失败：{error}")))?;
        file.write_all(bytes)
            .map_err(|error| ApiError::internal(format!("写入临时偏好文件失败：{error}")))?;
    }
    if let Err(error) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(ApiError::internal(format!("保存偏好文件失败：{error}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_merge_and_persist() {
        let dir = std::env::temp_dir().join(format!(
            "winc-web-prefs-test-{}",
            crate::util::random_hex(8).unwrap()
        ));
        let file = dir.join("prefs.json");
        let store = PrefsStore::load(Some(file.clone()));
        assert_eq!(store.get(), serde_json::json!({}));

        let updated = store
            .update(serde_json::json!({ "colorMode": "light", "lightTheme": "winc-day" }))
            .unwrap();
        assert_eq!(updated["colorMode"], "light");

        let reloaded = PrefsStore::load(Some(file.clone()));
        assert_eq!(reloaded.get()["lightTheme"], "winc-day");

        let cleared = reloaded
            .update(serde_json::json!({ "lightTheme": null, "uiFontSize": 14 }))
            .unwrap();
        assert!(cleared.get("lightTheme").is_none());
        assert_eq!(cleared["uiFontSize"], 14);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
