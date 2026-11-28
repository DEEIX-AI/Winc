//! Editor context, auto-context, and local file navigation for the Codex panel.

use std::path::{Component, Path};
use std::rc::Rc;

use super::*;

const MAX_CHANGES: usize = 256;
const MAX_TURN_CHANGES: usize = 64;

pub(crate) struct Attachment {
    path: String,
    first: usize,
    last: usize,
    text: String,
    dirty: bool,
    selection: bool,
    body_omitted: bool,
}

impl Attachment {
    pub(super) fn new(
        path: String,
        first: usize,
        last: usize,
        text: String,
        dirty: bool,
        selection: bool,
    ) -> Self {
        Self {
            path,
            first,
            last,
            text,
            dirty,
            selection,
            body_omitted: false,
        }
    }

    pub(super) fn reference(path: String, line: usize, dirty: bool) -> Self {
        Self {
            path,
            first: line,
            last: line,
            text: String::new(),
            dirty,
            selection: false,
            body_omitted: true,
        }
    }

    pub(super) fn key(&self) -> (&str, usize, usize) {
        (&self.path, self.first, self.last)
    }

    pub(super) fn path_str(&self) -> &str {
        &self.path
    }

    pub(crate) fn label(&self) -> String {
        let name = Path::new(&self.path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&self.path);
        self.format_with_name(name)
    }

    pub(crate) fn label_with_disambiguation(&self, all: &[Rc<Self>]) -> String {
        let my_name = Path::new(&self.path)
            .file_name()
            .and_then(|n| n.to_str());
        let duplicate = my_name.is_some_and(|name| {
            all.iter()
                .filter(|other| {
                    Path::new(&other.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        == Some(name)
                })
                .count()
                > 1
        });
        if duplicate
            && let Some(parent) = Path::new(&self.path)
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
            && let Some(name) = my_name
        {
            return self.format_with_name(&format!("{parent}/{name}"));
        }
        self.label()
    }

    fn format_with_name(&self, name: &str) -> String {
        if self.selection {
            if self.first == self.last {
                format!("{name}:{}", self.first)
            } else {
                format!("{name}:{}-{}", self.first, self.last)
            }
        } else {
            name.to_owned()
        }
    }

    #[cfg(test)]
    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    pub(super) fn append_to(&self, prompt: &mut String) {
        use std::fmt::Write;
        if self.body_omitted {
            let suffix = if self.dirty { " (unsaved)" } else { "" };
            let _ = write!(
                prompt,
                "\n\nActive editor file: {} (line {}){suffix}",
                self.path, self.first
            );
            return;
        }
        let source = if self.dirty {
            "unsaved editor buffer"
        } else {
            "editor buffer"
        };
        let _ = write!(
            prompt,
            "\n\nEditor context: {}:{}–{} ({source}, {} UTF-8 bytes)\n{}",
            self.path,
            self.first,
            self.last,
            self.text.len(),
            self.text,
        );
    }
}

/// A project-local path reference in an agent response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    path: PathBuf,
    line: Option<usize>,
    column: Option<usize>,
}

impl Link {
    pub(crate) fn from_path(path: PathBuf) -> Self {
        Self {
            path,
            line: None,
            column: None,
        }
    }

    pub(crate) fn parse(raw: &str, explicit: bool) -> Option<Self> {
        let raw = raw.trim_matches(|c: char| c.is_whitespace() || "\u{60}[]()<>,;\"'".contains(c));
        let raw = if let Some(url) = raw.strip_prefix("file://") {
            if !url.starts_with('/') {
                return None;
            }
            url
        } else {
            raw
        };
        if raw.is_empty() || raw.contains("://") || raw.starts_with('#') || raw.len() > 4096 {
            return None;
        }
        let (raw, anchor) = raw.split_once('#').map_or((raw, None), |(path, anchor)| {
            let line = anchor
                .strip_prefix('L')
                .and_then(|anchor| anchor.split('-').next())
                .and_then(|line| line.parse::<usize>().ok());
            (path, line)
        });
        let numeric_suffix = |value: &str| {
            let (left, right) = value.rsplit_once(':')?;
            Some((left.len(), right.parse::<usize>().ok()?.checked_sub(1)?))
        };
        let (mut path, mut line, mut column) = (raw, anchor.and_then(|at| at.checked_sub(1)), None);
        if line.is_none()
            && let Some((len, at)) = numeric_suffix(raw)
        {
            path = &raw[..len];
            line = Some(at);
            if let Some((len, at)) = numeric_suffix(path) {
                path = &path[..len];
                column = line;
                line = Some(at);
            }
        }
        if !explicit && line.is_none() && !path.contains(['/', '\\']) {
            return None;
        }
        let decoded = crate::app::preview::markdown::percent_decode(path);
        let path = PathBuf::from(decoded.trim_end_matches('.'));
        (!path.as_os_str().is_empty()).then_some(Self { path, line, column })
    }
}

pub(super) fn project_path(root: &Path, path: &Path) -> Option<PathBuf> {
    let full = root.join(path);
    let relative = full.strip_prefix(root).ok()?;
    if relative.as_os_str().is_empty()
        || relative.components().any(|c| c == Component::ParentDir)
        || winc_backend::is_remote(&full)
    {
        return None;
    }
    Some(full)
}

fn attachment(doc: &winc_editor::Document, root: &Path, selection: bool) -> Option<Attachment> {
    let path = doc
        .path
        .as_ref()?
        .strip_prefix(root)
        .ok()?
        .to_str()?
        .to_owned();
    let rope = doc.text().rope()?;
    let (start, end) = if selection {
        (doc.selection.from(), doc.selection.to())
    } else {
        (0, rope.len_chars())
    };
    if start == end || rope.char_to_byte(end) - rope.char_to_byte(start) >= MAX_BODY {
        return None;
    }
    Some(Attachment::new(
        path,
        rope.char_to_line(start) + 1,
        rope.char_to_line(end - 1) + 1,
        rope.slice(start..end).to_string(),
        doc.is_dirty(),
        selection,
    ))
}

#[derive(Default)]
pub(crate) struct Change {
    pub(crate) reported: bool,
    pub(crate) stat: Option<LineChanges>,
}

impl Conversation {
    fn record_change(
        map: &mut BTreeMap<PathBuf, Change>,
        path: PathBuf,
        reported: bool,
        stat: Option<LineChanges>,
    ) {
        if let Some(current) = map.get_mut(&path) {
            current.reported |= reported;
            if let Some(stat) = stat {
                let total = current.stat.get_or_insert_default();
                total.added += stat.added;
                total.removed += stat.removed;
            }
        } else if map.len() < MAX_CHANGES {
            map.insert(path, Change { reported, stat });
        }
    }

    pub(super) fn note_change(
        &mut self,
        turn: &TurnKey,
        path: PathBuf,
        reported: bool,
        stat: Option<LineChanges>,
    ) {
        if self.change_turn.as_ref() != Some(turn) {
            self.change_turn = Some(turn.clone());
            self.changes.clear();
        }
        Self::record_change(&mut self.changes, path.clone(), reported, stat);
        self.note_turn_change(turn, path, reported, stat);
    }

    pub(super) fn note_turn_change(
        &mut self,
        turn: &TurnKey,
        path: PathBuf,
        reported: bool,
        stat: Option<LineChanges>,
    ) {
        let had_turn = self.turn_changes.contains_key(turn);
        let map = self.turn_changes.entry(turn.clone()).or_default();
        Self::record_change(map, path, reported, stat);
        if !had_turn {
            self.turn_change_order.push_back(turn.clone());
            while self.turn_change_order.len() > MAX_TURN_CHANGES {
                if let Some(old) = self.turn_change_order.pop_front() {
                    self.turn_changes.remove(&old);
                }
            }
        }
    }

    pub(super) fn store_checkpoint(&mut self, turn: TurnKey, checkpoint: revert::TurnCheckpoint) {
        let had_turn = self.turn_checkpoints.contains_key(&turn);
        self.turn_checkpoints.insert(turn.clone(), checkpoint);
        if !had_turn {
            self.turn_checkpoint_order.push_back(turn);
            while self.turn_checkpoint_order.len() > revert::MAX_TURN_CHECKPOINTS {
                if let Some(old) = self.turn_checkpoint_order.pop_front() {
                    self.turn_checkpoints.remove(&old);
                }
            }
        }
    }
}

impl App {
    /// Returns the active editor file attachment for Auto-context when enabled and within project.
    pub(super) fn active_auto_context(&self) -> Option<Attachment> {
        let panel = self.agent.as_ref()?;
        if panel.standalone || !panel.auto_context || !self.agent_matches_workspace(panel) {
            return None;
        }
        let ws = self
            .editor
            .workspace
            .as_ref()
            .filter(|ws| !winc_backend::is_remote(&ws.root))?;
        let doc = self.editor.active()?;
        let selection = !doc.selection.is_empty();
        if let Some(attached) = attachment(doc, &ws.root, selection) {
            return Some(attached);
        }
        let rel = doc
            .path
            .as_ref()?
            .strip_prefix(&ws.root)
            .ok()?
            .to_str()?
            .to_owned();
        if !doc.holds_file_text() {
            return None;
        }
        let line = doc
            .text()
            .rope()
            .map_or(1, |rope| rope.char_to_line(doc.selection.head) + 1);
        Some(Attachment::reference(rel, line, doc.is_dirty()))
    }

    /// Returns the short filename label for the Auto-context pill when an editor file is active.
    pub(crate) fn active_auto_context_file_name(&self, panel: &Panel) -> Option<String> {
        if panel.standalone || !self.agent_matches_workspace(panel) {
            return None;
        }
        let ws = self
            .editor
            .workspace
            .as_ref()
            .filter(|ws| !winc_backend::is_remote(&ws.root))?;
        let doc = self.editor.active().filter(|doc| doc.holds_file_text())?;
        let rel = doc.path.as_ref()?.strip_prefix(&ws.root).ok()?;
        let name = rel.file_name().and_then(|n| n.to_str()).or_else(|| rel.to_str())?;
        Some(name.to_owned())
    }

    pub(in crate::app) fn agent_attach(&mut self, selection: bool) {
        let attached = self
            .editor
            .workspace
            .as_ref()
            .filter(|ws| !winc_backend::is_remote(&ws.root))
            .and_then(|ws| {
                self.editor
                    .active()
                    .and_then(|doc| attachment(doc, &ws.root, selection))
            });
        let Some(attached) = attached else {
            self.flash(t!("agent-no-context"));
            return;
        };
        if !self.agent.as_ref().is_some_and(|panel| panel.shown) {
            self.toggle_agent();
        }
        if self.agent_project_matches()
            && let Some(panel) = &mut self.agent
        {
            panel.clear_history_focus();
            panel.push_attachment(attached);
            self.focus = Focus::Agent;
            self.request_redraw();
        }
    }

    pub(in crate::app) fn agent_workspace_changes(&mut self, paths: &[PathBuf]) {
        let Some(panel) = &mut self.agent else { return };
        let Some(root) = &panel.root else { return };
        if !panel.any_active() {
            return;
        }
        let paths: Vec<_> = paths
            .iter()
            .filter_map(|path| project_path(root, path))
            .collect();
        for session in panel.conversations.values_mut() {
            if let Some(turn) = session.running.clone() {
                for path in &paths {
                    if path
                        .strip_prefix(root)
                        .is_ok_and(|name| !name.starts_with(".git"))
                    {
                        session.note_change(&turn, path.clone(), false, None);
                    }
                }
            }
        }
    }

    pub(super) fn agent_open_link(&mut self, link: Link, diff: bool) {
        let Some(root) = self.agent.as_ref().and_then(|panel| panel.root.clone()) else {
            return;
        };
        let Some(path) = project_path(&root, &link.path) else {
            self.flash(t!("agent-invalid-path"));
            return;
        };
        let Some(proxy) = self.link.proxy.clone() else {
            self.finish_agent_link(root, secure_path(path), link, diff);
            return;
        };
        winc_editor::background::spawn_blocking(move || {
            let _ = proxy.send_event(UserEvent::AgentPath(root, secure_path(path), link, diff));
        });
    }

    pub(in crate::app) fn finish_agent_link(
        &mut self,
        root: PathBuf,
        real: Option<PathBuf>,
        link: Link,
        diff: bool,
    ) {
        let matches_agent = self
            .agent
            .as_ref()
            .is_some_and(|panel| panel.root.as_deref() == Some(root.as_path()))
            || self
                .agent_peer
                .as_ref()
                .is_some_and(|panel| panel.root.as_deref() == Some(root.as_path()));
        if !matches_agent && self.editor.workspace.as_ref().map(|ws| &ws.root) != Some(&root) {
            self.flash(t!("agent-project-changed"));
            return;
        }
        let Some(path) = real.filter(|p| project_path(&root, p).is_some()) else {
            self.flash(t!("agent-invalid-path"));
            return;
        };
        if diff {
            self.fetch_changes(&path, super::super::git::Target::Open);
        } else {
            self.open_path_then(&path, move |app| {
                if let Some(line) = link.line {
                    app.go_to(line, link.column.unwrap_or(0), 0);
                }
            });
        }
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "agent links are restricted to the local project"
)]
fn secure_path(path: PathBuf) -> Option<PathBuf> {
    if let Ok(real) = winc_config::files::canonicalize(&path) {
        return (!real.is_dir()).then_some(real);
    }
    // A removed file still has a Git diff. Resolve the existing parent.
    let parent = winc_config::files::canonicalize(path.parent()?).ok()?;
    if path.symlink_metadata().is_ok() {
        return None;
    }
    Some(parent.join(path.file_name()?))
}

pub(super) fn reported_changes(root: &Path, item: &Item) -> Vec<(PathBuf, Option<LineChanges>)> {
    item.files
        .iter()
        .enumerate()
        .filter_map(|(i, path)| {
            Some((
                project_path(root, path)?,
                item.file_stats.get(i).copied().flatten(),
            ))
        })
        .collect()
}

pub(crate) fn reported_files(root: Option<&Path>, files: &[PathBuf]) -> Vec<PathBuf> {
    root.map_or_else(Vec::new, |root| {
        files
            .iter()
            .filter_map(|path| project_path(root, path))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_local_references_and_rejects_remote_urls_and_traversal() {
        let link = Link::parse("src/lib.rs:15:3", false).unwrap();
        assert_eq!(link.path, Path::new("src/lib.rs"));
        assert_eq!((link.line, link.column), (Some(14), Some(2)));
        let link = Link::parse("file:///winc/src/a%20b.rs#L23-L25", true).unwrap();
        assert_eq!(link.path, Path::new("/winc/src/a b.rs"));
        assert_eq!(link.line, Some(22));
        assert!(Link::parse("https://example.org/src/lib.rs", true).is_none());
        assert!(Link::parse("file://host/winc/a", true).is_none());
        assert!(project_path(Path::new("/winc"), Path::new("../escape")).is_none());
    }
}
