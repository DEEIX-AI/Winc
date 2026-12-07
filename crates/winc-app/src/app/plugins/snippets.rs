//! 随清单读取代码片段，并为当前窗口索引可用的名称和前缀。

use std::collections::BTreeSet;

use winc_config::plugin::{KeybindingTarget, parse_snippets};
use winc_editor::snippet::Snippet;
use winc_syntax::Language;

use super::*;

#[derive(Debug, Clone)]
pub(super) struct SnippetBody(pub(super) Arc<Snippet>);

impl PartialEq for SnippetBody {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// 插件提供的代码片段及其显示信息。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SnippetEntry {
    /// 片段名称。
    pub(crate) name: String,
    /// 片段说明。
    pub(crate) description: String,
    /// 插件显示名。
    pub(crate) plugin: Arc<str>,
    /// 全部前缀的显示文本。
    pub(crate) prefix_label: String,
    /// 前缀与说明在选择器中共享的显示文本。
    pub(crate) picker_detail: String,
    prefixes: Vec<String>,
    body: SnippetBody,
}

impl SnippetEntry {
    /// 返回已解析的片段正文。
    pub(in crate::app) fn body(&self) -> &Snippet {
        &self.body.0
    }
}

#[derive(Debug)]
struct CatalogEntry {
    snippet: Arc<SnippetEntry>,
    language: Arc<str>,
    scope: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct CatalogSnippets {
    entries: Vec<CatalogEntry>,
    pub(super) inline: BTreeMap<usize, SnippetBody>,
}

impl CatalogSnippets {
    pub(super) fn load(folder: &Path, plugin: &mut Plugin) -> Self {
        let mut out = Self::default();
        if !plugin.snippets.is_empty() {
            let root = winc_config::files::canonicalize(folder);
            let source = Arc::from(plugin.name.as_str());
            let mut files = BTreeMap::new();
            for spec in &plugin.snippets {
                let path = &spec.path;
                let entries = files.entry(path).or_insert_with(|| {
                    let read = |file| {
                        let root = root.as_ref().map_err(ToString::to_string)?;
                        read_plugin_source(root, file, |limit| {
                            t!("settings-plugin-snippet-size", limit = limit)
                        })
                    };
                    let text = match read(path) {
                        Ok(text) => text,
                        Err(error) => {
                            plugin.problems.push(problem(path, 1, &error));
                            return Vec::new();
                        }
                    };
                    load_file(path, &text, &source, &mut plugin.problems)
                });
                let language = Arc::from(spec.language.as_str());
                out.entries
                    .extend(entries.iter().map(|(snippet, scope)| CatalogEntry {
                        snippet: Arc::clone(snippet),
                        language: Arc::clone(&language),
                        scope: scope.clone(),
                    }));
            }
        }
        for (index, binding) in plugin.keybindings.iter().enumerate() {
            let KeybindingTarget::InlineSnippet(body) = &binding.target else {
                continue;
            };
            if let Some(body) = Snippet::parse_checked(body) {
                out.inline.insert(index, SnippetBody(Arc::new(body)));
            } else {
                plugin.problems.push(t!(
                    "settings-plugin-invalid-inline-snippet",
                    key = binding.key.as_str()
                ));
            }
        }
        out
    }
}

fn problem(file: &Path, line: usize, detail: &str) -> String {
    t!(
        "settings-plugin-snippet-problem",
        problem = format!("{}:{line}: {detail}", file.display())
    )
}

fn load_file(
    path: &Path,
    text: &str,
    plugin: &Arc<str>,
    problems: &mut Vec<String>,
) -> Vec<(Arc<SnippetEntry>, Vec<String>)> {
    let items = match parse_snippets(text) {
        Ok(items) => items,
        Err(line) => {
            problems.push(problem(path, line, t!("settings-plugin-snippet-json")));
            return Vec::new();
        }
    };
    items
        .into_iter()
        .filter_map(|item| {
            let item = match item {
                Ok(item) => item,
                Err(name) => {
                    let file = path.display().to_string();
                    problems.push(t!(
                        "settings-plugin-snippet-fields",
                        file = file,
                        name = name
                    ));
                    return None;
                }
            };
            let Some(body) = Snippet::parse_checked(&item.body) else {
                let file = path.display().to_string();
                let name = item.name;
                problems.push(t!("settings-plugin-snippet-body", file = file, name = name));
                return None;
            };
            let prefix_label = item.prefixes.join(", ");
            let summary: String = item
                .description
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let picker_detail = if summary.is_empty() || prefix_label.is_empty() {
                format!("{prefix_label}{summary}")
            } else {
                format!("{prefix_label} · {summary}")
            };
            let snippet = Arc::new(SnippetEntry {
                name: item.name,
                description: item.description,
                plugin: Arc::clone(plugin),
                prefix_label,
                picker_detail,
                prefixes: item.prefixes,
                body: SnippetBody(Arc::new(body)),
            });
            Some((snippet, item.scope))
        })
        .collect()
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct SnippetIndex {
    languages: BTreeMap<&'static str, Bucket>,
    pub(super) names: BTreeMap<String, (String, SnippetBody)>,
    /// 命名片段所属的插件标识和适用的语言，键与 `names` 相同，语言含 `*` 时适用于所有语言。
    pub(super) scopes: BTreeMap<String, (String, BTreeSet<&'static str>)>,
}

#[derive(Debug, Default, PartialEq)]
struct Bucket {
    entries: Vec<Arc<SnippetEntry>>,
    prefixes: Vec<(String, usize, usize)>,
}

impl Bucket {
    fn finish(&mut self) {
        let mut sorted: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .flat_map(|(entry, item)| {
                item.prefixes
                    .iter()
                    .enumerate()
                    .map(move |(prefix, text)| (text.to_lowercase(), entry, prefix))
            })
            .collect();
        sorted.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| self.entries[a.1].prefixes[a.2].cmp(&self.entries[b.1].prefixes[b.2]))
                .then_with(|| a.1.cmp(&b.1))
        });
        self.prefixes = sorted;
    }

    fn matches<'a>(
        &'a self,
        query: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a Arc<SnippetEntry>)> {
        let from = self
            .prefixes
            .partition_point(|(lower, _, _)| lower.as_str() < query);
        self.prefixes[from..]
            .iter()
            .take_while(move |(lower, _, _)| lower.starts_with(query))
            .map(|&(_, entry, prefix)| {
                let item = &self.entries[entry];
                (item.prefixes[prefix].as_str(), item)
            })
    }
}

impl SnippetIndex {
    pub(super) fn is_empty(&self) -> bool {
        self.languages.is_empty() && self.names.is_empty()
    }

    pub(super) fn add(
        &mut self,
        catalog: &CatalogSnippets,
        plugin: &str,
        source: &Arc<str>,
        lookup: impl Fn(&str) -> Option<&'static Language>,
        problems: &mut Vec<String>,
    ) {
        let mut seen = BTreeSet::new();
        let mut unknown = BTreeSet::new();
        for entry in &catalog.entries {
            let key_ptr = Arc::as_ptr(&entry.snippet);
            let snippet = if entry.snippet.plugin == *source {
                Arc::clone(&entry.snippet)
            } else {
                let mut localized = (*entry.snippet).clone();
                localized.plugin = Arc::clone(source);
                Arc::new(localized)
            };
            let language = if entry.language.as_ref() == "*" {
                "*"
            } else if let Some(language) = lookup(&entry.language) {
                language.id
            } else {
                if unknown.insert(entry.language.as_ref()) {
                    problems.push(t!(
                        "settings-plugin-unknown-language",
                        id = entry.language.as_ref()
                    ));
                }
                continue;
            };
            let mut added = Vec::new();
            let mut add = |language| {
                added.push(language);
                if seen.insert((language, key_ptr)) {
                    self.languages
                        .entry(language)
                        .or_default()
                        .entries
                        .push(Arc::clone(&snippet));
                }
            };
            if entry.scope.is_empty() {
                add(language);
            } else if language == "*" {
                for id in &entry.scope {
                    if let Some(language) = lookup(id) {
                        add(language.id);
                    }
                }
            } else if entry.scope.iter().any(|id| id == language) {
                add(language);
            }
            if added.is_empty() {
                continue;
            }
            let id = format!("snippet:{plugin}.{}", snippet.name);
            let scope = self
                .scopes
                .entry(id.clone())
                .or_insert_with(|| (plugin.to_owned(), BTreeSet::new()));
            match self.names.entry(id) {
                std::collections::btree_map::Entry::Vacant(name) => {
                    scope.1.extend(added);
                    name.insert((snippet.name.to_string(), snippet.body.clone()));
                }
                std::collections::btree_map::Entry::Occupied(name)
                    if name.get().1 != snippet.body =>
                {
                    problems.push(t!(
                        "settings-plugin-conflict",
                        field = "snippets",
                        target = name.key().as_str()
                    ));
                }
                _ => scope.1.extend(added),
            }
        }
    }

    pub(super) fn finish(&mut self) {
        let global: std::collections::BTreeSet<_> = self
            .languages
            .get("*")
            .into_iter()
            .flat_map(|bucket| bucket.entries.iter().map(Arc::as_ptr))
            .collect();
        self.languages.retain(|&id, bucket| {
            if id != "*" && !global.is_empty() {
                bucket
                    .entries
                    .retain(|entry| !global.contains(&Arc::as_ptr(entry)));
            }
            bucket.finish();
            !bucket.entries.is_empty()
        });
    }

    fn buckets(&self, language: &str) -> impl Iterator<Item = &Bucket> {
        self.languages
            .get(language)
            .into_iter()
            .chain(self.languages.get("*"))
    }
}

impl App {
    pub(in crate::app) fn snippet_completion_available(&self) -> bool {
        let Some(active) = self
            .contributions()
            .filter(|active| !active.snippets.languages.is_empty())
        else {
            return false;
        };
        self.editor.active().is_some_and(|doc| {
            doc.readonly_reason().is_none()
                && doc.text().rope().is_some()
                && active
                    .snippets
                    .buckets(doc.highlighter.language().id)
                    .any(|bucket| !bucket.prefixes.is_empty())
        })
    }

    pub(in crate::app) fn snippets_for_language(&self, language: &str) -> bool {
        self.contributions().is_some_and(|active| {
            active
                .snippets
                .buckets(language)
                .any(|bucket| !bucket.prefixes.is_empty())
        })
    }

    pub(in crate::app) fn snippet_completions<'a>(
        &'a self,
        language: &str,
        query: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a Arc<SnippetEntry>)> {
        self.contributions()
            .into_iter()
            .flat_map(move |active| active.snippets.buckets(language))
            .flat_map(move |bucket| bucket.matches(query))
    }

    /// 返回当前语言列表中的条目。
    pub(crate) fn snippet_picker_entry(&self, mut index: usize) -> Option<&Arc<SnippetEntry>> {
        let active = self.contributions()?;
        for bucket in active
            .snippets
            .buckets(self.editor.active()?.highlighter.language().id)
        {
            if index < bucket.entries.len() {
                return bucket.entries.get(index);
            }
            index -= bucket.entries.len();
        }
        None
    }

    pub(in crate::app) fn language_snippets(&self) -> impl Iterator<Item = &Arc<SnippetEntry>> {
        self.contributions()
            .zip(self.editor.active())
            .into_iter()
            .flat_map(|(active, doc)| active.snippets.buckets(doc.highlighter.language().id))
            .flat_map(|bucket| &bucket.entries)
    }
}
