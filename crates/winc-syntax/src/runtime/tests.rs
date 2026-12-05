//! 运行时语言的编译、缓存、嵌入和替换。

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ropey::Rope;

use super::*;
use crate::Token;

pub(crate) fn await_ready(
    registry: &LanguageRegistry,
    id: &str,
    highlighter: &mut Highlighter,
    text: &Rope,
) {
    let until = Instant::now() + Duration::from_secs(4);
    loop {
        highlighter.prepare(text, 0, 0);
        match registry.status(id) {
            LanguageStatus::Ready => {
                highlighter.prepare(text, 0, 0);
                return;
            }
            LanguageStatus::Error(error) => panic!("{error}"),
            _ => assert!(Instant::now() < until, "{id}"),
        }
        std::thread::yield_now();
    }
}

fn register(registry: &LanguageRegistry, source: &str) -> String {
    registry.register(Path::new("test.syntax"), source).unwrap()
}

fn read(highlighter: &mut Highlighter, text: &Rope, line: usize) -> Vec<Token> {
    let mut tokens = Vec::new();
    highlighter.tokens(text, line, 0, &mut tokens);
    tokens
}

#[test]
fn runtime_matches_compiled_snapshots() {
    let registry = LanguageRegistry::new();
    for (file, source) in [
        ("code.syntax", include_str!("fixtures/code.syntax")),
        ("c-like.syntax", include_str!("fixtures/c-like.syntax")),
    ] {
        registry
            .register_fragments(Path::new(file), source)
            .unwrap();
    }
    for (definition, source, expected) in [
        (
            include_str!("fixtures/gdscript.syntax"),
            include_str!("fixtures/player.gd"),
            include_str!("fixtures/player.gd.tokens"),
        ),
        (
            include_str!("fixtures/nushell.syntax"),
            include_str!("fixtures/report.nu"),
            include_str!("fixtures/report.nu.tokens"),
        ),
    ] {
        let id = register(&registry, definition);
        let mut highlighter = registry.highlighter(&id);
        await_ready(&registry, &id, &mut highlighter, &Rope::from_str(source));
        assert_eq!(
            crate::tests::snapshots::snapshot(&mut highlighter, source, expected),
            expected,
            "{id}"
        );
    }
}

#[test]
fn runtime_is_plain_until_the_worker_wakes_the_editor() {
    let registry = LanguageRegistry::new();
    let id = register(&registry, "language local\nmode code\n  /name/ keyword");
    let (tx, rx) = mpsc::channel();
    registry.set_waker(move || {
        let _ = tx.send(());
    });
    let text = Rope::from_str("name\n");
    let mut highlighter = registry.highlighter(&id);
    assert_eq!(registry.status(&id), LanguageStatus::Registered);
    assert!(!highlighter.prepare(&text, 0, 0));
    let mut tokens = Vec::new();
    highlighter.known_tokens(&text, 0, &mut tokens);
    assert!(tokens.is_empty());
    rx.recv_timeout(Duration::from_secs(4)).unwrap();
    assert_eq!(
        read(&mut highlighter, &text, 0),
        [Token {
            start: 0,
            end: 4,
            kind: TokenKind::Keyword
        }]
    );
}

#[test]
fn runtime_replaces_removes_and_inherits_only_in_its_window() {
    let first = LanguageRegistry::new();
    let second = LanguageRegistry::new();
    register(&first, "language parent\nmode code\n  /name/ type");
    register(
        &first,
        "language child\nextends parent\nmode code\n  /new/ keyword",
    );
    register(&second, "language child\nmode code\n  /name/ number");
    let mut local = first.highlighter("child");
    let mut other = second.highlighter("child");
    let text = Rope::from_str("new name\n");
    await_ready(&first, "child", &mut local, &text);
    await_ready(&second, "child", &mut other, &text);
    assert_eq!(
        read(&mut local, &text, 0)
            .iter()
            .map(|token| token.kind)
            .collect::<Vec<_>>(),
        [TokenKind::Keyword, TokenKind::Type]
    );
    assert_eq!(read(&mut other, &text, 0)[0].kind, TokenKind::Number);
    register(&first, "language parent\nmode code\n  /name/ function");
    let mut stale = Vec::new();
    local.known_tokens(&text, 0, &mut stale);
    assert!(stale.is_empty());
    await_ready(&first, "child", &mut local, &text);
    assert_eq!(read(&mut local, &text, 0)[1].kind, TokenKind::Function);
    assert!(first.remove("child"));
    assert!(read(&mut local, &text, 0).is_empty());
    assert_eq!(read(&mut other, &text, 0)[0].kind, TokenKind::Number);
}

#[test]
fn runtime_delegates_embedding() {
    let registry = LanguageRegistry::new();
    register(&registry, "language embedded\nmode code\n  /hello/ type");
    let id = register(
        &registry,
        r#"language outer
mode code
  /<script>/ tag embed javascript delim "" "</script>"
  /<custom>/ tag embed embedded delim "" "</custom>"
  /after/ keyword
"#,
    );
    let mut highlighter = registry.highlighter(&id);
    let text = Rope::from_str(
        "<script>\nconst text = /* before\nafter */ 1; </script>\n<custom>hello</custom>\nafter\n",
    );
    await_ready(&registry, &id, &mut highlighter, &text);
    let script = read(&mut highlighter, &text, 1);
    assert_eq!(script[0].kind, TokenKind::Keyword);
    assert_eq!(read(&mut highlighter, &text, 2)[0].kind, TokenKind::Comment);
    read(&mut highlighter, &text, 3);
    let mut child = registry.highlighter("embedded");
    await_ready(&registry, "embedded", &mut child, &Rope::from_str("hello"));
    assert_eq!(read(&mut highlighter, &text, 3)[1].kind, TokenKind::Type);
    assert_eq!(read(&mut highlighter, &text, 4)[0].kind, TokenKind::Keyword);
}

#[test]
fn runtime_resumes_after_an_edit() {
    let registry = LanguageRegistry::new();
    let id = register(
        &registry,
        r#"language custom
mode code
  /\/\*/ comment push block
  /name/ keyword
mode block kind comment
  /\*\// comment pop
  /[^*]+|\*/ comment
"#,
    );
    let mut source = Rope::from_str(&"name\n".repeat(180));
    let mut cached = registry.highlighter(&id);
    await_ready(&registry, &id, &mut cached, &source);
    for line in 0..source.len_lines() {
        read(&mut cached, &source, line);
    }
    let at = source.line_to_char(30);
    source.insert(at, "/* note\n*/ ");
    cached.invalidate_edit(&source, 30, 31, 32);
    let mut fresh = registry.highlighter(&id);
    for line in 0..source.len_lines() {
        assert_eq!(
            read(&mut cached, &source, line),
            read(&mut fresh, &source, line),
            "{line}"
        );
    }
    let repaired = cached.cache.as_ref().unwrap().repaired_range().unwrap();
    assert!(repaired.end < 80, "{repaired:?}");
    assert_eq!(cached.known_quoted(31), Some(true));
}

#[test]
fn invalid_definitions_return_a_location_and_reason() {
    let registry = LanguageRegistry::new();
    let path = Path::new("bad.syntax");
    let huge = "x".repeat(MAX_DEFINITION_BYTES + 1);
    assert!(
        registry
            .register(path, &huge)
            .unwrap_err()
            .starts_with("bad.syntax:1: definition exceeds")
    );
    for (source, location, reason) in [
        (
            "language invalid\nmode code\n  /x(?=y)/ text",
            "3",
            "look-around",
        ),
        ("language invalid\nmode code\n  /x*/ text", "3", "empty"),
        (
            "language invalid\nmode code\n  /x{99999999}/ text",
            "3",
            "limit",
        ),
        (
            "language invalid\nmode code base code\n  /x/ text",
            "2",
            "cycle",
        ),
    ] {
        let id = registry.register(path, source).unwrap();
        let (tx, rx) = mpsc::channel();
        registry.set_waker(move || {
            let _ = tx.send(());
        });
        assert!(
            !registry
                .highlighter(&id)
                .prepare(&Rope::from_str("x"), 0, 0)
        );
        rx.recv_timeout(Duration::from_secs(4)).unwrap();
        let LanguageStatus::Error(error) = registry.status(&id) else {
            panic!("{source}")
        };
        assert!(
            error.starts_with(&format!("bad.syntax:{location}:")) && error.contains(reason),
            "{error}"
        );
    }
}
