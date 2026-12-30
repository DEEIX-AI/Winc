//! 配置选项、工具调用等在会话文件中的写法，与协议里的写法基本一致。

use winc_config::Json;

use super::{
    Choice, ConfigOption, Content, Location, PermissionKind, PermissionOption, PlanEntry,
    PlanStatus, Status, Tool, ToolKind,
};
use crate::json::{count, list, string, text};

impl Tool {
    /// 会话文件中的写法。
    pub(crate) fn save(&self) -> Json {
        let mut fields = vec![
            ("title", string(&self.title)),
            ("kind", string(self.kind.name())),
            (
                "status",
                string(match self.status {
                    Status::Cancelled => "cancelled",
                    other => other.name(),
                }),
            ),
            (
                "content",
                Json::Array(self.content.iter().map(save_content).collect()),
            ),
            (
                "locations",
                Json::Array(self.locations.iter().map(save_location).collect()),
            ),
        ];
        if self.mcp {
            fields.push(("mcp", Json::Bool(true)));
        }
        Json::object(fields)
    }

    /// 从会话文件读回；字段不对时为 `None`。
    pub(crate) fn load(value: &Json) -> Option<Self> {
        let status = match text(value, "status") {
            Some("cancelled") => Status::Cancelled,
            Some(status) => Status::parse(Some(status))?,
            None => Status::Completed,
        };
        Some(Self {
            title: text(value, "title")?.to_owned(),
            kind: ToolKind::parse(text(value, "kind")),
            status,
            content: list(value, "content")
                .iter()
                .filter_map(load_content)
                .collect(),
            locations: list(value, "locations")
                .iter()
                .filter_map(load_location)
                .collect(),
            mcp: value.get("mcp").and_then(Json::as_bool) == Some(true),
        })
    }
}

/// 一段内容的写法。
fn save_content(content: &Content) -> Json {
    match content {
        Content::Text(text) => Json::object([("type", string("text")), ("text", string(text))]),
        Content::Diff { path, old, new } => Json::object([
            ("type", string("diff")),
            ("path", string(path)),
            ("old", old.as_deref().map(string).unwrap_or(Json::Null)),
            ("new", string(new)),
        ]),
        Content::Other => Json::object([("type", string("other"))]),
    }
}

/// 读回一段内容。
fn load_content(value: &Json) -> Option<Content> {
    match text(value, "type")? {
        "text" => Some(Content::Text(text(value, "text")?.to_owned())),
        "diff" => Some(Content::Diff {
            path: text(value, "path")?.to_owned(),
            old: text(value, "old").map(str::to_owned),
            new: text(value, "new").unwrap_or_default().to_owned(),
        }),
        _ => Some(Content::Other),
    }
}

/// 一个文件位置的写法。
fn save_location(location: &Location) -> Json {
    Json::object([
        ("path", string(&location.path)),
        (
            "line",
            location
                .line
                .map(|line| Json::Number(f64::from(line)))
                .unwrap_or(Json::Null),
        ),
    ])
}

/// 读回一个文件位置。
fn load_location(value: &Json) -> Option<Location> {
    Some(Location {
        path: text(value, "path")?.to_owned(),
        line: count(value, "line").map(|line| u32::try_from(line).unwrap_or(u32::MAX)),
    })
}

impl ConfigOption {
    /// 会话文件中的写法。
    pub(crate) fn save(&self) -> Json {
        let values = self
            .values
            .iter()
            .map(|value| {
                Json::object([
                    ("value", string(&value.value)),
                    ("name", string(&value.name)),
                    (
                        "description",
                        value
                            .description
                            .as_deref()
                            .map(string)
                            .unwrap_or(Json::Null),
                    ),
                ])
            })
            .collect();
        Json::object([
            ("id", string(&self.id)),
            ("name", string(&self.name)),
            (
                "category",
                self.category.as_deref().map(string).unwrap_or(Json::Null),
            ),
            (
                "current",
                self.current.as_deref().map(string).unwrap_or(Json::Null),
            ),
            ("legacy", Json::Bool(self.legacy)),
            ("options", Json::Array(values)),
        ])
    }

    /// 从会话文件读回。
    pub(crate) fn load(value: &Json) -> Self {
        let id = text(value, "id").unwrap_or_default().to_owned();
        let values = list(value, "options")
            .iter()
            .filter_map(|item| {
                Some(Choice {
                    value: text(item, "value")?.to_owned(),
                    name: text(item, "name").unwrap_or_default().to_owned(),
                    description: text(item, "description").map(str::to_owned),
                })
            })
            .collect();
        Self {
            name: text(value, "name").unwrap_or(&id).to_owned(),
            category: text(value, "category").map(str::to_owned),
            current: text(value, "current").map(str::to_owned),
            legacy: value.get("legacy").and_then(Json::as_bool) == Some(true),
            id,
            values,
        }
    }
}

impl PermissionOption {
    /// 会话文件中的写法。
    pub(crate) fn save(&self) -> Json {
        Json::object([
            ("id", string(&self.id)),
            ("name", string(&self.name)),
            ("kind", string(self.kind.name())),
        ])
    }

    /// 从会话文件读回。
    pub(crate) fn load(value: &Json) -> Option<Self> {
        Some(Self {
            id: text(value, "id")?.to_owned(),
            name: text(value, "name").unwrap_or_default().to_owned(),
            kind: PermissionKind::parse(text(value, "kind")),
        })
    }
}

impl PlanEntry {
    /// 会话文件中的写法。
    pub(crate) fn save(&self) -> Json {
        let status = match self.status {
            PlanStatus::Pending => "pending",
            PlanStatus::InProgress => "in_progress",
            PlanStatus::Completed => "completed",
        };
        Json::object([
            ("content", string(&self.content)),
            ("status", string(status)),
        ])
    }

    /// 从会话文件读回。
    pub(crate) fn load(value: &Json) -> Option<Self> {
        Some(Self {
            content: text(value, "content")?.to_owned(),
            status: match text(value, "status") {
                Some("in_progress") => PlanStatus::InProgress,
                Some("completed") => PlanStatus::Completed,
                _ => PlanStatus::Pending,
            },
        })
    }
}
