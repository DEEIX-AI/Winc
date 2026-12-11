//! `lang` 模块的测试：按文件名与扩展名识别语言、Dockerfile 指令的适用范围，以及按 id 与名字
//! 查找语言。
//!
//! 关键字与内置名表按常用词抽样检查，覆盖相近语言不混入、词表扩充后仍能识别常见词两项要求。

use super::*;

fn line_tokens(file: &str, source: &str) -> Vec<crate::Token> {
    let mut tokens = Vec::new();
    crate::Highlighter::new(detect(file)).tokens(&ropey::Rope::from_str(source), 0, &mut tokens);
    tokens
}

/// 单独分析 `word` 时它的类别。范围未覆盖整个词时返回 `None`。
fn kind(file: &str, word: &str) -> Option<crate::TokenKind> {
    let tokens = line_tokens(file, word);
    match tokens.as_slice() {
        [t] if t.start == 0 && t.end == word.chars().count() => Some(t.kind),
        _ => None,
    }
}

/// `word` 在 `file` 的语言中是否是关键字。
fn has(file: &str, word: &str) -> bool {
    kind(file, word) == Some(crate::TokenKind::Keyword)
}

/// 用户为扩展名指定的语言只用于内置规则认不出的扩展名，不区分大小写，排在 `#!` 行之前。
#[test]
fn extension_languages_cover_only_unrecognized_extensions() {
    use crate::{detect_with_first_line, set_extension_languages, unrecognized_extension};

    assert_eq!(unrecognized_extension("page.UX").as_deref(), Some("ux"));
    for name in ["main.rs", "Makefile", ".env", "README", "app.log.1"] {
        assert_eq!(unrecognized_extension(name), None, "{name}");
    }
    set_extension_languages([("UX", "vue"), ("rs", "python"), ("tpl", "no-such-language")]);
    assert_eq!(detect("page.ux").id, "vue");
    assert_eq!(detect("PAGE.UX").id, "vue");
    assert_eq!(detect_with_first_line("run.ux", "#!/bin/sh").id, "vue");
    assert_eq!(detect("main.rs").id, "rust");
    assert_eq!(detect("page.tpl").id, "text");
    set_extension_languages([]);
    assert_eq!(detect("page.ux").id, "text");
}

#[test]
fn dockerfile_directives_are_keywords_only_for_dockerfile() {
    use crate::{Token, TokenKind};

    assert!(has("Dockerfile", "FROM") && has("Dockerfile", "RUN"));
    assert_eq!(
        line_tokens("Dockerfile", "RUN then"),
        [
            Token {
                start: 0,
                end: 3,
                kind: TokenKind::Keyword
            },
            Token {
                start: 4,
                end: 8,
                kind: TokenKind::Keyword
            },
        ],
    );
    for file in ["build.sh", "Makefile"] {
        assert!(!has(file, "FROM") && !has(file, "RUN"), "{file}");
    }
    assert!(has("build.sh", "then"));
    assert!(line_tokens("Dockerfile", "then").is_empty());
    assert!(!has("Makefile", "then"));
    assert!(line_tokens("Makefile", "\tthen").is_empty());
}

#[test]
fn contextual_keywords_are_recognized_in_declarations() {
    for (file, word, source) in [
        ("A.java", "record", "record Point(int x) {}"),
        ("A.java", "when", "case Integer i when i > 0 -> 1;"),
        ("build.gradle", "trait", "trait Greeter {}"),
        ("a.scala", "given", "given number: Int = 1"),
    ] {
        let start = source.find(word).unwrap();
        assert!(
            line_tokens(file, source).contains(&crate::Token {
                start,
                end: start + word.len(),
                kind: crate::TokenKind::Keyword
            }),
            "{file}: {source}",
        );
    }
}

#[test]
fn detects_common_languages_and_names() {
    for (file, name) in [
        ("Program.cs", "C#"),
        ("index.php", "PHP"),
        ("Gemfile", "Ruby"),
        ("config.ru", "Ruby"),
        ("init.lua", "Lua"),
        ("a.pl", "Perl"),
        ("latexmkrc", "Perl"),
        (".latexmkrc", "Perl"),
        ("LatexMk", "Perl"),
        ("a.R", "R"),
        ("main.dart", "Dart"),
        ("build.zig", "Zig"),
        ("main.jai", "Jai"),
        ("Main.hs", "Haskell"),
        ("mix.exs", "Elixir"),
        ("a.erl", "Erlang"),
        ("a.jl", "Julia"),
        ("core.clj", "Clojure"),
        ("a.ml", "OCaml"),
        ("a.fs", "F#"),
        ("a.ps1", "PowerShell"),
        ("a.bat", "Batch"),
        ("CMakeLists.txt", "CMake"),
        ("main.tf", "HCL"),
        ("a.proto", "Protocol Buffers"),
        ("a.asm", "Assembly"),
        ("a.vert", "GLSL"),
        ("a.hlsl", "HLSL"),
        ("a.wgsl", "WGSL"),
        ("a.sol", "Solidity"),
        ("Justfile", "Justfile"),
        (".vimrc", "Vim Script"),
        ("nginx.conf", "Nginx"),
        ("a.prisma", "Prisma"),
        ("a.j2", "Jinja"),
        ("a.mdx", "MDX"),
        ("a.rst", "reStructuredText"),
        ("a.rest", "HTTP"),
        (".gitattributes", "Git Attributes"),
        ("CODEOWNERS", "CODEOWNERS"),
        (".gitignore", "Ignore"),
        ("schema.graphql", "GraphQL"),
        ("flake.nix", "Nix"),
        ("App.svelte", "Svelte"),
        ("src/pages/index.astro", "Astro"),
        ("_includes/base.njk", "Nunjucks"),
        ("layout/theme.liquid", "Liquid"),
        ("Index.ets", "ArkTS"),
        ("Index.ETS", "ArkTS"),
        ("paper.tex", "LaTeX"),
        ("api.http", "HTTP"),
        ("api.rest", "HTTP"),
        ("Dockerfile.dev", "Dockerfile"),
        (".env.staging", "Dotenv"),
        ("BUILD.bazel", "Python"),
        ("kernel.cu", "C++"),
        ("tsconfig.json", "JSON"),
        ("App.xaml", "XML"),
        ("App.axaml", "XML"),
        // 这两个扩展名别的类型在用（Qt 项目文件、各种 DSL），不归任何内置语言。
        ("a.pro", "Plain Text"),
        ("a.dsl", "Plain Text"),
    ] {
        assert_eq!(detect(file).name, name, "{file}");
    }
    // vim 的俄语教程 `tutor.ru` 不是 Ruby。
    assert_eq!(detect("tutor.ru").id, "text");
}

#[test]
fn detects_scripts_by_shebang() {
    let by_shebang = |line: &str| detect_with_first_line("script", line).name;
    assert_eq!(by_shebang("#!/bin/bash"), "Shell");
    assert_eq!(by_shebang("#!/usr/bin/env python3.12"), "Python");
    assert_eq!(by_shebang("#!/usr/bin/env -S node --flag"), "JavaScript");
    assert_eq!(by_shebang("#!/usr/bin/env ts-node"), "TypeScript");
    assert_eq!(by_shebang("#!/usr/bin/env tsx"), "TypeScript");
    assert_eq!(by_shebang("#!/usr/bin/ruby -w"), "Ruby");
    assert_eq!(by_shebang("#!/usr/bin/env pwsh"), "PowerShell");
    for (line, name) in [
        ("#!/usr/bin/gawk -f", "AWK"),
        ("#!/usr/bin/env jq -f", "jq"),
        ("#!/usr/bin/env swipl", "Prolog"),
        ("#!/usr/bin/env racket", "Scheme"),
        ("#!/usr/bin/env tclsh", "Tcl"),
    ] {
        assert_eq!(by_shebang(line), name, "{line}");
    }
    assert_eq!(by_shebang("not a shebang"), "Plain Text");
    // 按文件名认得出时不看首行。
    assert_eq!(detect_with_first_line("a.py", "#!/bin/sh").name, "Python");
}

#[test]
fn log_files_are_detected_with_rotation_suffixes() {
    for name in [
        "server.log",
        "SERVER.LOG",
        "app.log.1",
        "app.log.2026-11-16",
    ] {
        assert_eq!(detect(name).id, "log", "{name}");
    }
    for name in ["notes.1", "log", "catalog", "app.log.gz", "main.rs.1"] {
        assert_ne!(detect(name).id, "log", "{name}");
    }
    assert_eq!(find("log").map(|l| l.name), Some("Log"));
}

#[test]
fn every_language_names_a_file_of_its_own() {
    for language in languages() {
        // `.m` 识别为 Objective-C，MATLAB 只能由代码块信息字符串或手动选择得到，没有对应的文件名。
        if language.id == "matlab" {
            assert_eq!(language.file_name("untitled"), None);
            assert_eq!(detect("untitled.m").id, "objective-c");
            continue;
        }
        let name = language.file_name("untitled").expect(language.id);
        assert_eq!(detect(&name).id, language.id, "{name}");
    }
    let named = |file: &str| detect(file).file_name("untitled").unwrap();
    for name in ["untitled.rs", "untitled.md", "untitled.py", "untitled.json"] {
        assert_eq!(named(name), name);
    }
    assert_eq!(named("untitled.cpp"), "untitled.cpp");
    assert_eq!(named("untitled.js"), "untitled.js");
    assert_eq!(named("untitled.ts"), "untitled.ts");
    assert_eq!(named("untitled.sh"), "untitled.sh");
    assert_eq!(named("untitled.html"), "untitled.html");
    // 纯文本不对应某种文件。
    assert_eq!(detect("").file_name("untitled"), None);
}

/// 同一个扩展名或文件名只属于一种语言，否则先排到的语言悄悄占用它。
#[test]
fn no_extension_or_file_name_is_claimed_twice() {
    let mut claimed = std::collections::BTreeMap::new();
    for language in languages() {
        let keys = language.extensions.iter().chain(language.file_names);
        for key in keys.map(|key| key.to_ascii_lowercase()) {
            let other = claimed.insert(key.clone(), language.id);
            if let Some(other) = other.filter(|&other| other != language.id) {
                panic!("「{key}」同时属于 {other} 和 {}", language.id);
            }
        }
    }
}
