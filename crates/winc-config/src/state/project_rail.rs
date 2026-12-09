//! 项目栏的持久状态。

use std::path::PathBuf;

use crate::json::Json;

/// 项目栏中的工作区和自定义显示信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectEntry {
    /// 用来打开工作区的目录或项目文件。
    pub path: PathBuf,
    /// 用户设置的显示名。
    pub name: Option<String>,
    /// 用户设置的短标签。
    pub label: Option<String>,
}

/// 项目栏的顺序及当前选择。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectRail {
    /// 按项目栏中的顺序排列。
    pub entries: Vec<ProjectEntry>,
    /// 上次显示的工作区。
    pub active: Option<PathBuf>,
}

impl ProjectRail {
    pub(super) fn read(value: Option<&Json>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let text = |item: &Json, key: &str| {
            item.get(key)?
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let mut entries: Vec<ProjectEntry> = Vec::new();
        for item in value
            .get("entries")
            .and_then(Json::as_array)
            .unwrap_or_default()
        {
            let Some(path) = text(item, "path").map(PathBuf::from) else {
                continue;
            };
            if !entries.iter().any(|entry| entry.path == path) {
                entries.push(ProjectEntry {
                    path,
                    name: text(item, "name"),
                    label: text(item, "label"),
                });
            }
        }
        let active = text(value, "active")
            .map(PathBuf::from)
            .filter(|path| entries.iter().any(|entry| &entry.path == path));
        Self { entries, active }
    }

    pub(super) fn json(&self) -> Json {
        let path = |p: &std::path::Path| Json::String(p.to_string_lossy().into_owned());
        let entries = self.entries.iter().map(|entry| {
            let mut fields = vec![("path", path(&entry.path))];
            for (key, value) in [("name", &entry.name), ("label", &entry.label)] {
                if let Some(value) = value {
                    fields.push((key, Json::String(value.clone())));
                }
            }
            Json::object(fields)
        });
        let mut fields = vec![("entries", Json::Array(entries.collect()))];
        if let Some(active) = &self.active {
            fields.push(("active", path(active)));
        }
        Json::object(fields)
    }
}
