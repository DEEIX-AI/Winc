//! 选区只在用户执行菜单命令时读取。引用只插入路径，不自动展开文件内容。
use super::*;
use std::path::Component;

fn offset(body: &str, pos: &Json) -> Option<usize> {
    let line = usize::try_from(count(pos, "line")?).ok()?.checked_sub(1)?;
    let col = usize::try_from(count(pos, "column")?)
        .ok()?
        .checked_sub(1)?;
    let start = if line == 0 {
        0
    } else {
        body.match_indices('\n').nth(line - 1)?.0 + 1
    };
    let row = body[start..].split('\n').next()?;
    let byte = row
        .char_indices()
        .map(|(i, _)| i)
        .chain([row.len()])
        .nth(col)?;
    Some(start + byte)
}

fn selection(doc: &Json, root: &Path, expected: Option<&str>) -> Option<String> {
    if doc.get("remote").is_some_and(|r| *r != Json::Null) {
        return None;
    }
    let path = text(doc, "path");
    if expected != path && !paths::same(Path::new(expected?), Path::new(path?)) {
        return None;
    }
    let name = path.map_or_else(
        || text(doc, "name").unwrap_or("Untitled").to_owned(),
        |p| paths::relative(p, root),
    );
    let body = text(doc, "text")?;
    let mut out = String::new();
    for range in list(doc, "selections") {
        let start = range.get("start")?;
        let end = range.get("end")?;
        let snippet = body.get(offset(body, start)?..offset(body, end)?)?;
        if snippet.is_empty() {
            continue;
        }
        if snippet.len() > 40_000 || out.len() + snippet.len() > 40_000 {
            return None;
        }
        let fence = "~".repeat(
            3.max(
                snippet
                    .lines()
                    .map(|l| l.trim_start().chars().take_while(|c| *c == '~').count() + 1)
                    .max()
                    .unwrap_or(0),
            ),
        );
        let first = count(start, "line")?;
        let last = count(end, "line")? - u64::from(count(end, "column")? == 1);
        out.push_str(&format!(
            "{name} L{first}–{last}\n{fence}\n{snippet}\n{fence}\n\n"
        ));
    }
    (!out.is_empty() && out.chars().count() <= 10_000).then_some(out)
}

impl Host {
    pub(super) fn read_selection(&mut self, p: &Json) {
        if self.runner.is_none() {
            self.notify(self.tr("请先打开本机文件夹", "Open a local folder first"));
            return;
        }
        self.request("winc/getEditor", obj([("text", flag(true))]));
        self.editor_request = Some((
            self.next,
            p.get("context")
                .and_then(|c| text(c, "path"))
                .map(str::to_owned),
        ));
    }
    pub(super) fn reply(&mut self, msg: &Json) {
        let Some(id) = count(msg, "id") else {
            return;
        };
        if self.complete_undo(id, msg) {
            return;
        }
        if self.editor_request.as_ref().is_some_and(|r| r.0 == id) {
            let (_, path) = self.editor_request.take().unwrap();
            if let Some(draft) = msg
                .get("result")
                .and_then(|doc| selection(doc, &self.root, path.as_deref()))
            {
                self.create(draft);
            } else {
                self.notify(self.tr("请在原文档选择较短的代码（草稿上限 10000 字）", "Select a shorter excerpt in the original document (10,000 character draft limit)"));
            }
        }
    }
}

// 只补全草稿末尾的词。逐级列目录，避免在输入时遍历整个仓库。
fn query(draft: &str) -> Option<(usize, &str)> {
    let at = draft.rfind('@')?;
    if at > 0 && !draft[..at].ends_with(char::is_whitespace) {
        return None;
    }
    let value = &draft[at + 1..];
    let value = if let Some(v) = value.strip_prefix('"') {
        v
    } else if value.contains(char::is_whitespace) {
        return None;
    } else {
        value
    };
    (!value.contains(['"', '\\', '\n', '\r', ':'])).then_some((at, value))
}

pub(super) fn candidates(root: &Path, draft: &str) -> Vec<String> {
    let Some((_, q)) = query(draft) else {
        return vec![];
    };
    let (dir, leaf) = q.rfind('/').map_or(("", q), |i| q.split_at(i + 1));
    let mut folder = root.to_owned();
    for part in Path::new(dir).components() {
        let Component::Normal(name) = part else {
            return vec![];
        };
        if name.to_string_lossy().starts_with('.') {
            return vec![];
        }
        folder.push(name);
        if !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return vec![];
        }
    }
    let Ok(entries) = folder.read_dir() else {
        return vec![];
    };
    let leaf = leaf.to_lowercase();
    let mut hits = Vec::new();
    for e in entries.take(4096).flatten() {
        let Ok(name) = e.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.')
            || name.contains(['"', '\\', '@', ':'])
            || name.contains(char::is_control)
            || !name.to_lowercase().contains(&leaf)
        {
            continue;
        }
        let Ok(kind) = e.file_type() else {
            continue;
        };
        if kind.is_dir() || kind.is_file() {
            let suffix = if kind.is_dir() { "/" } else { "" };
            hits.push(format!("{dir}{name}{suffix}"));
        }
    }
    hits.sort_by_key(|v| {
        (
            !v[dir.len()..].to_lowercase().starts_with(&leaf),
            v.to_lowercase(),
        )
    });
    hits.truncate(6);
    hits
}

pub(super) fn insert(draft: &str, path: &str, browse: bool) -> Option<String> {
    let (at, _) = query(draft)?;
    let prefix = &draft[..at];
    let quoted = path.contains(char::is_whitespace);
    let left = if quoted { "\"" } else { "" };
    let right = if browse {
        ""
    } else if quoted {
        "\" "
    } else {
        " "
    };
    let result = format!("{prefix}@{left}{path}{right}");
    (result.chars().count() <= 10_000).then_some(result)
}
