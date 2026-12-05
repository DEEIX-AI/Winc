//! 编辑后续扫时比较已缓存的范围和重新分析所得的范围。

use ropey::Rope;

use crate::{Highlighter, Token, TokenKind, detect, highlight_block};

fn read(highlighter: &mut Highlighter, text: &Rope, line: usize) -> Vec<Token> {
    let mut tokens = Vec::new();
    highlighter.tokens(text, line, 0, &mut tokens);
    tokens
}

fn rust_lines() -> (Rope, Highlighter) {
    let text = Rope::from_str(&"let text = \"hello\";\n".repeat(400));
    let mut highlighter = Highlighter::new(detect("test.rs"));
    read(&mut highlighter, &text, 399);
    (text, highlighter)
}

#[test]
fn a_repair_restarts_inside_the_verified_prefix() {
    let (mut text, mut highlighter) = rust_lines();
    let quote = text.line_to_char(150) + 17;
    text.remove(quote..quote + 1);
    highlighter.invalidate_edit(&text, 150, 151, 151);
    read(&mut highlighter, &text, 200);
    assert!(highlighter.cache.as_ref().unwrap().context(399).is_none());
    let actual = read(&mut highlighter, &text, 399);
    let fresh = highlight_block(highlighter.language(), &text.to_string());
    assert_eq!(actual, fresh[399]);
    assert_eq!(actual[0].kind, TokenKind::String);
}

#[test]
fn an_edit_in_a_pending_suffix_invalidates_its_tokens() {
    let (mut text, mut highlighter) = rust_lines();
    let start = text.line_to_char(150);
    let end = text.line_to_char(261);
    text.remove(start..end);
    text.insert(
        start,
        &format!("/*\n{}*/\n", "let text = \"hello\";\n".repeat(109)),
    );
    highlighter.invalidate_edit(&text, 150, 261, 261);
    read(&mut highlighter, &text, 200);
    assert!(highlighter.cache.as_ref().unwrap().context(350).is_none());
    text.insert(text.line_to_char(350), "// ");
    highlighter.invalidate_edit(&text, 350, 351, 351);
    read(&mut highlighter, &text, 399);
    let actual = read(&mut highlighter, &text, 350);
    let fresh = highlight_block(highlighter.language(), &text.to_string());
    assert_eq!(actual, fresh[350]);
    assert_eq!(actual.len(), 1);
    assert_eq!(actual[0].kind, TokenKind::Comment);
}

fn next(state: &mut u32) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state as usize
}

#[test]
fn arbitrary_edit_batches_match_a_fresh_scan_everywhere() {
    let samples = [
        (
            "sample.rs",
            "fn main() {\n  let item = r#\"value\"#;\n  /* a\n     b */\n}\n",
        ),
        (
            "sample.tsx",
            "function App() {\n  return <div>text {name}</div>;\n  const text = `a\nb`;\n}\n",
        ),
        (
            "sample.html",
            "<script>\nconst text = `a\nb`;\n</script>\n<style>.item { color: red }</style>\n",
        ),
        (
            "sample.py",
            "def f():\n    return f\"{name}\"\ntext = \"\"\"a\nb\"\"\"\n",
        ),
        ("sample.rb", "def f\n  text = <<~DOC\n  value\n  DOC\nend\n"),
        (
            "sample.yml",
            "document:\n  text: |\n    one\n    two\n  n: 4\n",
        ),
        (
            "sample.cpp",
            "auto s = R\"art(a\nb)art\";\nint f() {\n  return 1;\n}\n",
        ),
        (
            "sample.go",
            "package main\nfunc f() {\n  s := `a\nb`\n  _ = s\n}\n",
        ),
    ];
    let mut random = 0x3c19_6ab5;
    for (path, sample) in samples {
        let mut text = Rope::from_str(&sample.repeat(64));
        let mut cache = Highlighter::new(detect(path));
        for batch in 0..48 {
            for _ in 0..=next(&mut random) % 2 {
                let line = next(&mut random) % (text.len_lines() - 1);
                let width = text.line(line).len_chars();
                let start = text.line_to_char(line) + next(&mut random) % width;
                let end = (start + next(&mut random) % 5).min(text.len_chars() - 1);
                let old_suffix = text.char_to_line(end) + 1;
                let insertion =
                    ["", "/*", "*/", "\"", "`", "\n", "#", "字", "\\", "}"][next(&mut random) % 10];
                text.remove(start..end);
                text.insert(start, insertion);
                let new_suffix = text.char_to_line(start + insertion.chars().count()) + 1;
                cache.invalidate_edit(&text, line, old_suffix, new_suffix);
                let seek = (line + 35).min(text.len_lines() - 1);
                read(&mut cache, &text, seek);
            }
            let last = text.len_lines() - 1;
            read(&mut cache, &text, last);
            let fresh = highlight_block(cache.language(), &text.to_string());
            for (line, expected) in fresh.into_iter().enumerate() {
                assert_eq!(
                    read(&mut cache, &text, line),
                    expected,
                    "{path}, {batch}, {line}"
                );
            }
        }
    }
}
