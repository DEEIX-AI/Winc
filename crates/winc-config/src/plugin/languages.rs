//! 清单中的语言元数据与文件类型。

use winc_syntax::LanguageDefinition;

use super::{FileTypes, Json, file_types, language, strings, text_field, valid_id};

pub(super) enum Entry {
    Files(FileTypes),
    Definition(LanguageDefinition),
}

pub(super) fn parse(item: &Json) -> Option<Entry> {
    if item.get("id").is_none() {
        return Some(Entry::Files(file_types(item, language(item)?)?));
    }
    let id = text_field(item, "id")?;
    if !valid_id(&id) || winc_syntax::by_id(&id).is_some() || item.get("language").is_some() {
        return None;
    }
    let FileTypes {
        language: id,
        extensions,
        file_names,
    } = file_types(item, id)?;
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
    Some(Entry::Definition(LanguageDefinition {
        id,
        name: text_field(item, "name")?,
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
    }))
}
