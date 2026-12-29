//! 按任务收集工具明确报告的文本差异。只有与发送前摘要一致、连续且仍在磁盘上的修改才能撤销。
use super::*;
use crate::acp::{Content, Status, ToolKind};
use sha2::{Digest, Sha256};
use std::{fs, time::Instant};

const LIMIT: usize = 256 * 1024;
type Hash = [u8; 32];

pub(super) struct Baseline {
    start: usize,
    hashes: BTreeMap<PathBuf, Hash>,
}

impl Baseline {
    pub(super) fn capture(task: &Task) -> Self {
        // 不将工作区副本写入会话。达到时间或字节预算后，未覆盖的文件只能查看。
        let mut hashes = BTreeMap::new();
        let mut budget = 32 << 20;
        let start = Instant::now();
        for entry in ignore::WalkBuilder::new(&task.cwd)
            .require_git(false)
            .follow_links(false)
            .build()
            .take(12_000)
            .flatten()
        {
            if start.elapsed() > Duration::from_millis(200) || budget == 0 {
                break;
            }
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let path = entry.path();
            if let Some(bytes) = read(path)
                && let Ok(rel) = path.strip_prefix(&task.cwd)
            {
                budget = usize::saturating_sub(budget, bytes.len());
                hashes.insert(rel.to_owned(), Sha256::digest(bytes).into());
            }
        }
        Self {
            start: task.timeline.entries().len(),
            hashes,
        }
    }
}

fn read(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > LIMIT as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= LIMIT).then_some(bytes)
}

fn relative(root: &Path, path: &str) -> Option<PathBuf> {
    use std::path::Component;
    let path = Path::new(path);
    let rel = if path.is_absolute() {
        path.strip_prefix(root)
            .or_else(|_| {
                path.strip_prefix(
                    winc_config::files::canonicalize(root).unwrap_or_else(|_| root.to_owned()),
                )
            })
            .ok()?
    } else {
        path
    };
    if rel.as_os_str().is_empty()
        || !rel
            .components()
            .all(|c| matches!(c, Component::Normal(name) if !name.eq_ignore_ascii_case(".git")))
    {
        return None;
    }
    Some(rel.to_owned())
}

#[derive(Default)]
pub(super) struct Review {
    baseline: Option<Baseline>,
    pub(super) files: BTreeMap<PathBuf, File>,
    pub(super) confirm: Option<String>,
    pub(super) writing: Option<(u64, PathBuf)>,
}

pub(super) struct File {
    pub(super) token: String,
    old: Option<String>,
    new: String,
    pub(super) safe: bool,
}

impl Review {
    pub(super) fn pending(&self) -> bool {
        self.writing.is_some()
    }

    pub(super) fn begin(&mut self, baseline: Baseline) {
        self.confirm = None;
        for (path, file) in &mut self.files {
            // 两轮之间用户可能已编辑同一文件。后一轮的工具记录不能替代实际基线。
            file.safe &=
                baseline.hashes.get(path) == Some(&Hash::from(Sha256::digest(file.new.as_bytes())));
        }
        self.baseline = Some(baseline);
    }

    pub(super) fn finish(&mut self, task: &Task) {
        if task.turn.is_some() {
            return;
        }
        let Some(base) = self.baseline.take() else {
            return;
        };
        for entry in task.timeline.entries().iter().skip(base.start) {
            let Entry::Tool { tool, .. } = entry else {
                continue;
            };
            if tool.status != Status::Completed {
                continue;
            }
            for content in &tool.content {
                let Content::Diff { path, old, new } = content else {
                    continue;
                };
                let Some(rel) = relative(&task.cwd, path) else {
                    continue;
                };
                if new.len() > LIMIT || old.as_ref().is_some_and(|s| s.len() > LIMIT) {
                    self.files.remove(&rel);
                    continue;
                }
                if self.files.len() >= 100 && !self.files.contains_key(&rel) {
                    continue;
                }
                let mut safe = tool.kind == ToolKind::Edit && old.is_some();
                let original = if let Some(prev) = self.files.remove(&rel) {
                    safe &= prev.safe && old.as_ref() == Some(&prev.new);
                    prev.old
                } else {
                    safe &= old.as_ref().is_some_and(|s| {
                        base.hashes.get(&rel) == Some(&Hash::from(Sha256::digest(s.as_bytes())))
                    });
                    old.clone()
                };
                if original.as_ref() != Some(new) {
                    self.files.insert(
                        rel,
                        File {
                            token: crate::store::fresh_id(),
                            old: original,
                            new: new.clone(),
                            safe,
                        },
                    );
                }
            }
        }
        for (rel, file) in &mut self.files {
            file.safe &= current(&task.cwd, rel, &file.new);
        }
    }
}

fn current(root: &Path, rel: &Path, new: &str) -> bool {
    let path = root.join(rel);
    let Ok(base) = winc_config::files::canonicalize(root) else {
        return false;
    };
    winc_config::files::canonicalize(&path).is_ok_and(|p| p == base.join(rel))
        && read(&path).is_some_and(|v| v == new.as_bytes())
}

impl Host {
    fn render_task(&mut self, key: &str) {
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .filter(|(_, t)| t.task == key)
            .map(|(&id, _)| id)
            .collect();
        for tab in tabs {
            self.render(tab);
        }
    }

    pub(super) fn review_action(&mut self, key: &str, id: &str) {
        let Some((op, token)) = id
            .strip_prefix("taskfile-")
            .and_then(|id| id.split_once('-'))
        else {
            return;
        };
        let Some(review) = self
            .reviews
            .get_mut(key)
            .filter(|r| !r.pending() && r.baseline.is_none())
        else {
            return;
        };
        let Some((rel, file)) = review.files.iter().find(|(_, f)| f.token == token) else {
            return;
        };
        let rel = rel.clone();
        match op {
            "diff" => {
                let (old, new) = (file.old.clone().unwrap_or_default(), file.new.clone());
                self.diff(&rel.to_string_lossy(), &old, &new);
                return;
            }
            "accept" => {
                review.files.remove(&rel);
                review.confirm = None;
            }
            "cancel" => review.confirm = None,
            "undo" if file.safe => review.confirm = Some(token.to_owned()),
            "confirm" if file.safe && review.confirm.as_deref() == Some(token) => {
                let Some(task) = self.runner.as_ref().and_then(|r| r.task(key)) else {
                    return;
                };
                let Some(old) = file.old.as_ref() else {
                    return;
                };
                review.confirm = None;
                let path = task.cwd.join(&rel);
                let params = obj([
                    ("path", s(path.to_string_lossy())),
                    ("expected", s(&file.new)),
                    ("text", s(old)),
                ]);
                if task.cwd != self.root
                    || !current(&task.cwd, &rel, &file.new)
                    || params.compact().len() > 1_040_000
                {
                    self.notify(self.tr(
                        "内容已变化或过大，未撤销",
                        "File changed or too large. Undo skipped.",
                    ));
                } else {
                    review.writing = Some((self.next + 1, rel));
                    self.request("winc/replaceIfUnchanged", params);
                }
            }
            _ => return,
        }
        self.render_task(key);
    }

    pub(super) fn complete_undo(&mut self, id: u64, msg: &Json) -> bool {
        let Some((key, review)) = self
            .reviews
            .iter_mut()
            .find(|(_, r)| r.writing.as_ref().is_some_and(|w| w.0 == id))
        else {
            return false;
        };
        let key = key.clone();
        let (_, rel) = review.writing.take().unwrap();
        if matches!(msg.get("result"), Some(Json::Object(_))) && msg.get("error").is_none() {
            review.files.remove(&rel);
            if let Some(r) = &mut self.runner {
                r.measure(&key);
            }
            self.notify(self.tr(
                "已撤销该文件的任务改动",
                "Task changes undone for this file",
            ));
        } else {
            self.notify(self.tr(
                "撤销失败，请检查未保存编辑、文件变化、工作区和编辑权限",
                "Undo failed. Check unsaved edits, file changes, workspace and edit permission.",
            ));
        }
        self.render_task(&key);
        true
    }
}
