//! 运行清单解析并把每个问题定位到清单文字中的键或值。
//!
//! 解析给出的问题是本地化文字，这里按清单中的条目生成同样的文字，相等时采用该条目的位置。

use std::ops::Range;

use winc_i18n::t;

use crate::Json;
use crate::plugin::inputs::{candidate_count_message, candidate_path_message};
use crate::plugin::keys::{CONTRIBUTION_FIELDS, ROOT_FIELDS};
use crate::plugin::{MAX_DIALOG_FIELDS, MAX_DIALOG_FOOTER_RIGHT, MAX_DIALOGS, MAX_INPUTS, Plugin};

use super::schema::{self, Alt};
use super::tree::{Node, Value};
use super::{Lines, Problem};

/// 检查清单文字，返回按位置排序的问题。
///
/// 每个解析问题对应一项，能找到对应的键或值时位于该处，否则位于第 1 行。另外对解析时忽略的
/// 未知键各报告一项警告。
pub fn check(text: &str, winc_version: &str) -> Vec<Problem> {
    let lines = Lines::new(text);
    let root = match Json::parse_jsonc_with_line(text) {
        Ok((root, _)) => root,
        Err(line) => {
            let span = lines.line(line.saturating_sub(1));
            let message = t!("config-plugin-invalid", field = "plugin.json");
            return vec![lines.problem(span, true, message)];
        }
    };
    let tree = super::tree::parse(text);
    let mut problems = Vec::new();
    let first_line = 0..0;
    match Plugin::from_json(&root, winc_version) {
        Err(message) => {
            let span = tree.as_ref().and_then(|tree| fatal_span(tree, &message));
            problems.push(lines.problem(span.unwrap_or(first_line), true, message));
        }
        Ok(plugin) if !plugin.problems.is_empty() => {
            let targets = tree
                .as_ref()
                .map(|tree| targets(text, tree))
                .unwrap_or_default();
            for message in plugin.problems {
                let (span, error) = targets
                    .iter()
                    .find(|target| target.message == message)
                    .map_or((first_line.clone(), true), |target| {
                        (target.span(), target.error)
                    });
                problems.push(lines.problem(span, error, message));
            }
        }
        Ok(_) => {}
    }
    if let Some(tree) = &tree {
        let mut ignored = Vec::new();
        ignored_keys(tree, &[schema::root()], &mut ignored);
        for (span, key) in ignored {
            let message = t!("config-run-unsupported-key", key = key);
            problems.push(lines.problem(span, false, message));
        }
    }
    problems.sort_by_key(|problem| (problem.start, problem.end));
    problems
}

/// 清单整体无效时，返回原因所指的顶层键或权限条目。
fn fatal_span(tree: &Node, message: &str) -> Option<Range<usize>> {
    for field in ROOT_FIELDS {
        if t!("config-plugin-invalid", field = *field) == message {
            let member = tree.member(field)?;
            return Some(
                member
                    .value
                    .as_ref()
                    .map_or(member.key_start..member.key_end, |value| {
                        value.start..value.end
                    }),
            );
        }
    }
    let permissions = tree.get("permissions")?.items()?;
    permissions.iter().find_map(|item| {
        let compact = item.to_json()?.compact();
        (t!(
            "config-plugin-unknown-permission",
            permission = compact.as_str()
        ) == message)
            .then_some(item.start..item.end)
    })
}

/// 一个可能的问题文字及其位置。
struct Target<'a> {
    message: String,
    span: Range<usize>,
    error: bool,
    /// 条目无效时，按结构说明在条目中查找具体位置。
    entry: Option<(&'a Node, Vec<&'static Json>)>,
}

impl Target<'_> {
    fn span(&self) -> Range<usize> {
        self.entry
            .as_ref()
            .and_then(|(node, schemas)| violation(node, schemas))
            .unwrap_or_else(|| self.span.clone())
    }
}

fn push(out: &mut Vec<Target<'_>>, message: String, span: Range<usize>, error: bool) {
    out.push(Target {
        message,
        span,
        error,
        entry: None,
    });
}

fn node_span(node: &Node) -> Range<usize> {
    node.start..node.end
}

/// 按 `contributes` 中的各项生成解析可能报告的问题文字。
fn targets<'a>(text: &str, tree: &'a Node) -> Vec<Target<'a>> {
    let mut out = Vec::new();
    let Some(member) = tree.member("contributes") else {
        return out;
    };
    let Some(contributes) = member.value.as_ref() else {
        return out;
    };
    let Some(fields) = contributes.members() else {
        let message = t!("config-plugin-invalid", field = "contributes");
        push(&mut out, message, node_span(contributes), true);
        return out;
    };
    let top = schema::view(&[schema::root()], tree.members().unwrap_or_default(), None);
    let view = schema::view(&top.child("contributes"), fields, None);
    let mut entries = Vec::new();
    for member in fields {
        let field = member.key.as_str();
        let known = CONTRIBUTION_FIELDS.contains(&field);
        let span = match (&member.value, known) {
            (Some(value), true) => node_span(value),
            _ => member.key_start..member.key_end,
        };
        push(
            &mut out,
            t!("config-plugin-invalid", field = field),
            span,
            known,
        );
        let Some(items) = member.value.as_ref().and_then(Node::items) else {
            continue;
        };
        let schemas = schema::items(&view.child(field));
        for (index, entry) in items.iter().enumerate() {
            entries.push((field, index + 1, entry, schemas.clone()));
        }
    }
    for (field, index, entry, schemas) in entries {
        entry_targets(text, field, index, entry, &mut out);
        out.push(Target {
            message: t!("config-plugin-invalid-entry", field = field, index = index),
            span: entry.start..entry.end,
            error: true,
            entry: Some((entry, schemas)),
        });
    }
    out
}

/// 生成 `contributes.<field>` 第 `index` 项（从 1 开始）可能引起的问题文字。
fn entry_targets(text: &str, field: &str, index: usize, entry: &Node, out: &mut Vec<Target<'_>>) {
    let mut push = |message: String, span: Range<usize>, error: bool| {
        push(out, message, span, error);
    };
    let span = node_span(entry);
    let limit = MAX_INPUTS;
    let message = t!(
        "config-plugin-input-limit",
        field = field,
        index = index,
        limit = limit
    );
    push(message, span.clone(), true);
    let limit = MAX_DIALOGS;
    let message = t!(
        "config-plugin-dialog-limit",
        field = field,
        index = index,
        limit = limit
    );
    push(message, span.clone(), true);
    let value_span = |key: &str| entry.get(key).map(node_span);
    if let Some(default) = entry.get("default").filter(|_| field == "inputs")
        && let Some(items) = default.items()
    {
        push(
            candidate_count_message(field, index),
            node_span(default),
            true,
        );
        for item in items {
            if let Some(path) = item.to_json() {
                push(
                    candidate_path_message(field, index, &path),
                    node_span(item),
                    true,
                );
            }
        }
    }
    if let Some(span) = value_span("fields") {
        let limit = MAX_DIALOG_FIELDS;
        let message = t!(
            "config-plugin-dialog-field-limit",
            field = field,
            index = index,
            limit = limit
        );
        push(message, span, true);
    }
    if let Some(right) = entry.get("footer").and_then(|footer| footer.get("right")) {
        let limit = MAX_DIALOG_FOOTER_RIGHT;
        let message = t!(
            "config-plugin-dialog-button-limit",
            field = field,
            index = index,
            limit = limit
        );
        push(message, node_span(right), true);
    }
    for member in entry.members().unwrap_or_default() {
        let span = member
            .value
            .as_ref()
            .map_or(member.key_start..member.key_end, node_span);
        let key = member.key.as_str();
        let message = t!(
            "config-plugin-invalid-command-field",
            field = key,
            index = index
        );
        push(message, span, true);
    }
    let mut strings = Vec::new();
    collect_strings(entry, &mut strings);
    for node in strings {
        let Some(value) = node.as_str() else { continue };
        let raw = text.get(node.start..node.end).unwrap_or_default();
        for name in variables(value) {
            let written = format!("${{{name}}}");
            let span = raw.find(&written).map_or(node_span(node), |at| {
                node.start + at..node.start + at + written.len()
            });
            if let Some(key) = name.strip_prefix("setting:") {
                push(
                    t!("config-plugin-unknown-setting", field = field, key = key),
                    span.clone(),
                    true,
                );
            }
            if let Some(key) = name.strip_prefix("input:") {
                push(
                    t!("config-plugin-unknown-input", field = field, key = key),
                    span.clone(),
                    true,
                );
            }
            push(
                t!("config-plugin-unknown-variable", field = field, name = name),
                span,
                true,
            );
        }
    }
    let when_span = || {
        let when = entry.get("when");
        let settings = when.is_some_and(|when| when.get("settings").is_some());
        let run_on_save = entry.get("runOnSave").filter(|_| !settings);
        run_on_save.or(when).map_or(span.clone(), node_span)
    };
    if let Some(command) = entry.get("command").and_then(Node::as_str) {
        let command_span = value_span("command").unwrap_or(span.clone());
        let message = t!(
            "config-plugin-secret-reference",
            field = field,
            command = command
        );
        push(message, command_span.clone(), true);
        let message = t!(
            "config-plugin-uncovered-command",
            field = field,
            command = command
        );
        push(message, command_span, true);
        let message = t!("config-plugin-when-setting", field = field, entry = command);
        push(message, when_span(), true);
    }
    if let Some(id) = entry.get("id").and_then(Node::as_str) {
        for key in ["command", "args", "cwd", "output"] {
            if let Some(span) = value_span(key) {
                let message = t!("config-plugin-secret-reference", field = key, command = id);
                push(message, span, true);
            }
        }
        let message = t!("config-plugin-when-setting", field = field, entry = id);
        push(message, when_span(), true);
    }
    if let Some(key) = entry.get("key").and_then(Node::as_str) {
        let message = t!("config-plugin-when-setting", field = field, entry = key);
        push(message, when_span(), true);
    }
}

/// 收集值中的全部字符串节点。
fn collect_strings<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
    match &node.value {
        Value::String(..) => out.push(node),
        Value::Object(members, _) => {
            for value in members.iter().filter_map(|member| member.value.as_ref()) {
                collect_strings(value, out);
            }
        }
        Value::Array(items, _) => {
            for item in items {
                collect_strings(item, out);
            }
        }
        Value::Word(_) => {}
    }
}

/// 返回文字中每个 `${...}` 的内容。
fn variables(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices("${").filter_map(|(at, _)| {
        let rest = &text[at + 2..];
        rest.find('}').map(|end| &rest[..end])
    })
}

/// 收集解析时忽略的键：不在结构说明中、所在对象也不拒绝未知键。
fn ignored_keys(node: &Node, schemas: &[&'static Json], out: &mut Vec<(Range<usize>, String)>) {
    match &node.value {
        Value::Object(members, _) => {
            let view = schema::view(schemas, members, None);
            if !view.object {
                return;
            }
            for member in members {
                if view.field(&member.key).is_none() && view.extra.is_empty() {
                    if !view.closed && !view.mentioned.contains(member.key.as_str()) {
                        out.push((member.key_start..member.key_end, member.key.clone()));
                    }
                    continue;
                }
                if let Some(value) = &member.value {
                    ignored_keys(value, &view.child(&member.key), out);
                }
            }
        }
        Value::Array(items, _) => {
            let schemas = schema::items(schemas);
            for item in items {
                ignored_keys(item, &schemas, out);
            }
        }
        Value::String(..) | Value::Word(_) => {}
    }
}

/// 返回值中第一处不符合结构说明的键或值的范围。
fn violation(node: &Node, schemas: &[&'static Json]) -> Option<Range<usize>> {
    if schemas.is_empty() {
        return None;
    }
    let kind = node.kind();
    let alts: Vec<Alt> = schema::all_alts(schemas)
        .into_iter()
        .filter(|alt| schema::alt_allows(alt, kind))
        .collect();
    if alts.is_empty() {
        return Some(node_span(node));
    }
    match &node.value {
        Value::Object(members, _) => {
            let view = schema::view(schemas, members, None);
            for member in members {
                let key = member.key_start..member.key_end;
                let child = match view.field(&member.key) {
                    Some(field) => field.schemas.clone(),
                    None if !view.extra.is_empty() => view.extra.clone(),
                    None if view.closed || view.mentioned.contains(member.key.as_str()) => {
                        return Some(key);
                    }
                    None => continue,
                };
                if let Some(span) = member.value.as_ref().and_then(|v| violation(v, &child)) {
                    return Some(span);
                }
            }
            (view.alts.iter())
                .all(|alt| schema::missing(alt, members).is_some())
                .then(|| node.start..node.start + 1)
        }
        Value::Array(items, _) => {
            if !alts.iter().any(|alt| schema::length_fits(alt, items.len())) {
                return Some(node_span(node));
            }
            let schemas = schema::items(schemas);
            items.iter().find_map(|item| violation(item, &schemas))
        }
        Value::String(..) | Value::Word(_) => {
            (!alts.iter().any(|alt| schema::scalar_fits(alt, node))).then(|| node_span(node))
        }
    }
}
