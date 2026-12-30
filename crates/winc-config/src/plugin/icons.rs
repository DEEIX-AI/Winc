//! 按钮与菜单项可用的 Winc 内置图标。

use crate::Json;

use super::issue::{Issue, Reason};

/// 内置图标的名称，清单中写作 `winc:<name>`。
pub const BUILTIN_ICONS: &[&str] = &[
    "run",
    "launch",
    "stop",
    "pause",
    "restart",
    "refresh",
    "sync",
    "debug",
    "test",
    "check",
    "task",
    "checklist",
    "build",
    "hammer",
    "settings",
    "configure",
    "package",
    "deploy",
    "terminal",
    "script",
    "export",
    "upload",
    "download",
    "format",
    "lint",
    "diff",
    "search",
    "filter",
    "clean",
    "delete",
    "history",
    "clock",
    "info",
    "warning",
    "error",
    "help",
    "code",
    "file",
    "file-code",
    "document",
    "folder",
    "open",
    "preview",
    "markdown",
    "server",
    "cloud",
    "globe",
    "database",
    "git-branch",
    "git-commit",
    "tag",
    "link",
    "copy",
    "save",
    "key",
    "lock",
    "list",
    "layers",
    "cpu",
    "archive",
    "unarchive",
    "container",
    "send",
    "share",
    "generate",
    "print",
    "add",
    "edit",
    "fork",
    "mcp",
    "think",
    "move",
];

/// 读取 `winc:<name>` 形式的内置图标。值不以 `winc:` 开头时返回 `None`。
pub(super) fn builtin(value: &Json) -> Option<Result<&'static str, Issue>> {
    let name = value.as_str()?.strip_prefix("winc:")?;
    let found = BUILTIN_ICONS.iter().find(|icon| **icon == name).copied();
    Some(found.ok_or_else(|| Reason::UnknownIcon(name.to_owned()).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 结构说明里列出的内置图标与解析用的名单一致，顺序也相同。
    #[test]
    fn schema_lists_every_builtin_icon_in_order() {
        let schema = crate::Json::parse(&super::super::authoring::schema()).unwrap();
        let listed: Vec<&str> = schema
            .get("$defs")
            .and_then(|defs| defs.get("builtinIcon"))
            .and_then(|icon| icon.get("enum"))
            .and_then(crate::Json::as_array)
            .expect("结构说明列出内置图标")
            .iter()
            .filter_map(crate::Json::as_str)
            .collect();
        let names: Vec<String> = BUILTIN_ICONS
            .iter()
            .map(|name| format!("winc:{name}"))
            .collect();
        assert_eq!(listed, names);
    }
}
