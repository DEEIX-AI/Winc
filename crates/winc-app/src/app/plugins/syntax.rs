//! 随插件目录读取词法定义，并按窗口应用启用的语言和片段。

use winc_syntax::runtime::{GrammarSources, MAX_DEFINITION_BYTES, ParsedFragments, ParsedLanguage};
use winc_syntax::{FileAssociations, Language, LanguageRegistry, LanguageStatus};

use super::*;
use crate::winc::WindowProxy;

#[derive(Debug, Default)]
pub(super) struct CatalogSyntax {
    languages: BTreeMap<usize, ParsedLanguage>,
    fragments: Vec<ParsedFragments>,
}

impl CatalogSyntax {
    pub(super) fn load(folder: &Path, plugin: &mut Plugin) -> Self {
        let mut out = Self::default();
        if plugin.grammar_fragments.is_empty()
            && plugin.definitions.iter().all(|spec| spec.grammar.is_none())
        {
            return out;
        }
        let root = winc_config::files::canonicalize(folder);
        let load = |file: &Path| {
            let root = root.as_ref().map_err(|error| file_error(file, error))?;
            read_source(root, file)
        };
        for (index, spec) in plugin.definitions.iter().enumerate() {
            let Some(file) = &spec.grammar else { continue };
            let grammar = file.as_ref().map_err(Clone::clone).and_then(|file| {
                let grammar = ParsedLanguage::parse(file, &load(file)?)?;
                let expected = spec.definition.id.as_str();
                let found = grammar.definition().id.as_str();
                if found != expected {
                    return Err(file_error(
                        file,
                        t!(
                            "settings-plugin-grammar-id",
                            expected = expected,
                            found = found
                        ),
                    ));
                }
                Ok(grammar)
            });
            match grammar {
                Ok(grammar) => {
                    out.languages.insert(index, grammar);
                }
                Err(error) => plugin.problems.push(problem(&error)),
            }
        }
        for file in &plugin.grammar_fragments {
            match load(file).and_then(|text| ParsedFragments::parse(file, &text)) {
                Ok(fragments) => out.fragments.push(fragments),
                Err(error) => plugin.problems.push(problem(&error)),
            }
        }
        out
    }
}

fn read_source(root: &Path, file: &Path) -> Result<String, String> {
    let path = winc_config::files::canonicalize(root.join(file))
        .map_err(|error| file_error(file, error))?;
    if !path.starts_with(root) || !fs::is_file(&path) {
        return Err(file_error(file, t!("settings-plugin-invalid-package")));
    }
    let (data, _) = fs::read_range(&path, 0, (MAX_DEFINITION_BYTES + 1) as u32)
        .map_err(|error| file_error(file, error))?;
    if data.len() > MAX_DEFINITION_BYTES {
        return Err(file_error(
            file,
            t!("settings-plugin-grammar-size", limit = MAX_DEFINITION_BYTES),
        ));
    }
    String::from_utf8(data).map_err(|error| file_error(file, error))
}

fn file_error(file: &Path, error: impl std::fmt::Display) -> String {
    format!("{}:1: {error}", file.display())
}

fn problem(error: &str) -> String {
    t!("settings-plugin-grammar-problem", problem = error)
}

#[derive(Default)]
pub(super) struct SyntaxPlan {
    sources: GrammarSources,
    owners: BTreeMap<&'static str, usize>,
}

pub(super) struct WindowLanguages {
    pub(super) lookup: BTreeMap<&'static str, &'static Language>,
    pub(super) definitions: Vec<Vec<&'static Language>>,
    pub(super) syntax: SyntaxPlan,
}

pub(super) fn collect_languages<'a>(
    plugins: impl Iterator<Item = (usize, &'a InstalledPlugin, &'a Plugin)>,
    files: &mut FileAssociations,
    notes: &mut [Vec<String>],
) -> WindowLanguages {
    let mut sources = GrammarSources::default();
    let mut seen = std::collections::BTreeSet::new();
    let mut chosen = Vec::new();
    for (index, installed, plugin) in plugins {
        for fragments in &installed.syntax.fragments {
            if let Err(error) = sources.insert_fragments(fragments) {
                notes[index].push(problem(&error));
            }
        }
        for (offset, spec) in plugin.definitions.iter().enumerate() {
            let id = spec.definition.id.as_str();
            if !seen.insert(id) {
                notes[index].push(t!(
                    "settings-plugin-conflict",
                    field = "languages",
                    target = id
                ));
                continue;
            }
            let grammar = installed.syntax.languages.get(&offset);
            if let Some(grammar) = grammar
                && let Err(error) = sources.insert_language(grammar)
            {
                notes[index].push(problem(&error));
            }
            chosen.push((index, spec, grammar));
        }
    }
    let mut lookup = BTreeMap::new();
    let mut definitions = vec![Vec::new(); notes.len()];
    let mut owners = BTreeMap::new();
    let mut rejected = Vec::new();
    let mut lost_parent = false;
    for (index, spec, grammar) in chosen {
        let id = spec.definition.id.as_str();
        let resolved = match sources.definition(id) {
            Ok(definition) => definition,
            Err(error) => {
                notes[index].push(problem(&error));
                rejected.push(id);
                None
            }
        };
        let metadata = resolved
            .as_deref()
            .or_else(|| grammar.map(ParsedLanguage::definition));
        let language = if let Some(metadata) = metadata {
            spec.with_metadata(metadata).intern()
        } else {
            spec.definition.intern()
        };
        if let Some(language) = language {
            files.register(language);
            lookup.insert(language.id, language);
            definitions[index].push(language);
            if resolved.is_some() {
                owners.insert(language.id, index);
            }
        } else {
            notes[index].push(t!("settings-plugin-language-limit", id = id));
            rejected.push(id);
            lost_parent |= resolved.is_some();
        }
    }
    for id in rejected {
        sources.remove(id);
    }
    if lost_parent {
        owners.retain(|id, index| {
            if let Err(error) = sources.definition(id) {
                notes[*index].push(problem(&error));
                sources.remove(id);
                false
            } else {
                true
            }
        });
    }
    WindowLanguages {
        lookup,
        definitions,
        syntax: SyntaxPlan { sources, owners },
    }
}

#[derive(Debug)]
pub(super) struct WindowSyntax {
    registry: LanguageRegistry,
    sources: GrammarSources,
    owners: BTreeMap<&'static str, usize>,
}

impl WindowSyntax {
    pub(super) fn apply(
        slot: &mut Option<Self>,
        plan: SyntaxPlan,
        files: &mut FileAssociations,
        proxy: Option<&WindowProxy>,
    ) {
        if plan.sources.is_empty() {
            if let Some(old) = slot.take() {
                old.clear();
            }
            return;
        }
        let state = slot.get_or_insert_with(|| {
            let registry = LanguageRegistry::new();
            if let Some(proxy) = proxy.cloned() {
                registry.set_waker(move || {
                    let _ = proxy.send_event(UserEvent::PluginSyntaxChanged);
                });
            }
            Self {
                registry,
                sources: GrammarSources::default(),
                owners: BTreeMap::new(),
            }
        });
        if state.sources != plan.sources {
            state.registry.replace_sources(&plan.sources);
            state.sources = plan.sources;
        }
        state.owners = plan.owners;
        files.set_runtime(state.registry.clone(), state.owners.keys().copied());
    }

    pub(super) fn clear(self) {
        self.registry.replace_sources(&GrammarSources::default());
    }

    pub(super) fn problems(&self, index: usize) -> impl Iterator<Item = String> + '_ {
        self.owners.iter().filter_map(move |(id, owner)| {
            if *owner == index
                && let LanguageStatus::Error(error) = self.registry.status(id)
            {
                Some(problem(&error))
            } else {
                None
            }
        })
    }
}

impl App {
    pub(in crate::app) fn plugin_registry(&self) -> Option<&LanguageRegistry> {
        Some(&self.plugins.as_ref()?.syntax.as_ref()?.registry)
    }

    pub(in crate::app) fn plugin_syntax_changed(&mut self) {
        if self.plugin_registry().is_none() {
            return;
        }
        if self.settings.open {
            self.refresh_plugin_details();
            self.settings.cache = None;
            self.settings.scroll_base = None;
        }
        self.request_redraw();
    }
}
