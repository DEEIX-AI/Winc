//! 合并插件快捷键，并按编辑文档的语言选择对应的绑定。

use std::collections::{BTreeSet, HashMap};

use winc_config::plugin::{KeybindingTarget, Platform};
use winc_syntax::Language;

use super::snippets::SnippetBody;
use super::*;
use crate::keymap::{self, Action, Context, Mods, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum PluginKey {
    Action(Action),
    Command(usize),
    Snippet(usize),
    Dialog(usize),
    Chord,
}

type Binding = (Option<Stroke>, PluginKey);

#[derive(Debug, Default, PartialEq)]
struct Bindings {
    global: Vec<Binding>,
    languages: BTreeMap<&'static str, Vec<Binding>>,
}

impl Bindings {
    fn insert(
        &mut self,
        keys: (Stroke, Option<Stroke>),
        target: PluginKey,
        languages: Option<BTreeSet<&'static str>>,
    ) -> bool {
        let add = |bindings: &mut Vec<Binding>| {
            if bindings
                .iter()
                .any(|&(second, _)| keymap::clashes(keys, (keys.0, second)))
            {
                return false;
            }
            bindings.push((keys.1, target));
            true
        };
        let mut inserted = true;
        if let Some(languages) = languages {
            for language in languages {
                let bindings = self
                    .languages
                    .entry(language)
                    .or_insert_with(|| self.global.clone());
                inserted &= add(bindings);
            }
        } else {
            inserted = add(&mut self.global);
            for bindings in self.languages.values_mut() {
                inserted &= add(bindings);
            }
        }
        inserted
    }

    fn for_language(&self, language: Option<&str>) -> &[Binding] {
        language
            .and_then(|id| self.languages.get(id))
            .unwrap_or(&self.global)
    }
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Shortcuts {
    keys: HashMap<Stroke, Bindings>,
    bodies: Vec<SnippetBody>,
}

impl Shortcuts {
    pub(super) fn collect<'a>(
        plugins: impl Iterator<Item = (usize, &'a InstalledPlugin, &'a Plugin)>,
        config: &Config,
        active: &Contributions,
        lookup: impl Fn(&str) -> Option<&'static Language>,
        notes: &mut [Vec<String>],
    ) -> Self {
        let custom = config
            .shortcuts
            .values()
            .flatten()
            .filter_map(|spec| keymap::parse_spec(spec))
            .collect::<Vec<_>>();
        let mut out = Self::default();
        let mut other_hosts: HashMap<(u8, Stroke), Bindings> = HashMap::new();
        for (index, installed, plugin) in plugins {
            let problems = &mut notes[index];
            for (row, binding) in plugin.keybindings.iter().enumerate() {
                let local = binding.platforms.contains(Platform::LOCAL);
                let spec = binding.key.as_str();
                let invalid = |command: &str| {
                    t!(
                        "settings-plugin-invalid-binding",
                        key = spec,
                        command = command
                    )
                };
                let (target, label) = match &binding.target {
                    KeybindingTarget::Command(command) => {
                        let target = active
                            .command_ids
                            .get(command)
                            .and_then(|indices| indices.first().copied())
                            .map(PluginKey::Command)
                            .or_else(|| Action::from_id(command).map(PluginKey::Action));
                        (target, command.as_str())
                    }
                    KeybindingTarget::NamedSnippet(name) => {
                        let target = active
                            .snippets
                            .names
                            .get(name)
                            .map(|(_, body)| out.add_body(body));
                        (target, name.as_str())
                    }
                    KeybindingTarget::InlineSnippet(_) => {
                        let Some(body) = installed.assets.snippets.inline.get(&row) else {
                            continue;
                        };
                        (Some(out.add_body(body)), t!("completion-kind-snippet"))
                    }
                    KeybindingTarget::Dialog(id) => {
                        let target = active.dialog_ids.get(id).copied().map(PluginKey::Dialog);
                        (target, id.as_str())
                    }
                };
                let (Some(keys), Some(target)) = (keymap::parse_spec(spec), target) else {
                    if local {
                        problems.push(invalid(label));
                    }
                    continue;
                };
                if custom.iter().any(|&binding| keymap::clashes(keys, binding)) {
                    continue;
                }
                let languages = binding.languages.as_ref().map(|ids| {
                    ids.iter()
                        .filter_map(|id| {
                            if let Some(language) = lookup(id) {
                                Some(language.id)
                            } else {
                                if local {
                                    problems.push(t!(
                                        "settings-plugin-unknown-language",
                                        id = id.as_str()
                                    ));
                                }
                                None
                            }
                        })
                        .collect::<BTreeSet<_>>()
                });
                if languages.as_ref().is_some_and(BTreeSet::is_empty) {
                    continue;
                }
                let mut conflict = false;
                for platform in binding.platforms.iter() {
                    let bindings = if platform == Platform::LOCAL {
                        out.keys.entry(keys.0).or_default()
                    } else {
                        other_hosts.entry((platform as u8, keys.0)).or_default()
                    };
                    conflict |= !bindings.insert(keys, target, languages.clone());
                }
                if conflict {
                    problems.push(t!(
                        "settings-plugin-conflict",
                        field = "keybindings",
                        target = spec
                    ));
                }
            }
        }
        out
    }

    #[cfg(test)]
    pub(super) fn has_key(&self, stroke: Stroke, second: Option<Stroke>) -> bool {
        self.keys
            .get(&stroke)
            .is_some_and(|bindings| bindings.global.iter().any(|&(key, _)| key == second))
    }

    fn add_body(&mut self, body: &SnippetBody) -> PluginKey {
        let index = self.bodies.len();
        self.bodies.push(body.clone());
        PluginKey::Snippet(index)
    }
}

impl App {
    pub(in crate::app) fn plugin_key(
        &self,
        stroke: Stroke,
        pending: Option<Stroke>,
    ) -> Option<PluginKey> {
        let first = pending.unwrap_or(stroke);
        let keys = self.contributions()?.shortcuts.keys.get(&first)?;
        let context = self.key_context();
        if context == Context::Terminal
            && !first.mods.has(Mods::META)
            && (cfg!(target_os = "macos")
                || !first.mods.has(Mods::CTRL | Mods::SHIFT)
                || self.config.terminal_application_priority == Some(true)
                || !self.terminal_at_prompt())
        {
            return None;
        }
        let language = if keys.languages.is_empty() || self.focus != Focus::Editor {
            None
        } else {
            self.editor
                .active()
                .map(|doc| doc.highlighter.language().id)
        };
        for &(second, target) in keys.for_language(language) {
            let target = if let PluginKey::Command(index) = target {
                let context = self.plugin_command_context();
                let active = self.contributions()?;
                let id = &active.commands[index].id;
                let Some(&index) = active.command_ids[id]
                    .iter()
                    .find(|&&index| context.available(&active.commands[index]))
                else {
                    continue;
                };
                PluginKey::Command(index)
            } else {
                target
            };
            if let PluginKey::Action(action) = target
                && (!action.unbound_scope().covers(context) || !self.action_available(action))
            {
                continue;
            }
            if matches!(target, PluginKey::Snippet(_))
                && (self.focus != Focus::Editor || !self.can_insert_plugin_snippet())
            {
                continue;
            }
            if let PluginKey::Dialog(index) = target {
                let platform = self.plugin_command_context().platform();
                let available = self
                    .contributions()
                    .and_then(|active| active.dialogs.get(index))
                    .is_some_and(|dialog| matches_platform(dialog.platforms, platform));
                if !available {
                    continue;
                }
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

    pub(in crate::app) fn can_insert_plugin_snippet(&self) -> bool {
        !self.lsp_renaming()
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.readonly_reason().is_none() && doc.text().rope().is_some())
    }

    pub(in crate::app) fn run_plugin_key(&mut self, key: PluginKey) -> Option<bool> {
        match key {
            PluginKey::Action(action) => Some(self.run_action(self.keyboard_action(action))),
            PluginKey::Command(index) => Some(self.run_plugin_command(index)),
            PluginKey::Snippet(index) => Some(self.run_plugin_snippet(index)),
            PluginKey::Dialog(index) => Some(self.open_plugin_dialog(index, PluginTarget::Active)),
            PluginKey::Chord => None,
        }
    }

    pub(in crate::app) fn run_plugin_snippet(&mut self, index: usize) -> bool {
        let Some(body) = self
            .contributions()
            .and_then(|active| active.shortcuts.bodies.get(index))
            .cloned()
        else {
            return false;
        };
        self.dismiss_lsp_completion();
        self.insert_parsed_snippet(&body.0, None, Vec::new())
            .is_some()
    }
}
