//! 选区只在用户执行菜单命令时读取。引用只插入路径，不自动展开文件内容。
use super::*;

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

// 只补全草稿末尾的词。
pub(super) fn query(draft: &str) -> Option<(usize, &str)> {
    // 路径自身也可能包含 @（例如 packages/@scope/），只从合法的触发点开始。
    let at = draft.rmatch_indices('@').find_map(|(at, _)| {
        (at == 0
            || draft[..at].ends_with(char::is_whitespace)
            || draft[..at].ends_with('"')
            || draft[..at].ends_with(|c: char| ('\u{3400}'..='\u{9fff}').contains(&c)))
        .then_some(at)
    })?;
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

pub(super) fn reference(path: &str) -> String {
    if path.contains(char::is_whitespace) {
        format!("@\"{path}\"")
    } else {
        format!("@{path}")
    }
}
