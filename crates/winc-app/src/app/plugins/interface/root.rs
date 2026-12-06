//! 在后台检查项目根目录下存在哪些 `projectFiles` 路径。

use std::collections::HashMap;

use winc_backend::fs::Kind;
use winc_config::plugin::segment_matches;

use super::*;

/// 一次检查最多列出的目录数。
const MAX_LISTED_DIRECTORIES: usize = 256;

/// 在后台检查的项目根目录：存在的路径模式及检查时列出过的目录。
#[derive(Debug)]
pub struct RootEntries {
    root: PathBuf,
    requested: Instant,
    matched: HashSet<String>,
    listed: HashSet<PathBuf>,
}

impl WindowInterface {
    pub(super) fn root_names(&self, root: Option<&Path>) -> Option<&HashSet<String>> {
        let entries = self.root.as_ref()?;
        (root == Some(entries.root.as_path())).then_some(&entries.matched)
    }
}

/// 列出的一项：名称、完整路径及能否进入下一层。
type Listing = Vec<(String, PathBuf, bool)>;

fn list(dir: &Path) -> Listing {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| {
            let path = entry.path();
            let name = winc_editor::file_name(&path).map_or_else(
                || entry.name.to_string_lossy().into_owned(),
                |name| name.into_owned(),
            );
            (name, path, matches!(entry.kind, Kind::Dir | Kind::Symlink))
        })
        .collect()
}

/// 逐段匹配 `patterns`，每个目录至多列出一次，返回存在的模式及列出过的目录。
fn scan(root: &Path, patterns: &BTreeSet<String>) -> (HashSet<String>, HashSet<PathBuf>) {
    let mut listings: HashMap<PathBuf, Listing> = HashMap::new();
    let mut matched = HashSet::new();
    for pattern in patterns {
        let segments: Vec<&str> = pattern.split('/').collect();
        let mut frontier = vec![root.to_path_buf()];
        for (index, segment) in segments.iter().enumerate() {
            let last = index + 1 == segments.len();
            let mut next = Vec::new();
            for dir in &frontier {
                if !listings.contains_key(dir) {
                    if listings.len() >= MAX_LISTED_DIRECTORIES {
                        continue;
                    }
                    listings.insert(dir.clone(), list(dir));
                }
                next.extend(
                    listings[dir]
                        .iter()
                        .filter(|(name, _, enter)| {
                            (last || *enter) && segment_matches(segment, name)
                        })
                        .map(|(_, path, _)| path.clone()),
                );
            }
            frontier = next;
            if frontier.is_empty() {
                break;
            }
        }
        if !frontier.is_empty() {
            matched.insert(pattern.clone());
        }
    }
    (matched, listings.into_keys().collect())
}

impl App {
    pub(in crate::app) fn plugin_tracks_root(&self) -> bool {
        self.contributions()
            .is_some_and(|all| !all.interface.project_files.is_empty())
    }

    /// 变化涉及上次检查列出过的目录或其中的一项时重新检查。
    pub(in crate::app) fn plugin_root_changed(&mut self, rescan: bool, paths: &[PathBuf]) {
        if !self.plugin_tracks_root() {
            return;
        }
        let Some(root) = self.editor.root() else {
            return;
        };
        let listed = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.interface.root.as_ref())
            .map(|entries| &entries.listed);
        let touches = |path: &PathBuf| {
            path == root
                || path.parent() == Some(root)
                || listed.is_some_and(|listed| {
                    listed.contains(path) || path.parent().is_some_and(|dir| listed.contains(dir))
                })
        };
        if rescan || paths.iter().any(touches) {
            self.load_plugin_root();
        }
    }

    pub(in crate::app) fn load_plugin_root(&mut self) {
        let Some(plugins) = &mut self.plugins else {
            return;
        };
        let ui = &mut plugins.interface;
        let patterns = plugins.active.interface.project_files.clone();
        let root = self.editor.root().filter(|_| !patterns.is_empty());
        if ui
            .root
            .as_ref()
            .is_some_and(|entries| Some(entries.root.as_path()) != root)
        {
            ui.root = None;
        }
        let Some(root) = root else {
            ui.root_requested = None;
            return;
        };
        let requested = Instant::now();
        ui.root_requested = Some((root.to_path_buf(), requested));
        ui.root_patterns.clone_from(&patterns);
        let root = root.to_path_buf();
        let load = move || {
            let (matched, listed) = scan(&root, &patterns);
            RootEntries {
                root,
                requested,
                matched,
                listed,
            }
        };
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(UserEvent::PluginRootEntries(Box::new(load())));
            });
        } else {
            self.receive_plugin_root(load());
        }
    }

    pub(in crate::app) fn receive_plugin_root(&mut self, entries: RootEntries) {
        let Some(plugins) = &mut self.plugins else {
            return;
        };
        let ui = &mut plugins.interface;
        if ui.root_requested.as_ref().is_some_and(|(root, requested)| {
            *root == entries.root && *requested == entries.requested
        }) && self.editor.root() == Some(entries.root.as_path())
        {
            ui.root = Some(entries);
            ui.invalidate_buttons();
            self.request_redraw();
        }
    }
}
