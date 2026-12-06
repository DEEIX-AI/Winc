//! 缓存项目根目录的完整名称表。

use super::*;

/// 在后台读取的项目根目录名称。
#[derive(Debug)]
pub struct RootEntries {
    root: PathBuf,
    requested: Instant,
    names: HashSet<String>,
}

impl WindowInterface {
    pub(super) fn root_names(&self, root: Option<&Path>) -> Option<&HashSet<String>> {
        let entries = self.root.as_ref()?;
        (root == Some(entries.root.as_path())).then_some(&entries.names)
    }
}

impl App {
    pub(in crate::app) fn plugin_tracks_root(&self) -> bool {
        self.contributions()
            .is_some_and(|all| all.interface.project_files)
    }

    pub(in crate::app) fn plugin_root_changed(&mut self, rescan: bool, paths: &[PathBuf]) {
        if self.plugin_tracks_root()
            && self.editor.root().is_some_and(|root| {
                rescan
                    || paths
                        .iter()
                        .any(|path| path == root || path.parent() == Some(root))
            })
        {
            self.load_plugin_root();
        }
    }

    pub(in crate::app) fn load_plugin_root(&mut self) {
        let Some(plugins) = &mut self.plugins else {
            return;
        };
        let ui = &mut plugins.interface;
        let root = self
            .editor
            .root()
            .filter(|_| plugins.active.interface.project_files);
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
        let root = root.to_path_buf();
        let load = move || {
            let names = fs::read_dir(&root)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .map(|entry| {
                    winc_editor::file_name(&entry.path()).map_or_else(
                        || entry.name.to_string_lossy().into_owned(),
                        |name| name.into_owned(),
                    )
                })
                .collect();
            RootEntries {
                root,
                requested,
                names,
            }
        };
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(UserEvent::PluginRootEntries(load()));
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
