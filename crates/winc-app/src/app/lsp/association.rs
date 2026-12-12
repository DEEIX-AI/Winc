//! 文档首次查找服务器时按命令选择导航来源。

use std::path::Path;
use std::sync::Arc;

use winc_editor::format::ToolPlace;

use super::*;

#[derive(Debug)]
pub(super) struct PendingOrigin {
    pub(super) path: PathBuf,
    wake: u64,
    /// 查找完成前停用的项目，待确定根目录后逐项核对。
    revoked: Vec<(PathBuf, u64)>,
}

impl PendingOrigin {
    fn revocation(&self, probe: &Probe) -> Option<u64> {
        let root = probe.project_root()?;
        self.revoked
            .iter()
            .rfind(|(path, _)| path == root)
            .map(|(_, serial)| *serial)
    }
}

pub(super) enum Startup {
    Automatic,
    Selected,
    Project,
}

#[derive(Debug)]
pub(super) enum Reuse {
    Containing(Arc<ServerKey>),
    Origin(Arc<ServerKey>),
    /// 来源已停止或项目已停用，保留查找结果以供手动启动。
    Detached,
}

impl ServerKey {
    pub(super) fn same_command(&self, other: &Self) -> bool {
        self.program == other.program
            && self.args == other.args
            && self.user_options == other.user_options
            && self.env == other.env
    }

    pub(super) fn same_host(&self, other: &Self) -> bool {
        ToolPlace::of(&self.root).same(&ToolPlace::of(&other.root))
    }
}

impl Found {
    pub(super) fn selected(&self) -> Option<&ServerKey> {
        match &self.reuse {
            Some(Reuse::Containing(key) | Reuse::Origin(key)) => Some(key),
            Some(Reuse::Detached) => None,
            None => self.server.as_ref().ok(),
        }
    }

    /// 仅复用启动选项与运行主机均相同的来源。
    fn borrow_origin(&mut self, origin: &Arc<ServerKey>) {
        if let Ok(own) = &self.server
            && own.same_command(origin)
            && own.options == origin.options
            && own.same_host(origin)
        {
            self.reuse = Some(Reuse::Origin(Arc::clone(origin)));
        }
    }

    pub(super) fn borrowed(&self) -> bool {
        matches!(self.reuse, Some(Reuse::Origin(_) | Reuse::Detached))
    }
}

impl Probe {
    fn project_root(&self) -> Option<&Path> {
        self.servers
            .iter()
            .find_map(|found| found.server.as_ref().ok())
            .map(|own| own.root.as_path())
    }

    pub(super) fn borrows(&self) -> bool {
        self.servers.iter().any(Found::borrowed)
    }

    /// 停用整个项目后，各条命令均不得改用其他进程。
    fn detach_project(&mut self, serial: u64) {
        self.revoked = serial;
        for found in &mut self.servers {
            if found.server.is_ok() {
                found.reuse = Some(Reuse::Detached);
            }
        }
    }

    /// 借用来源时，项目权限只涉及文档所在项目的服务器。
    pub(super) fn project_servers(&self) -> impl Iterator<Item = &ServerKey> {
        let borrowed = self.borrows();
        self.servers.iter().filter_map(move |found| {
            if borrowed {
                found.server.as_ref().ok()
            } else {
                found.selected()
            }
        })
    }

    pub(super) fn automatic_servers(&self) -> impl Iterator<Item = &ServerKey> {
        self.servers
            .iter()
            .filter(|f| !f.borrowed())
            .filter_map(Found::selected)
    }

    /// 本项目和上级目录均无可用服务器时才借用导航来源。
    fn apply_origin(&mut self, hub: &Hub, owner: Owner, ignored: &[PathBuf], wake: u64) {
        let Some(origin) = hub.origin(wake, owner, &self.path) else {
            return;
        };
        for found in &mut self.servers {
            let Ok(own) = &found.server else { continue };
            if found.reuse.is_none()
                && !found.vue
                && !vue::hosts_plugin(own)
                && !ignored.contains(&own.root)
                && !hub.get(own).is_some_and(Server::live)
            {
                found.borrow_origin(&origin);
            }
        }
    }
}

impl Manager {
    pub(super) fn project_servers(&self, id: DocumentId) -> impl Iterator<Item = &ServerKey> {
        self.probes
            .get(&id)
            .into_iter()
            .flat_map(Probe::project_servers)
    }

    pub(super) fn automatic_servers(&self, id: DocumentId) -> impl Iterator<Item = &ServerKey> {
        self.probes
            .get(&id)
            .into_iter()
            .flat_map(Probe::automatic_servers)
    }

    fn record_origin(&mut self, id: DocumentId, path: &Path, wake: u64) {
        if let Some(pending) = self.pending_origins.get_mut(&id)
            && pending.path == path
        {
            pending.wake = wake;
            return;
        }
        self.pending_origins.insert(
            id,
            PendingOrigin {
                path: path.to_owned(),
                wake,
                revoked: Vec::new(),
            },
        );
    }

    pub(super) fn disable_project(&mut self, root: &Path) -> bool {
        if self.probes.is_empty() && self.pending_origins.is_empty() {
            return false;
        }
        self.revocation += 1;
        for pending in self.pending_origins.values_mut() {
            if pending.path.starts_with(root) {
                pending.revoked.push((root.to_owned(), self.revocation));
            }
        }
        let mut detached = false;
        for probe in self.probes.values_mut() {
            if probe.borrows() && probe.project_root() == Some(root) {
                probe.detach_project(self.revocation);
                detached = true;
            }
        }
        detached
    }
}

impl App {
    /// 仅在当前文档的查找结果尚未确定时记录来源。
    pub(in crate::app) fn record_lsp_origin(&mut self, id: DocumentId, wake: u64) {
        if !self.lsp_enabled() || self.installed_lsp_probe(id).is_some() {
            return;
        }
        let Some(doc) = self.editor.document(id) else {
            return;
        };
        let Some(path) = &doc.path else { return };
        if !doc.is_pending() && !doc.supports_lsp() {
            return;
        }
        if self
            .lsp_hub()
            .borrow()
            .origin(wake, self.lsp_owner(), path)
            .is_some()
        {
            self.lsp.record_origin(id, path, wake);
        }
    }

    pub(super) fn install_lsp_probe(&mut self, mut probe: Probe) -> Startup {
        let id = probe.id;
        let pending = self
            .lsp
            .pending_origins
            .remove(&id)
            .filter(|p| p.path == probe.path);
        let previous = self
            .lsp
            .probes
            .remove(&id)
            .filter(|p| p.navigated && self.current_lsp_probe(p));
        probe.navigated = pending.is_some() || previous.is_some();
        let own_project = pending.is_some() || previous.as_ref().is_some_and(Probe::borrows);
        let revoked = pending
            .as_ref()
            .and_then(|p| p.revocation(&probe))
            .or_else(|| previous.as_ref().map(|p| p.revoked))
            .unwrap_or(0);
        probe.revoked = revoked;
        let start = probe.start.is_some_and(|serial| serial >= revoked);
        // 手动启动借用文档的服务器时，待本项目的进程全部启动后再选择上级目录的服务器。
        if start && own_project {
            self.lsp.probes.insert(id, probe);
            return Startup::Project;
        }
        // 文档身份未变时保留已借用或已解除关联的条目。
        if let Some(previous) = previous {
            for (found, old) in probe.servers.iter_mut().zip(previous.servers) {
                if old.borrowed() {
                    *found = old;
                }
            }
        }
        if own_project && revoked != 0 {
            probe.detach_project(revoked);
        }
        self.lsp.probes.insert(id, probe);
        self.link_lsp_probes();
        if revoked == 0
            && let Some(pending) = pending
        {
            let hub = self.lsp_hub();
            let owner = self.lsp_owner();
            if let Some(probe) = self.lsp.probes.get_mut(&id) {
                probe.apply_origin(&hub.borrow(), owner, &self.state.lsp_ignored, pending.wake);
            }
        }
        if start {
            Startup::Selected
        } else {
            Startup::Automatic
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(root: &str) -> ServerKey {
        ServerKey {
            root: root.into(),
            program: "server".into(),
            args: Vec::new(),
            options: None,
            user_options: None,
            env: Vec::new(),
        }
    }

    fn probe() -> Probe {
        let root = if cfg!(windows) {
            r"C:\dependency"
        } else {
            "/dependency"
        };
        Probe {
            id: DocumentId(1),
            path: Path::new(root).join("lib.rs"),
            language: "rust",
            folder: None,
            configured: None,
            plugin: false,
            platform: None,
            start: None,
            revoked: 0,
            navigated: false,
            servers: vec![Found {
                server: Ok(server(root)),
                project: false,
                vue: false,
                reuse: None,
            }],
            missing: None,
        }
    }

    #[test]
    fn stopping_the_origin_leaves_the_borrowing_document_without_a_server() {
        let mut app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );
        let mut target = probe();
        let id = target.id;
        let own = target.servers[0].server.clone().unwrap();
        let origin = Arc::new(server("source"));
        let mut other = server("other");
        other.options = Some(r#"{"plugin":true}"#.into());
        target.servers[0].borrow_origin(&Arc::new(other));
        assert_eq!(target.keys().next(), Some(&own));
        target.servers[0].borrow_origin(&origin);
        app.lsp.probes.insert(id, target);
        assert_eq!(app.lsp.keys(id).next(), Some(origin.as_ref()));
        assert_eq!(app.lsp.project_servers(id).next(), Some(&own));

        app.unlink_lsp_probes(&origin);
        assert!(app.lsp.keys(id).next().is_none());
        assert!(app.lsp.automatic_servers(id).next().is_none());
    }

    #[test]
    fn stale_probe_cannot_bypass_project_disablement_during_lookup() {
        let target = probe();
        let id = target.id;
        let mut doc = Document::empty(id);
        doc.path = Some(target.path.clone());
        doc.set_language("lib.rs");
        let mut editor = winc_editor::Editor::default();
        editor.insert_document(doc);
        let mut app = App::for_test(editor, winc_config::Config::default());
        app.config.lsp_enabled = Some(true);
        app.lsp.record_origin(id, &target.path, 7);

        let mut stale = probe();
        stale.configured = Some(vec!["other".into()]);
        app.lsp_probed(stale);
        assert!(!app.lsp.probes.contains_key(&id));

        app.lsp.disable_project(target.path.parent().unwrap());
        app.lsp_probed(target);
        assert!(app.lsp.probes[&id].keys().next().is_none());

        app.lsp_probed(probe());
        assert!(app.lsp.probes[&id].keys().next().is_none());
    }
}
