//! Vim gf: filelist arguments are data, never shell commands.
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub(super) struct Target {
    pub path: PathBuf,
    pub base: Option<PathBuf>,
    pub directory: bool,
}

fn expand(word: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = word.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        let braces = chars.next_if_eq(&'{').is_some();
        let mut name = String::new();
        while let Some(ch) = chars.next_if(|c| c.is_ascii_alphanumeric() || *c == '_') {
            name.push(ch);
        }
        if name.is_empty() || (braces && chars.next()? != '}') {
            return None;
        }
        out.push_str(&std::env::var(name).ok()?);
    }
    Some(out)
}

pub(super) fn resolve(
    line: &[char],
    col: usize,
    source: Option<&Path>,
    inherited: Option<&Path>,
) -> Option<Target> {
    let col = col.min(line.len().checked_sub(1)?);
    let part = |c: char| c.is_alphanumeric() || "/\\._-~+${}".contains(c);
    if !part(line[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && part(line[start - 1]) {
        start -= 1;
    }
    let mut end = col + 1;
    while end < line.len() && part(line[end]) {
        end += 1;
    }
    let mut word: String = line[start..end].iter().collect();
    let before: String = line[..start].iter().collect();
    let mut flag = before
        .trim_end_matches([' ', '\t', '"', '\''])
        .split_whitespace()
        .last();
    if matches!(word.as_str(), "-f" | "-F") {
        flag = Some(if word == "-f" { "-f" } else { "-F" });
        word = line[end..]
            .iter()
            .copied()
            .skip_while(|c| c.is_whitespace() || matches!(c, '"' | '\''))
            .take_while(|c| part(*c))
            .collect();
    }
    let directory = word.starts_with("+incdir+");
    if directory {
        let offset = col.saturating_sub(start);
        let mut at = 8;
        word = word[8..]
            .split('+')
            .find(|s| {
                at += s.chars().count() + 1;
                offset < at
            })?
            .to_owned();
    }
    let filelist = inherited.is_some()
        || directory
        || matches!(flag, Some("-f" | "-F"))
        || source
            .and_then(Path::extension)
            .and_then(|s| s.to_str())
            .is_some_and(|s| {
                ["f", "fl", "flist", "filelist", "lst"]
                    .iter()
                    .any(|e| s.eq_ignore_ascii_case(e))
            });
    let word = expand(&word)?;
    if word.is_empty() {
        return None;
    }
    let mut path = PathBuf::from(&word);
    if let Some(rest) = word.strip_prefix("~/") {
        path = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?)
            .join(rest);
    }
    let mut base = None;
    if filelist {
        let parent = inherited.or_else(|| source.and_then(Path::parent))?;
        path = parent.join(path);
        if !directory {
            base = Some(
                if flag == Some("-F") {
                    path.parent()?
                } else {
                    parent
                }
                .to_owned(),
            );
        }
    }
    Some(Target {
        path,
        base,
        directory,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gf(src: &str, base: Option<&Path>, s: &str, col: usize) -> Target {
        resolve(
            &s.chars().collect::<Vec<_>>(),
            col,
            Some(Path::new(src)),
            base,
        )
        .unwrap()
    }
    #[test]
    fn nested_bases() {
        let a = gf("/p/sim/top.f", None, "-f lists/a.f", 1);
        let b = gf("/p/sim/lists/a.f", a.base.as_deref(), "-f lists/b.f", 5);
        assert_eq!(b.path, Path::new("/p/sim/lists/b.f"));
        let c = gf("/p/sim/lists/b.f", b.base.as_deref(), "-F sub/c.f", 5);
        let d = gf("/p/sim/sub/c.f", c.base.as_deref(), "-f deep/d.f", 7);
        assert_eq!(
            gf("/p/sim/sub/deep/d.f", d.base.as_deref(), "rtl/x.sv", 4).path,
            Path::new("/p/sim/sub/rtl/x.sv")
        );
        assert_eq!(
            gf("/p/sim/lists/a.f", None, "rtl/x.sv", 4).path,
            Path::new("/p/sim/lists/rtl/x.sv")
        );
    }
    #[test]
    fn tokens() {
        let g = |s: &str, i| gf("/p/top.f", None, s, i);
        assert_eq!(g("+incdir+foo+bar", 13).path, Path::new("/p/bar"));
        assert_eq!(g("/abs/x.sv", 2).path, Path::new("/abs/x.sv"));
        assert_eq!(g("${HOME}/x.sv", 3).path, g("$HOME/x.sv", 1).path);
        assert!(expand("${WINC_GF_MISSING_98084}/bad").is_none());
        assert_eq!(gf("/p/src.rs", None, "foo.txt", 0).base, None);
    }
}
