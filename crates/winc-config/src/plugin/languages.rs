//! 清单中的语言元数据与文件类型。

use std::path::PathBuf;

use winc_syntax::{LanguageDefinition, definition::Def};

use super::{
    FileTypes, Json, file_types, language, relative_path, strings, text_field, valid_language_id,
};

mod editor;

pub use editor::EditorDefaults;

/// 插件定义的一种语言及其词法规则文件。
#[derive(Debug, Clone)]
pub struct PluginLanguage {
    /// 清单给出的编辑元数据。
    pub definition: LanguageDefinition,
    /// 词法规则文件路径。路径无效时保留语言并给出错误。
    pub grammar: Option<Result<PathBuf, String>>,
    /// 清单为该语言给出的编辑器默认值。
    pub editor: EditorDefaults,
    provided: Vec<String>,
}

impl PluginLanguage {
    /// 用语法定义补齐清单未指定的编辑元数据。
    pub fn with_metadata(&self, grammar: &Def) -> LanguageDefinition {
        let mut definition = self.definition.clone();
        let editing = &grammar.editing;
        let flag = |name| editing.flags.iter().any(|flag| flag == name);
        // 清单中显式给出的空列表和布尔值也优先于语法定义。
        macro_rules! fallback {
            ($field:ident, $name:literal, $value:expr) => {
                if !self.provided.iter().any(|field| field == $name) {
                    definition.$field = $value;
                }
            };
        }
        if !grammar.name.is_empty() {
            fallback!(name, "name", grammar.name.clone());
        }
        fallback!(extensions, "extensions", grammar.extensions.clone());
        fallback!(file_names, "fileNames", grammar.files.clone());
        fallback!(line_comments, "lineComments", grammar.line_comments.clone());
        fallback!(
            block_comments,
            "blockComments",
            grammar.block_comments.clone()
        );
        fallback!(nested_comments, "nestedComments", grammar.nested_comments);
        fallback!(indent_unit, "indentUnit", editing.indent_unit.clone());
        fallback!(
            indent_after,
            "indentAfter",
            editing
                .indent_after
                .iter()
                .flat_map(|text| text.chars())
                .collect()
        );
        fallback!(single_quotes, "singleQuotes", flag("single-quotes"));
        fallback!(backticks, "backticks", flag("backticks"));
        fallback!(triple_quotes, "tripleQuotes", flag("triple-quotes"));
        fallback!(surround, "surround", editing.surround.chars().collect());
        fallback!(
            name_chars,
            "nameChars",
            editing.name_chars.chars().collect()
        );
        definition
    }
}

pub(super) enum Entry {
    Files(FileTypes),
    Definition(Box<PluginLanguage>),
}

pub(super) fn parse(item: &Json) -> Option<Entry> {
    if item.get("id").is_none() {
        if item.get("grammar").is_some() {
            return None;
        }
        return Some(Entry::Files(file_types(item, language(item)?)?));
    }
    let id = text_field(item, "id")?;
    if !valid_language_id(&id)
        || winc_syntax::by_id(&id).is_some()
        || item.get("language").is_some()
    {
        return None;
    }
    let FileTypes {
        language: id,
        extensions,
        file_names,
        editor,
    } = file_types(item, id)?;
    let grammar = item.get("grammar").map(|value| {
        value
            .as_str()
            .and_then(relative_path)
            .map(PathBuf::from)
            .ok_or_else(|| winc_i18n::t!("config-plugin-invalid", field = "grammar"))
    });
    let name = if grammar.is_some() && item.get("name").is_none() {
        id.clone()
    } else {
        text_field(item, "name")?
    };
    let provided = if grammar.is_some() {
        item.as_object()?.keys().cloned().collect()
    } else {
        Vec::new()
    };
    let block_comments = if let Some(blocks) = item.get("blockComments") {
        blocks
            .as_array()?
            .iter()
            .map(|pair| {
                let [open, close] = pair.as_array()? else {
                    return None;
                };
                Some((
                    crate::run::text(open).filter(|s| !s.is_empty())?,
                    crate::run::text(close).filter(|s| !s.is_empty())?,
                ))
            })
            .collect::<Option<_>>()?
    } else {
        Vec::new()
    };
    let flag = |field| item.get(field).map_or(Some(false), Json::as_bool);
    let chars = |field| {
        strings(item, field)?
            .iter()
            .map(|text| {
                let mut chars = text.chars();
                let c = chars.next()?;
                chars.next().is_none().then_some(c)
            })
            .collect::<Option<Vec<_>>>()
    };
    let line_comments = strings(item, "lineComments")?;
    if line_comments
        .iter()
        .any(|text| text.is_empty() || text.contains(['\r', '\n']))
    {
        return None;
    }
    let definition = LanguageDefinition {
        id,
        name,
        extensions,
        file_names,
        line_comments,
        block_comments,
        nested_comments: flag("nestedComments")?,
        indent_unit: match item.get("indentUnit") {
            Some(unit) => Some(
                crate::run::text(unit)
                    .filter(|s| !s.is_empty() && s.chars().all(|c| matches!(c, ' ' | '\t')))?,
            ),
            None => None,
        },
        indent_after: chars("indentAfter")?,
        single_quotes: flag("singleQuotes")?,
        backticks: flag("backticks")?,
        triple_quotes: flag("tripleQuotes")?,
        surround: chars("surround")?,
        name_chars: chars("nameChars")?,
    };
    Some(Entry::Definition(Box::new(PluginLanguage {
        definition,
        grammar,
        editor,
        provided,
    })))
}
