//! 项目排除规则（`files.exclude`）的程序化读写：生成锚定的 gitignore 规则、在保留注释的
//! 前提下编辑配置文件原文，以及定位规则在原文中的位置。

use std::io;
use std::ops::Range;
use std::path::{Component, Path};

use crate::Json;
use crate::plugin::authoring::tree::{self, Node};

type Edit = (Range<usize>, String);

/// 返回 `target` 相对项目根 `root` 的锚定 gitignore 规则：文件为 `"/路径"`，文件夹（`is_dir`）
/// 为 `"/路径/"`。`target` 不在 `root` 下或就是 `root` 时返回 `None`。
///
/// 分隔符统一写成 `/`；`\`、`*`、`?`、`[`、`]` 按 gitignore 转义，使规则只匹配路径本身。
/// 规则固定以 `/` 开头，文件名以 `#` 或 `!` 开头也不会被当作注释或否定规则。
#[must_use]
pub fn exclude_pattern(root: &Path, target: &Path, is_dir: bool) -> Option<String> {
    let relative = target.strip_prefix(root).ok()?;
    let mut pattern = String::from("/");
    let mut empty = true;
    for component in relative.components() {
        let Component::Normal(part) = component else {
            continue;
        };
        if !empty {
            pattern.push('/');
        }
        empty = false;
        for ch in part.to_string_lossy().chars() {
            match ch {
                '\\' => pattern.push_str("\\\\"),
                '*' | '?' | '[' | ']' => {
                    pattern.push('\\');
                    pattern.push(ch);
                }
                _ => pattern.push(ch),
            }
        }
    }
    if empty {
        return None;
    }
    if is_dir {
        pattern.push('/');
    }
    Some(pattern)
}

/// 在配置文件原文 `text` 中编辑 `files.exclude`：先移除与 `remove` 精确相等的字符串元素，再把
/// `add` 中尚未出现、去重后的非空字符串按顺序追加到数组末尾（末尾的规则优先于前面的 `!` 否定
/// 规则）。其他键、未删除的元素和注释保持原样；元素删光且无新增时数组写成 `[]`。
///
/// 返回 `Ok(Some(新文本))` 表示有改动，没有实际变化时返回 `Ok(None)`。
///
/// # Errors
///
/// 原文不是合法的 JSONC、顶层不是对象、`files` 存在但不是对象、或 `files.exclude` 存在但不是
/// 数组时返回 [`io::ErrorKind::InvalidData`]。
pub fn edit_files_exclude(
    text: &str,
    add: &[String],
    remove: &[String],
) -> io::Result<Option<String>> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let (json, _) = Json::parse_jsonc(text).ok_or_else(invalid)?;
    let object = json.as_object().ok_or_else(invalid)?;
    if let Some(files) = object.get("files") {
        let files = files.as_object().ok_or_else(invalid)?;
        if let Some(exclude) = files.get("exclude") {
            exclude.as_array().ok_or_else(invalid)?;
        }
    }
    let root = tree::parse(text)
        .filter(|node| node.members().is_some())
        .ok_or_else(invalid)?;
    let mut edits = Vec::new();
    let files = root.get("files").filter(|node| node.members().is_some());
    let array = files
        .and_then(|files| files.get("exclude"))
        .filter(|node| node.items().is_some());
    let changed = match array {
        Some(array) => update_array(text, array, add, remove, &mut edits).ok_or_else(invalid)?,
        None => {
            let adds = pending_adds(add, &[]);
            if adds.is_empty() {
                false
            } else {
                match files {
                    Some(files) => {
                        let indent = child_indent(text, files);
                        insert_member(text, files, exclude_field(&adds, &indent), &mut edits);
                    }
                    None => {
                        let indent = child_indent(text, &root);
                        insert_member(text, &root, files_field(&adds, &indent), &mut edits);
                    }
                }
                true
            }
        }
    };
    if !changed {
        return Ok(None);
    }
    apply(text, &mut edits).map(Some).ok_or_else(invalid)
}

/// 返回 `files.exclude` 在配置文件原文 `text` 中的字节范围，供编辑器定位光标或选中。
///
/// 给出 `Some(pattern)` 且数组中有字符串值等于它的元素时，返回该元素的完整范围
/// （`node.start..node.end`，含首尾引号）；没有该元素时返回整个数组的范围；没有 `exclude` 键
/// 但有 `files` 对象时返回 `files` 对象起始花括号之后的位置；都没有时返回顶层 `{` 之后的位置。
/// 原文无法解析或顶层不是对象时返回 `None`。
#[must_use]
pub fn files_exclude_span(text: &str, pattern: Option<&str>) -> Option<Range<usize>> {
    let root = tree::parse(text)?;
    root.members()?;
    let files = root.get("files").filter(|node| node.members().is_some());
    let array = files
        .and_then(|files| files.get("exclude"))
        .filter(|node| node.items().is_some());
    if let (Some(pattern), Some(array)) = (pattern, array)
        && let Some(item) = array.items()?.iter().find(|n| n.as_str() == Some(pattern))
    {
        return Some(item.start..item.end);
    }
    if let Some(array) = array {
        return Some(array.start..array.end);
    }
    let object = files.unwrap_or(&root);
    let start = object.start + 1;
    Some(start..start)
}

/// 把 `add`/`remove` 应用到项目 `root` 的配置文件（[`crate::project_config_path`]）中的
/// `files.exclude`，返回是否写入了文件。文件不存在时按空配置新建；`add` 为空且文件不存在、或
/// 编辑后没有实际变化时不写盘。`root` 在远端主机上时经连接读写，须在后台线程调用（内部只做
/// 阻塞 IO）。
///
/// # Errors
///
/// 读取或写入失败，或现有内容无法安全编辑（见 [`edit_files_exclude`]）时返回错误，此时文件
/// 不变。
pub fn write_project_files_exclude(
    root: &Path,
    add: &[String],
    remove: &[String],
) -> io::Result<bool> {
    let path = crate::project_config_path(root);
    let text = match winc_backend::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if winc_backend::fs::is_absent(&e) => {
            if add.is_empty() {
                return Ok(false);
            }
            String::from("{}")
        }
        Err(e) => return Err(e),
    };
    let Some(out) = edit_files_exclude(&text, add, remove)? else {
        return Ok(false);
    };
    if winc_backend::is_remote(root) {
        winc_backend::fs::write(&path, out)?;
    } else {
        crate::files::write_atomic(&path, &out)?;
    }
    Ok(true)
}

/// `add` 中去掉空串、去掉已在 `kept` 中出现的串、批内去重后按原顺序保留的部分。
fn pending_adds(add: &[String], kept: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in add {
        if !item.is_empty() && !kept.contains(&item.as_str()) && !out.iter().any(|old| old == item)
        {
            out.push(item.clone());
        }
    }
    out
}

/// 在数组中移除与 `remove` 精确相等的字符串元素并在末尾追加 `add`，返回是否有改动；数组结构
/// 异常时返回 `None`。
fn update_array(
    text: &str,
    array: &Node,
    add: &[String],
    remove: &[String],
    edits: &mut Vec<Edit>,
) -> Option<bool> {
    let items = array.items()?;
    let strings: Vec<Option<&str>> = items.iter().map(Node::as_str).collect();
    let removed: Vec<bool> = strings
        .iter()
        .map(|s| s.is_some_and(|s| remove.iter().any(|r| r == s)))
        .collect();
    let kept: Vec<&str> = strings
        .iter()
        .zip(&removed)
        .filter_map(|(s, removed)| (!removed).then_some(*s).flatten())
        .collect();
    let adds = pending_adds(add, &kept);
    if !removed.iter().any(|r| *r) && adds.is_empty() {
        return Some(false);
    }
    let remaining = items.len() - removed.iter().filter(|r| **r).count();
    if remaining == 0 {
        // 所有元素都被删掉了（或数组原本为空）：整体重写内容。
        if adds.is_empty() {
            if !items.is_empty() {
                edits.push((array.start..array.end, String::from("[]")));
                return Some(true);
            }
            return Some(false);
        }
        let joined = adds
            .iter()
            .map(|s| Json::String(s.clone()).compact())
            .collect::<Vec<_>>()
            .join(", ");
        edits.push((array.start + 1..array.end - 1, joined));
        return Some(true);
    }
    let last = (0..items.len()).rposition(|i| !removed[i]);
    for (i, node) in items.iter().enumerate() {
        if removed[i] {
            edits.push((node.start..node.end, String::new()));
        }
        if removed[i] || last == Some(i) && i + 1 < items.len() {
            let end = items.get(i + 1).map_or(array.end - 1, |next| next.start);
            if let Some(at) = comma(text, node.end, end) {
                edits.push((at..at + 1, String::new()));
            }
        }
    }
    if !adds.is_empty() {
        let last = &items[last?];
        let separator = if text[array.start..array.end].contains('\n') {
            format!(",\n{}", line_indent(text, last.start))
        } else {
            String::from(", ")
        };
        let joined = adds
            .iter()
            .map(|s| Json::String(s.clone()).compact())
            .collect::<Vec<_>>()
            .join(&separator);
        edits.push((last.end..last.end, format!("{separator}{joined}")));
    }
    Some(true)
}

/// 跳过注释找到对象成员或数组元素之间的逗号。
fn comma(text: &str, from: usize, to: usize) -> Option<usize> {
    let mut rest = text.get(from..to)?.trim_start();
    loop {
        if rest.starts_with(',') {
            return Some(to - rest.len());
        }
        rest = if rest.starts_with("//") {
            rest.split_once(['\n', '\r'])?.1
        } else {
            rest.strip_prefix("/*")?.split_once("*/")?.1
        }
        .trim_start();
    }
}

/// `at` 所在行中 `at` 之前的空白；`at` 前同行有其他内容时视为没有缩进。
fn line_indent(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let indent = &text[start..at];
    if indent.trim().is_empty() { indent } else { "" }
}

/// 对象成员的缩进：跟随第一个成员的缩进，成员与 `{` 同行时用对象缩进再深一层。
fn child_indent(text: &str, object: &Node) -> String {
    let base = line_indent(text, object.start);
    if let Some(first) = object.members().and_then(|m| m.first()) {
        let indent = line_indent(text, first.key_start);
        if !indent.is_empty() {
            return indent.to_owned();
        }
    }
    format!("{base}  ")
}

/// `"exclude"` 字段的文本，`indent` 是这个键的缩进，数组项再深一层。
fn exclude_field(adds: &[String], indent: &str) -> String {
    let items = adds
        .iter()
        .map(|s| format!("{indent}  {}", Json::String(s.clone()).compact()))
        .collect::<Vec<_>>()
        .join(",\n");
    format!("\"exclude\": [\n{items}\n{indent}]")
}

/// 顶层 `"files"` 字段的文本，`indent` 是这个键的缩进。
fn files_field(adds: &[String], indent: &str) -> String {
    let inner = format!("{indent}  ");
    format!(
        "\"files\": {{\n{inner}{}\n{indent}}}",
        exclude_field(adds, &inner)
    )
}

/// 把字段插入对象：有成员时加在最后一个成员之后，空对象展开为多行。
fn insert_member(text: &str, object: &Node, field: String, edits: &mut Vec<Edit>) {
    match object.members().and_then(|m| m.last()) {
        Some(last) => {
            if let Some(value) = &last.value {
                let indent = child_indent(text, object);
                edits.push((value.end..value.end, format!(",\n{indent}{field}")));
            }
        }
        None => {
            let base = line_indent(text, object.start);
            let indent = format!("{base}  ");
            edits.push((
                object.start + 1..object.start + 1,
                format!("\n{indent}{field}\n{base}"),
            ));
        }
    }
}

/// 按字节位置倒序应用修改，结果必须仍是合法的 JSONC。
fn apply(text: &str, edits: &mut [Edit]) -> Option<String> {
    edits.sort_by_key(|(span, _)| std::cmp::Reverse((span.start, span.end)));
    let mut out = text.to_owned();
    let mut end = text.len();
    for (span, value) in edits {
        if span.end > end {
            return None;
        }
        end = span.start;
        out.replace_range(span.clone(), value);
    }
    Json::parse_jsonc(&out)?;
    Some(out)
}

#[cfg(test)]
mod tests;
