//! 合并已启用插件提供的主题、文件类型、工具和快捷键。

use std::collections::HashMap;

use winc_config::plugin::{self, ContextVariable, Permission, Reference};
use winc_editor::format::Task;
use winc_syntax::FileAssociations;

use super::*;
use crate::keymap::{self, Action, Context, Mods, Stroke};
use crate::theme::ThemeEntry;

/// 当前项目中可使用的插件贡献，按原有查询方式索引。
#[derive(Debug, Default, PartialEq)]
pub(in crate::app) struct Contributions {
    themes: Vec<ThemeEntry>,
    files: FileAssociations,
    format: BTreeMap<&'static str, (String, Arc<str>)>,
    fix: BTreeMap<&'static str, (String, Arc<str>)>,
    pub(in crate::app) lsp: BTreeMap<&'static str, (Vec<String>, Arc<str>)>,
    shortcuts: HashMap<Stroke, Vec<(Option<Stroke>, PluginKey)>>,
    pub(super) commands: Vec<PluginCommand>,
    command_ids: BTreeMap<String, usize>,
}

/// 带有插件显示名称和完整标识的命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginCommand {
    /// 命令的完整标识。
    pub(crate) id: String,
    /// 插件的显示名称。
    pub(crate) source: Arc<str>,
    /// 命令声明。
    pub(crate) command: plugin::Command,
    pub(in crate::app) values: BTreeMap<String, String>,
    pub(in crate::app) approved_hosts: [bool; 2],
    pub(in crate::app) broad: bool,
    pub(in crate::app) needs_file: bool,
    pub(in crate::app) needs_root: bool,
}

fn conflict(field: &str, target: &str) -> String {
    t!("settings-plugin-conflict", field = field, target = target)
}

fn insert_tool<T>(map: &mut BTreeMap<&'static str, T>, id: &'static str, value: T) -> bool {
    if let std::collections::btree_map::Entry::Vacant(entry) = map.entry(id) {
        entry.insert(value);
        true
    } else {
        false
    }
}

fn uncovered(field: &str, command: &str) -> String {
    t!(
        "config-plugin-uncovered-command",
        field = field,
        command = command
    )
}

/// 当前执行主机是否以 Windows 规则查找程序。
pub(in crate::app) fn windows_programs(folder: Option<&Path>) -> bool {
    if let Some(path) = folder {
        if let Some(at) = winc_backend::locate(path) {
            return winc_backend::remote::host(&at.target).is_some_and(|host| host.is_windows());
        }
        if winc_editor::wsl::locate_here(path).is_some() {
            return false;
        }
    }
    cfg!(windows)
}

fn command_references(run: &winc_config::RunConfig) -> impl Iterator<Item = Reference<'_>> {
    std::iter::once(run.command.as_str())
        .chain(run.args.iter().map(String::as_str))
        .chain(run.cwd.as_deref())
        .chain(run.env.iter().map(|(_, value)| value.as_str()))
        .flat_map(plugin::references)
        .filter_map(|(_, reference)| reference)
}

impl InstalledPlugin {
    pub(super) fn read_contributions(&mut self) {
        let Ok(plugin) = &mut self.manifest else {
            return;
        };
        if !plugin.compatible {
            return;
        }
        for relative in &plugin.themes {
            match ThemeEntry::load_plugin(&self.folder, relative, &plugin.id) {
                Ok((theme, warnings)) => {
                    plugin.problems.extend(warnings);
                    self.themes.push(theme);
                }
                Err(error) => plugin.problems.push(error),
            }
        }
    }
}

impl Contributions {
    pub(super) fn collect(
        plugins: &Plugins,
        config: &Config,
        state: &State,
        root: Option<&Path>,
    ) -> (Self, Vec<Vec<String>>) {
        let mut out = Self::default();
        let Some(catalog) = &plugins.catalog else {
            return (out, Vec::new());
        };
        let mut notes = vec![Vec::new(); catalog.plugins.len()];
        let windows = windows_programs(root);
        let source_plugins = catalog
            .plugins
            .iter()
            .enumerate()
            .filter_map(|(index, installed)| {
                if plugins.on.get(index) != Some(&PluginStatus::On) {
                    return None;
                }
                let plugin = installed.manifest.as_ref().ok()?;
                let grants =
                    state.plugin_grants(&plugin.id, &plugin.version, &plugin.permissions)?;
                Some((index, installed, plugin, grants))
            });
        let mut languages = BTreeMap::new();
        let mut definitions = vec![Vec::new(); catalog.plugins.len()];
        for (index, _, plugin, _) in source_plugins.clone() {
            for definition in &plugin.definitions {
                if languages.contains_key(definition.id.as_str()) {
                    notes[index].push(conflict("languages", &definition.id));
                } else if let Some(language) = definition.intern() {
                    languages.insert(language.id, language);
                    out.files.register(language);
                    definitions[index].push(language);
                } else {
                    notes[index].push(t!(
                        "settings-plugin-language-limit",
                        id = definition.id.as_str()
                    ));
                }
            }
        }
        let lookup = |id: &str| winc_syntax::by_id(id).or_else(|| languages.get(id).copied());
        for (index, installed, plugin, grants) in source_plugins.clone() {
            let problems = &mut notes[index];
            let source = Arc::<str>::from(plugin.name.as_str());
            let saved = config.plugins_settings.get(&plugin.id);
            let values: BTreeMap<_, _> = plugin
                .settings
                .iter()
                .map(|setting| {
                    (
                        setting.key.clone(),
                        plugin::setting_text(setting.value(saved)),
                    )
                })
                .collect();
            for command in &plugin.commands {
                let approved_hosts = [false, true]
                    .map(|windows| plugin::permits(grants, &command.run.command, windows));
                if !approved_hosts[usize::from(windows)]
                    && (root.is_some() || !approved_hosts[usize::from(!windows)])
                {
                    problems.push(uncovered("commands", &command.run.command));
                    continue;
                }
                let id = format!("{}.{}", plugin.id, command.id);
                if out.command_ids.contains_key(&id) {
                    problems.push(conflict("commands", &id));
                } else {
                    out.command_ids.insert(id.clone(), out.commands.len());
                    out.commands.push(PluginCommand {
                        id,
                        source: Arc::clone(&source),
                        command: command.clone(),
                        approved_hosts,
                        broad: grants.contains(&Permission::Process),
                        values: values.clone(),
                        needs_file: command_references(&command.run).any(|reference| {
                            if let Reference::Context(variable) = reference {
                                variable != ContextVariable::ProjectRoot
                            } else {
                                false
                            }
                        }),
                        needs_root: command_references(&command.run).any(|reference| {
                            reference == Reference::Context(ContextVariable::ProjectRoot)
                        }),
                    });
                }
            }
            for theme in &installed.themes {
                if out.themes.iter().any(|entry| entry.id == theme.id) {
                    problems.push(conflict("themes", &theme.id));
                } else {
                    out.themes.push(theme.clone());
                }
            }
            let own_types = definitions[index].iter().flat_map(|language| {
                language
                    .extensions
                    .iter()
                    .map(|name| (*language, *name, false))
                    .chain(
                        language
                            .file_names
                            .iter()
                            .map(|name| (*language, *name, true)),
                    )
            });
            let added_types = plugin
                .languages
                .iter()
                .filter_map(|files| {
                    let language = lookup(&files.language);
                    if language.is_none() {
                        problems.push(t!(
                            "settings-plugin-unknown-language",
                            id = files.language.as_str()
                        ));
                    }
                    Some((language?, files))
                })
                .collect::<Vec<_>>();
            let added_types = added_types.into_iter().flat_map(|(language, types)| {
                types
                    .extensions
                    .iter()
                    .map(move |name| (language, name.as_str(), false))
                    .chain(
                        types
                            .file_names
                            .iter()
                            .map(move |name| (language, name.as_str(), true)),
                    )
            });
            for (language, name, exact) in own_types.chain(added_types) {
                if !out.files.insert(name, exact, language) {
                    problems.push(conflict("languages", name));
                }
            }
            for (field, tools) in [
                ("languageServers", &plugin.language_servers),
                ("formatters", &plugin.formatters),
                ("fixers", &plugin.fixers),
            ] {
                for tool in tools {
                    let Some(language) = lookup(&tool.language) else {
                        problems.push(t!(
                            "settings-plugin-unknown-language",
                            id = tool.language.as_str()
                        ));
                        continue;
                    };
                    if !plugin::permits_tool(grants, &tool.command, windows) {
                        problems.push(uncovered(field, &tool.command));
                        continue;
                    }
                    let Some(command) =
                        plugin::tool_command(&tool.command, |key| values.get(key).cloned())
                    else {
                        continue;
                    };
                    let source = Arc::clone(&source);
                    let inserted = match field {
                        "languageServers" => {
                            insert_tool(&mut out.lsp, language.id, (vec![command], source))
                        }
                        "formatters" => {
                            insert_tool(&mut out.format, language.id, (command, source))
                        }
                        _ => insert_tool(&mut out.fix, language.id, (command, source)),
                    };
                    if !inserted {
                        problems.push(conflict(field, language.id));
                    }
                }
            }
        }
        let custom = config
            .shortcuts
            .values()
            .flatten()
            .filter_map(|spec| keymap::parse_spec(spec))
            .collect::<Vec<_>>();
        for (index, _, plugin, _) in source_plugins {
            let problems = &mut notes[index];
            for (spec, command) in &plugin.keybindings {
                let target = out
                    .command_ids
                    .get(command)
                    .copied()
                    .map(PluginKey::Command)
                    .or_else(|| Action::from_id(command).map(PluginKey::Action));
                let (Some(keys), Some(target)) = (keymap::parse_spec(spec), target) else {
                    problems.push(t!(
                        "settings-plugin-invalid-binding",
                        key = spec.as_str(),
                        command = command.as_str()
                    ));
                    continue;
                };
                if custom.iter().any(|&binding| keymap::clashes(keys, binding)) {
                    continue;
                }
                let entry = out.shortcuts.entry(keys.0).or_default();
                if entry
                    .iter()
                    .any(|&(second, _)| keymap::clashes(keys, (keys.0, second)))
                {
                    problems.push(conflict("keybindings", spec));
                } else {
                    entry.push((keys.1, target));
                }
            }
        }
        (out, notes)
    }

    pub(in crate::app) fn tool(&self, task: Task, language: &str) -> Option<(&String, &str)> {
        let table = match task {
            Task::Format => &self.format,
            Task::Fix => &self.fix,
        };
        table
            .get(language)
            .map(|(command, source)| (command, source.as_ref()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum PluginKey {
    Action(Action),
    Command(usize),
    Chord,
}

impl App {
    pub(in crate::app) fn contributions(&self) -> Option<&Contributions> {
        self.plugins.as_ref().map(|plugins| &plugins.active)
    }

    pub(in crate::app) fn plugin_tool(
        &self,
        task: Task,
        language: &str,
    ) -> Option<(&String, &str)> {
        self.contributions()?.tool(task, language)
    }

    pub(in crate::app) fn lsp_commands_for(&self, id: &str) -> Option<&Vec<String>> {
        lsp_commands_for(&self.config, self.contributions(), id)
    }

    pub(in crate::app) fn plugin_commands(&self) -> &[PluginCommand] {
        self.contributions().map_or(&[], |active| &active.commands)
    }

    pub(in crate::app) fn plugin_run_available(&self, queued: &PluginCommand) -> bool {
        let Some(active) = self.contributions() else {
            return false;
        };
        active
            .command_ids
            .get(&queued.id)
            .and_then(|&index| active.commands.get(index))
            .is_some_and(|command| command.command.terminal && command == queued)
            && self.terminal_enabled()
    }

    /// 返回命令面板使用的插件命令。
    pub(crate) fn plugin_command(&self, index: usize) -> Option<&PluginCommand> {
        self.plugin_commands().get(index)
    }

    pub(in crate::app) fn plugin_key(
        &self,
        stroke: Stroke,
        pending: Option<Stroke>,
    ) -> Option<PluginKey> {
        let keys = self
            .contributions()?
            .shortcuts
            .get(&pending.unwrap_or(stroke))?;
        let context = self.key_context();
        let terminal = context == Context::Terminal;
        let first = pending.unwrap_or(stroke);
        if terminal
            && !first.mods.has(Mods::META)
            && (cfg!(target_os = "macos")
                || !first.mods.has(Mods::CTRL | Mods::SHIFT)
                || self.config.terminal_application_priority == Some(true)
                || !self.terminal_at_prompt())
        {
            return None;
        }
        for &(second, target) in keys {
            if let PluginKey::Command(index) = target
                && self
                    .plugin_command(index)
                    .is_none_or(|command| !self.plugin_command_context().available(command))
            {
                continue;
            }
            if let PluginKey::Action(action) = target
                && (!action.unbound_scope().covers(context) || !self.action_available(action))
            {
                continue;
            }
            match (pending, second) {
                (None, None) => return Some(target),
                (None, Some(_)) => return Some(PluginKey::Chord),
                (Some(_), Some(next)) if next == stroke => return Some(target),
                _ => {}
            }
        }
        None
    }

    pub(in crate::app) fn apply_plugin_themes(&mut self, base: Arc<Themes>) {
        let Some(plugins) = &mut self.plugins else {
            return self.replace_themes(base);
        };
        let additions = &plugins.active.themes;
        if additions.is_empty() {
            plugins.base_themes = None;
            return self.replace_themes(base);
        }
        plugins.base_themes = Some(Arc::clone(&base));
        let themes = Arc::new(base.with_plugins(additions));
        self.replace_themes(themes);
    }

    pub(super) fn plugin_contributions_changed(&mut self, old: Contributions) {
        let active = self.contributions();
        let file_types = active
            .map(|active| &active.files)
            .filter(|files| !files.is_empty())
            .cloned();
        let themes_changed = active
            .map(|current| current.themes.as_slice())
            .unwrap_or_default()
            != old.themes;
        let files_changed = self.editor.set_file_associations(file_types);
        if files_changed {
            self.relayout();
        }
        if themes_changed && self.plugins.is_some() {
            let base = self
                .plugins
                .as_mut()
                .and_then(|plugins| plugins.base_themes.take())
                .unwrap_or_else(|| Arc::clone(&self.themes));
            self.apply_plugin_themes(base);
        }
        let current = self.contributions().map(|current| &current.lsp);
        let affected: Vec<_> = old
            .lsp
            .keys()
            .chain(current.into_iter().flat_map(|map| map.keys()))
            .copied()
            .filter(|id| {
                !self.config.lsp_commands.contains_key(*id)
                    && old.lsp.get(id).map(|(command, _)| command)
                        != current
                            .and_then(|map| map.get(id))
                            .map(|(command, _)| command)
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if files_changed || !affected.is_empty() {
            self.plugin_lsp_changed(&affected);
        }
        if files_changed && self.lsp_enabled() {
            self.lsp_module_changed();
        }
        self.cancel_chord();
        if self.overlays.picker.open
            && (self.picker_lists_commands() || self.overlays.picker.languages)
        {
            self.picker_refresh();
        }
        self.discard_inactive_plugin_runs();
        if self.settings.open {
            self.refresh_format_rows(true);
            self.refresh_lsp_rows();
            self.settings.cache = None;
            self.settings.scroll_base = None;
        }
    }
}

pub(in crate::app) fn lsp_commands_for<'a>(
    config: &'a Config,
    contributions: Option<&'a Contributions>,
    id: &str,
) -> Option<&'a Vec<String>> {
    config
        .lsp_commands
        .get(id)
        .or_else(|| contributions?.lsp.get(id).map(|(commands, _)| commands))
}
