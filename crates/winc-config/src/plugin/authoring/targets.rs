//! 检查菜单、按钮、快捷键与对话框按钮运行的目标是否存在。

use crate::Json;
use crate::plugin::Plugin;
use crate::plugin::issue::{Found, Reason, Report, Step};

/// 返回清单中指向不存在的命令或对话框的目标。`builtin` 判断名称是否为内置命令，为 `None` 时不带
/// 点号的名称都当作内置命令，也不报告遮住内置命令的目标。
///
/// 以本插件标识和点号开头的目标须是本插件中有效的命令或对话框。不含点号的命令目标须是本插件的
/// 命令或内置命令。其他带点号的命令可能来自别的插件，不报告。片段目标所在的片段文件不在清单中，
/// 不检查。不含点号的命令目标同时是内置命令和本插件的命令时运行本插件的命令，报告为警告。
pub(super) fn unknown(
    root: &Json,
    plugin: &Plugin,
    builtin: Option<&dyn Fn(&str) -> bool>,
) -> Vec<Found> {
    let known = builtin.is_some();
    let builtin = |id: &str| builtin.map_or(!id.contains('.'), |builtin| builtin(id));
    let prefix = format!("{}.", plugin.id);
    let local = |id: &str| plugin.commands.iter().any(|command| command.id == id);
    let command = |id: &str| {
        builtin(id)
            || id
                .strip_prefix(&prefix)
                .map_or(id.contains('.') || local(id), local)
    };
    let dialog = |id: &str| {
        id.strip_prefix(&prefix)
            .is_none_or(|local| plugin.dialogs.iter().any(|dialog| dialog.id == local))
    };
    let mut report = Report::default();
    let mut check = |steps: Vec<Step>, target: &str| {
        let reason = if let Some(id) = target.strip_prefix("dialog:") {
            (!dialog(id)).then(|| (Reason::UnknownDialog(target.to_owned()), true))
        } else if target.starts_with("snippet:") {
            None
        } else if known && builtin(target) && local(target) {
            Some((Reason::ShadowsBuiltin(target.to_owned()), false))
        } else {
            (!command(target)).then(|| (Reason::UnknownCommand(target.to_owned()), true))
        };
        if let Some((reason, error)) = reason {
            report.path(root, steps, false, reason, error);
        }
    };
    let entries = |field: &str| {
        let items = (root.as_object())
            .and_then(|root| root.get("contributes")?.as_object()?.get(field)?.as_array());
        items.into_iter().flatten().enumerate()
    };
    let base = |field: &str, index: usize| {
        vec![
            Step::Key("contributes".to_owned()),
            Step::Key(field.to_owned()),
            Step::Index(index),
        ]
    };
    for field in ["menus", "buttons", "keybindings"] {
        for (index, item) in entries(field) {
            if let Some(target) = target(item) {
                let mut steps = base(field, index);
                steps.push(Step::Key("command".to_owned()));
                check(steps, target);
            }
        }
    }
    for (index, item) in entries("dialogs") {
        let Some(item) = item.as_object() else {
            continue;
        };
        let rows = item.get("fields").and_then(Json::as_array);
        for (row, value) in rows.into_iter().flatten().enumerate() {
            if let Some(target) = target(value) {
                let mut steps = base("dialogs", index);
                steps.push(Step::Key("fields".to_owned()));
                steps.push(Step::Index(row));
                steps.push(Step::Key("command".to_owned()));
                check(steps, target);
            }
        }
        let footer = item.get("footer").and_then(Json::as_object);
        let left = footer.and_then(|footer| footer.get("left"));
        let right = footer.and_then(|footer| footer.get("right")?.as_array());
        if let Some(target) = left.and_then(target) {
            let mut steps = base("dialogs", index);
            steps.extend(["footer", "left", "command"].map(|key| Step::Key(key.to_owned())));
            check(steps, target);
        }
        for (at, value) in right.into_iter().flatten().enumerate() {
            if let Some(target) = target(value) {
                let mut steps = base("dialogs", index);
                steps.extend(["footer", "right"].map(|key| Step::Key(key.to_owned())));
                steps.push(Step::Index(at));
                steps.push(Step::Key("command".to_owned()));
                check(steps, target);
            }
        }
    }
    report.found
}

/// 返回条目的 `command` 字符串。
fn target(item: &Json) -> Option<&str> {
    item.as_object()?.get("command")?.as_str()
}
