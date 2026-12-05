//! 安装与移除本机插件。安装目录只在完整复制并校验后替换。

use std::sync::atomic::{AtomicU64, Ordering};

use winc_config::{files::canonicalize, plugin::relative_path};
use winc_preview::zip::Archive;

use super::*;

pub(super) const TEMP_PREFIX: &str = "~winc-plugin-";

/// 已校验的安装来源和需要替换的版本。
#[derive(Debug, Clone)]
pub struct InstallPlugin {
    source: PathBuf,
    archive: bool,
    root: PathBuf,
    id: String,
    name: String,
    version: String,
    old: Option<(PathBuf, Option<String>)>,
}

/// 插件目录操作的结果。
#[derive(Debug)]
pub enum PluginOperation {
    /// 安装成功。
    Installed,
    /// 已移除插件，参数是清单中的标识。
    Removed(Option<String>),
    /// 插件目录已打开。
    Opened,
}

fn invalid() -> String {
    t!("settings-plugin-invalid-package").to_owned()
}

fn io_problem(error: io::Error) -> String {
    error.to_string()
}

fn inspect(source: &Path, archive: bool) -> Result<Plugin, String> {
    if !archive {
        return read_manifest(source);
    }
    let bytes = fs::read(source).map_err(io_problem)?;
    let zip = Archive::open(&bytes).map_err(|_| invalid())?;
    let manifest = zip
        .read_exact(manifest_name(&zip).ok_or_else(invalid)?)
        .ok_or_else(invalid)?
        .map_err(|_| invalid())?;
    let manifest = std::str::from_utf8(&manifest).map_err(|_| invalid())?;
    Plugin::parse(manifest, winc_version::VERSION)
}

fn installed(root: &Path, id: &str) -> Result<Option<(PathBuf, Option<String>)>, String> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if fs::is_absent(&error) => return Ok(None),
        Err(error) => return Err(io_problem(error)),
    };
    let mut matches = Vec::new();
    for entry in entries {
        let entry = entry.map_err(io_problem)?;
        if entry.kind.is_dir() && !entry.name.to_string_lossy().starts_with(TEMP_PREFIX) {
            let path = entry.path();
            let plugin = read_manifest(&path).ok();
            if plugin.as_ref().is_some_and(|plugin| plugin.id == id) || entry.name == id {
                matches.push((path, plugin.map(|plugin| plugin.version)));
            }
        }
    }
    if matches.len() > 1 {
        return Err(t!("settings-plugin-duplicate", id = id));
    }
    Ok(matches.pop())
}

fn prepare(source: PathBuf, root: PathBuf, archive: bool) -> Result<InstallPlugin, String> {
    let source = canonicalize(source).map_err(io_problem)?;
    let plugin = inspect(&source, archive)?;
    let old = installed(&root, &plugin.id)?;
    if old.as_ref().is_some_and(|(path, _)| *path == source)
        || source == root
        || root.starts_with(&source)
    {
        return Err(invalid());
    }
    Ok(InstallPlugin {
        source,
        archive,
        root,
        old,
        id: plugin.id,
        name: plugin.name,
        version: plugin.version,
    })
}

fn copy_folder(from: &Path, into: &Path) -> Result<(), String> {
    let mut dirs = vec![(from.to_path_buf(), into.to_path_buf())];
    while let Some((from, into)) = dirs.pop() {
        for entry in fs::read_dir(&from).map_err(io_problem)? {
            let entry = entry.map_err(io_problem)?;
            let Some(name) = entry
                .name
                .to_str()
                .filter(|name| relative_path(name).is_some() && !name.contains('/'))
            else {
                return Err(invalid());
            };
            let source = entry.path();
            let dest = into.join(name);
            if entry.kind.is_dir() {
                fs::create_dir(&dest).map_err(io_problem)?;
                dirs.push((source, dest));
            } else if entry.kind.is_file() {
                fs::copy(source, dest).map_err(io_problem)?;
            } else {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

fn manifest_name<'a>(zip: &'a Archive<'_>) -> Option<&'a str> {
    zip.names().find(|name| *name == "plugin.json").or_else(|| {
        let mut nested = zip.names().filter(|name| {
            name.split_once('/').is_some_and(|(folder, file)| {
                relative_path(folder).is_some() && file == "plugin.json"
            })
        });
        let name = nested.next()?;
        nested.next().is_none().then_some(name)
    })
}

fn unpack(source: &Path, into: &Path) -> Result<(), String> {
    let bytes = fs::read(source).map_err(io_problem)?;
    let zip = Archive::open(&bytes).map_err(|_| invalid())?;
    let manifest = manifest_name(&zip).ok_or_else(invalid)?;
    let prefix = manifest.strip_suffix("plugin.json").ok_or_else(invalid)?;
    let mut seen = std::collections::BTreeSet::new();
    for (index, name) in zip.names().enumerate() {
        if !prefix.is_empty() && name == prefix {
            continue;
        }
        let name = name.strip_prefix(prefix).ok_or_else(invalid)?;
        let file = !name.ends_with('/');
        let name = name.strip_suffix('/').unwrap_or(name);
        let path = relative_path(name).ok_or_else(invalid)?;
        if !seen.insert(name.to_lowercase()) {
            return Err(invalid());
        }
        let dest = into.join(path);
        if file {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(io_problem)?;
            }
            let bytes = zip
                .read_at(index)
                .ok_or_else(invalid)?
                .map_err(|_| invalid())?;
            fs::create_new(dest, &bytes).map_err(io_problem)?;
        } else {
            fs::create_dir_all(dest).map_err(io_problem)?;
        }
    }
    Ok(())
}

#[allow(clippy::disallowed_methods, reason = "只锁定本机插件目录")]
fn lock_plugins(root: &Path) -> Result<std::fs::File, String> {
    fs::create_dir_all(root).map_err(io_problem)?;
    if !fs::symlink_metadata(root).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(invalid());
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".winc-plugin-lock"))
        .map_err(io_problem)?;
    file.lock().map_err(io_problem)?;
    Ok(file)
}

fn install(prepared: InstallPlugin) -> Result<PluginOperation, String> {
    let InstallPlugin {
        source,
        archive,
        root,
        id,
        version,
        old,
        ..
    } = prepared;
    let _lock = lock_plugins(&root)?;
    if installed(&root, &id)? != old {
        return Err(t!("settings-plugin-install-changed").to_owned());
    }
    let dest = old
        .as_ref()
        .map_or_else(|| root.join(&id), |(path, _)| path.clone());
    if fs::symlink_metadata(&dest).is_ok_and(|metadata| !metadata.is_dir()) {
        return Err(invalid());
    }

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stage = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = root.join(format!("{TEMP_PREFIX}{}-{n}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => break path,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io_problem(error)),
        }
    };
    let data = stage.join("data");
    let backup = stage.join("previous");
    let mut retain_backup = false;
    let result = (|| {
        fs::create_dir(&data).map_err(io_problem)?;
        if archive {
            unpack(&source, &data)?
        } else {
            copy_folder(&source, &data)?
        }
        let plugin = read_manifest(&data)?;
        if plugin.id != id || plugin.version != version {
            return Err(t!("settings-plugin-install-changed").to_owned());
        }
        if old.is_some() {
            fs::rename(&dest, &backup).map_err(io_problem)?;
        }
        if let Err(error) = fs::rename(&data, &dest) {
            if old.is_some()
                && let Err(restore) = fs::rename(&backup, &dest)
            {
                retain_backup = true;
                return Err(t!(
                    "settings-plugin-restore-failed",
                    path = backup.display().to_string(),
                    error = restore.to_string()
                ));
            }
            return Err(io_problem(error));
        }
        Ok(PluginOperation::Installed)
    })();
    if !retain_backup && let Err(error) = fs::remove_all(&stage) {
        eprintln!("winc: {error}");
    }
    result
}

impl App {
    /// 返回已登记的开发插件目录。
    pub(crate) fn development_plugins(&self) -> &[PathBuf] {
        &self.config.plugins_dev
    }

    pub(in crate::app) fn register_plugin_folder(&mut self, path: PathBuf) {
        if !self.plugins_enabled()
            || !path.is_absolute()
            || winc_backend::is_remote(&path)
            || self.config.plugins_dev.contains(&path)
        {
            return;
        }
        self.config.plugins_dev.push(path);
        self.save_config();
    }

    pub(in crate::app) fn prepare_plugin(&mut self, source: PathBuf, archive: bool) {
        if self.plugins_enabled()
            && let Some(root) = winc_config::plugins_dir()
            && let Some(proxy) = self.link.proxy.clone()
        {
            winc_editor::background::spawn_blocking(move || {
                let result = prepare(source, root, archive);
                let _ = proxy.send_event(UserEvent::PluginPrepared(Box::new(result)));
            });
        }
    }

    pub(in crate::app) fn plugin_prepared(&mut self, result: Result<InstallPlugin, String>) {
        if !self.plugins_enabled() {
            return;
        }
        match result {
            Ok(plugin) if plugin.old.is_some() => {
                let old = plugin
                    .old
                    .as_ref()
                    .and_then(|(_, version)| version.as_deref())
                    .unwrap_or_else(|| t!("settings-plugin-error"));
                let message = t!("settings-plugin-replace", name = plugin.name.as_str());
                let detail = t!(
                    "settings-plugin-replace-detail",
                    old = old,
                    new = plugin.version.as_str()
                );
                self.show_confirm(&message, &detail, t!("cmd-replace"), move |ok| {
                    ok.then(|| UserEvent::PluginReplace(Box::new(plugin.clone())))
                });
            }
            Ok(plugin) => self.install_plugin(plugin),
            Err(error) => self.plugin_operation(Err(error)),
        }
    }

    pub(in crate::app) fn install_plugin(&mut self, prepared: InstallPlugin) {
        self.run_plugin_operation(move || install(prepared));
    }

    pub(in crate::app) fn ask_remove_plugin(&mut self, path: &Path) {
        let Some(plugin) = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.catalog.as_ref())
            .and_then(|catalog| catalog.plugins.iter().find(|plugin| plugin.folder == path))
        else {
            return;
        };
        let message = t!("settings-plugin-remove-confirm", name = plugin.name());
        let path_label = path.display().to_string();
        let detail = if plugin.development {
            t!(
                "settings-plugin-remove-development-detail",
                path = path_label
            )
        } else {
            t!("settings-plugin-remove-detail", path = path_label)
        };
        let path = path.to_path_buf();
        self.show_confirm(&message, &detail, t!("settings-plugin-remove"), move |ok| {
            ok.then(|| UserEvent::PluginRemove(path.clone()))
        });
    }

    pub(in crate::app) fn remove_plugin(&mut self, path: PathBuf) {
        let Some(catalog) = self
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.catalog.as_ref())
        else {
            return;
        };
        let Some(plugin) = catalog.plugins.iter().find(|plugin| plugin.folder == path) else {
            return;
        };
        let id = plugin
            .manifest
            .as_ref()
            .ok()
            .map(|plugin| plugin.id.clone());
        if plugin.development {
            self.config.plugins_dev.retain(|folder| *folder != path);
            self.plugin_operation(Ok(PluginOperation::Removed(id)));
            self.save_config();
            return;
        }
        let root = catalog.folder.clone();
        self.run_plugin_operation(move || {
            let _lock = lock_plugins(&root)?;
            if path.parent() != Some(root.as_path())
                || !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_dir())
            {
                return Err(invalid());
            }
            let current = read_manifest(&path).ok().map(|plugin| plugin.id);
            if current != id {
                return Err(t!("settings-plugin-install-changed").to_owned());
            }
            fs::remove_all(path).map_err(io_problem)?;
            Ok(PluginOperation::Removed(id))
        });
    }

    pub(in crate::app) fn open_plugin_folder(&mut self, path: PathBuf) {
        self.run_plugin_operation(move || {
            crate::system::open_with_default_app(&path).map_err(io_problem)?;
            Ok(PluginOperation::Opened)
        });
    }

    pub(in crate::app) fn open_plugins_folder(&mut self) {
        if let Some(root) = winc_config::plugins_dir() {
            self.run_plugin_operation(move || {
                fs::create_dir_all(&root).map_err(io_problem)?;
                crate::system::open_with_default_app(&root).map_err(io_problem)?;
                Ok(PluginOperation::Opened)
            });
        }
    }

    fn run_plugin_operation(
        &mut self,
        work: impl FnOnce() -> Result<PluginOperation, String> + Send + 'static,
    ) {
        if self.plugins_enabled()
            && let Some(proxy) = self.link.proxy.clone()
        {
            winc_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(UserEvent::PluginOperation(Box::new(work())));
            });
        }
    }

    pub(in crate::app) fn plugin_operation(&mut self, result: Result<PluginOperation, String>) {
        match result {
            Ok(PluginOperation::Removed(Some(id))) => {
                let approved = id.clone();
                self.update_state(move |state| state.forget_plugin_approval(&approved));
                self.config.plugins_active.remove(&id);
                self.refresh_plugins();
                self.save_config();
            }
            Ok(_) => {}
            Err(error) => self.notify(NoticeKind::Error, error),
        }
        if let Some(proxy) = &self.link.proxy {
            let _ = proxy.send_event(UserEvent::RefreshPlugins);
        }
    }
}
