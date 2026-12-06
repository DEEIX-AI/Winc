//! Preserve inline formulas when the block parser splits a table into cells.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::options;

/// Single-line formulas containing a pipe. Use the inline parser's dollar and code-span rules.
pub(super) fn formulas(line: &str) -> Vec<Range<usize>> {
    let Some((_, after_open)) = line.split_once('$') else {
        return Vec::new();
    };
    if !after_open
        .rsplit_once('$')
        .is_some_and(|(inner, _)| inner.contains('|'))
    {
        return Vec::new();
    }
    Parser::new_ext(line, options() - Options::ENABLE_TABLES)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            (matches!(event, Event::InlineMath(_)) && line[range.clone()].contains('|'))
                .then_some(range)
        })
        .collect()
}

/// Mask candidate pipes without moving source offsets. Keep a replacement only if the full
/// parser confirms that the entire formula occurs inside a table, not e.g. a fenced example.
pub(super) fn mask(text: &str) -> (Option<String>, Vec<Range<usize>>) {
    if !text.contains('$') || !text.contains('|') {
        return (None, Vec::new());
    }
    let mut masked = None;
    let mut candidates = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        for span in formulas(line) {
            let range = start + span.start..start + span.end;
            let out = masked.get_or_insert_with(|| text.to_owned());
            for (i, _) in text[range.clone()].match_indices('|') {
                let at = range.start + i;
                out.replace_range(at..at + 1, ":");
            }
            candidates.push(range);
        }
        start += line.len();
    }
    let Some(mut masked) = masked else {
        return (None, Vec::new());
    };
    let mut table = false;
    let mut confirmed = Vec::new();
    for (event, range) in Parser::new_ext(&masked, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Table(_)) => table = true,
            Event::End(TagEnd::Table) => table = false,
            Event::InlineMath(_)
                if table
                    && candidates
                        .binary_search_by_key(&range.start, |r| r.start)
                        .is_ok_and(|i| candidates[i] == range) =>
            {
                confirmed.push(range)
            }
            _ => {}
        }
    }
    if confirmed.is_empty() {
        return (None, confirmed);
    }
    for r in candidates {
        if confirmed
            .binary_search_by_key(&r.start, |r| r.start)
            .is_err()
        {
            masked.replace_range(r.clone(), &text[r]);
        }
    }
    (Some(masked), confirmed)
}
