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

/// `word` 在 `file` 的语言中是否是内置名。
fn builtin(file: &str, word: &str) -> bool {
    kind(file, word) == Some(crate::TokenKind::Builtin)
}

#[test]
fn detects_by_name_and_extension() {
    // 样本覆盖常见扩展名、大写扩展名、无扩展名的文件名（`Makefile`、`Cargo.lock`）和以点开头的
    // 配置文件名；`README` 没有扩展名。
    assert_eq!(detect("main.PY").id, "python");
    for file in ["Makefile", "OCamlMakefile", "rules.mak"] {
        assert_eq!(detect(file).name, "Makefile");
    }
    assert_eq!(detect("build.sh").name, "Shell");
    assert_eq!(detect("Cargo.lock").name, "TOML");
    assert_eq!(detect("rustfmt.toml").name, "TOML");
    assert_eq!(detect("ci.yml").name, "YAML");
    assert_eq!(detect("setup.cfg").name, "INI");
    assert_eq!(detect(".env").name, "Dotenv");
    assert_eq!(detect(".gitignore").name, "Ignore");
    assert_eq!(detect("main.cpp").name, "C++");
    assert_eq!(detect("main.c").name, "C");
    assert_eq!(detect("App.kt").name, "Kotlin");
    assert_eq!(detect("ContentView.swift").name, "Swift");
    assert_eq!(detect("index.html").name, "HTML");
    assert_eq!(detect("style.less").name, "Less");
    assert_eq!(detect("README").id, "text");
    assert_eq!(detect("a.ts").indent_unit, "  ");
    assert_eq!(detect("Makefile").indent_unit, "\t");
    assert_eq!(detect("rules.mk").indent_unit, "\t");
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
fn finds_by_id_or_name_ignoring_case() {
    assert_eq!(find("json").map(|l| l.name), Some("JSON"));
    assert_eq!(find("C++").map(|l| l.id), Some("cpp"));
    assert_eq!(find("objective-c").map(|l| l.name), Some("Objective-C"));
    assert!(find("text").is_none() && find("Plain Text").is_none());
    assert!(find("cobol").is_none());
    // 各语言的 id 和名字互不相同，按哪个查找都能找到同一种语言。
    for language in languages() {
        assert_eq!(find(language.id).map(|l| l.id), Some(language.id));
        assert_eq!(find(language.name).map(|l| l.id), Some(language.id));
    }
}

#[test]
fn saved_ids_including_plain_text_are_found_exactly() {
    assert!(by_id("text").is_some_and(|l| std::ptr::eq(l, detect(""))));
    assert_eq!(by_id("rust").map(|l| l.name), Some("Rust"));
    assert!(by_id("Rust").is_none() && by_id("Plain Text").is_none() && by_id("").is_none());
    for language in languages() {
        assert!(by_id(language.id).is_some_and(|l| std::ptr::eq(l, *language)));
    }
}

#[test]
fn related_languages_keep_separate_keywords() {
    // C 中 `new`、`class`、`this` 是合法的标识符；Objective-C 沿用 C。
    for word in ["new", "class", "this", "template", "namespace"] {
        assert!(!has("a.c", word), "C: {word}");
        assert!(!has("a.m", word), "Objective-C: {word}");
        assert!(has("a.cpp", word), "C++: {word}");
    }
    assert!(has("a.c", "restrict") && !has("a.cpp", "restrict"));
    assert!(has("a.cpp", "static_cast") && has("a.cpp", "decltype"));

    // Java 仅在模式守卫中将 `when` 视为关键字。
    for word in ["fun", "val", "when", "is", "object"] {
        assert!(!has("A.java", word), "Java: {word}");
        assert!(has("a.kt", word), "Kotlin: {word}");
    }
    for word in ["instanceof", "synchronized", "assert"] {
        assert!(has("A.java", word), "Java: {word}");
    }
    for word in ["implements", "throws", "static", "void"] {
        assert!(!has("a.kt", word), "Kotlin: {word}");
    }
    for word in ["def", "trait", "match"] {
        assert!(has("a.scala", word), "Scala: {word}");
    }
    for word in ["def", "in", "as"] {
        assert!(has("build.gradle", word), "Groovy: {word}");
    }
    // ArkTS 在 TypeScript 之上补充 `struct` 和 `constructor`，不影响 TypeScript 的词表。
    for word in ["struct", "constructor"] {
        assert!(
            has("Index.ets", word) && !has("a.ts", word),
            "ArkTS: {word}"
        );
    }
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
fn keyword_tables_cover_common_words() {
    for word in ["until", "select", "declare", "break"] {
        assert!(has("a.sh", word), "Shell: {word}");
    }
    for word in ["ifeq", "endif", "include", "define", "export"] {
        assert!(has("Makefile", word), "Makefile: {word}");
    }
    assert!(!has("a.sh", "ifeq"));
    assert!(builtin("a.m", "YES") && builtin("a.m", "size_t") && builtin("a.mm", "nullptr"));
    assert_eq!(kind("a.m", "@interface"), Some(crate::TokenKind::Decorator));
    assert_eq!(detect("Jenkinsfile").name, "Groovy");
    assert_eq!(detect("config.fish").name, "Fish");
    assert!(has("config.fish", "end"));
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
    ] {
        assert_eq!(detect(file).name, name, "{file}");
    }
    // vim 的俄语教程 `tutor.ru` 不是 Ruby。
    assert_eq!(detect("tutor.ru").id, "text");
}

/// Liquid 与 Nunjucks 是识别模板标签的 HTML，切换注释使用模板自己的注释；与网页、脚本和样式表
/// 互相查找用法。
#[test]
fn liquid_and_nunjucks_are_html_templates() {
    for (file, comment) in [
        ("a.liquid", ("{% comment %}", "{% endcomment %}")),
        ("a.njk", ("{#", "#}")),
        ("a.nunjucks", ("{#", "#}")),
    ] {
        let language = detect(file);
        assert!(language.names_in_strings && language.tag_indent, "{file}");
        assert_eq!(kind(file, "{{"), Some(crate::TokenKind::Decorator));
        assert_eq!(language.block_comments.first(), Some(&comment));
        assert!(language.is_related(detect("a.ts")));
        assert!(language.is_related(detect("a.css")));
    }
    assert_eq!(kind("index.html", "{{"), None);
}

/// Astro 是 HTML 类的标记语言，文件开头另有 TypeScript frontmatter；与网页、脚本和样式表
/// 互相查找用法。
#[test]
fn astro_is_html_with_frontmatter() {
    let astro = detect("src/pages/index.astro");
    assert_eq!((astro.id, astro.name), ("astro", "Astro"));
    assert!(astro.tag_indent && astro.first_line);
    assert!(astro.is_related(detect("a.ts")));
    assert!(astro.is_related(detect("a.css")));
    assert!(astro.is_related(detect("index.html")));
    assert_eq!(
        astro.file_name("untitled").as_deref(),
        Some("untitled.astro")
    );
    // 其他 HTML 类文件没有 frontmatter。
    assert!(!detect("index.html").first_line);
    assert!(!detect("App.vue").first_line);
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
    assert_eq!(by_shebang("not a shebang"), "Plain Text");
    // 按文件名认得出时不看首行。
    assert_eq!(detect_with_first_line("a.py", "#!/bin/sh").name, "Python");
}

#[test]
fn names_and_related_languages() {
    let name = |file: &str, line: &str, col: usize| {
        let chars: Vec<char> = line.chars().collect();
        detect(file)
            .name_range(&chars, col)
            .map(|r| chars[r].iter().collect::<String>())
    };
    assert_eq!(name("a.css", ".my-class {", 3).as_deref(), Some("my-class"));
    assert_eq!(
        name("a.css", "  --main-color: red", 4).as_deref(),
        Some("--main-color")
    );
    assert_eq!(name("a.php", "echo $total;", 7).as_deref(), Some("$total"));
    assert_eq!(name("a.rb", "if valid? then", 4).as_deref(), Some("valid?"));
    assert_eq!(name("a.rb", "@name = 1", 3).as_deref(), Some("@name"));
    assert_eq!(name("a.js", "const $el = 1", 7).as_deref(), Some("$el"));
    assert_eq!(name("a.clj", "(if-let [x]", 2).as_deref(), Some("if-let"));
    // 光标紧挨在名字之后也取这个名字；其他语言中 `-` 不属于名字。
    assert_eq!(name("a.rs", "a-b", 1).as_deref(), Some("a"));
    assert_eq!(name("a.rs", "x  ", 2), None);
    assert!(detect("a.rs").is_name("名字") && !detect("a.rs").is_name("1x"));

    assert!(detect("a.c").is_related(detect("b.hpp")));
    assert!(detect("a.ts").is_related(detect("App.vue")));
    assert!(detect("Index.ets").is_related(detect("a.ts")));
    assert!(detect("a.ts").is_related(detect("Index.ets")));
    assert!(!detect("Index.ets").is_related(detect("a.rs")));
    assert!(detect("a.css").is_related(detect("index.html")));
    assert!(!detect("a.rs").is_related(detect("README.md")));
}

/// 微信小程序的三种文件各是一种语言，分别沿用 HTML、CSS 和 JavaScript 的规则；与网页的语言
/// 互相查找用法。
#[test]
fn detects_wechat_mini_program_files() {
    let [wxml, wxss, wxs] = ["index.wxml", "app.wxss", "utils.wxs"].map(detect);
    assert_eq!((wxml.name, wxss.name, wxs.name), ("WXML", "WXSS", "WXS"));
    assert!(wxml.tag_indent && wxss.names_in_strings);
    assert!(
        crate::highlight_block(wxs, "function")[0]
            .iter()
            .any(|t| t.kind == crate::TokenKind::Keyword)
    );
    assert!(wxml.is_related(wxs) && wxml.is_related(wxss));
    assert!(wxs.is_related(detect("a.js")) && wxss.is_related(detect("a.css")));
    assert!(!wxss.is_related(wxs));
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
fn every_markdown_extension_is_detected() {
    // 扩展名与可预览的文件类型一致：能否预览取决于语言。
    for name in ["a.md", "a.markdown", "a.mdown", "a.mkd", "a.mkdn", "A.MD"] {
        assert_eq!(detect(name).id, "markdown", "{name}");
    }
}

/// 认得出的扩展名优先于文件名开头，文件名开头只在扩展名认不出时使用。
#[test]
fn known_extensions_take_precedence_over_name_prefixes() {
    assert_eq!(detect("Dockerfile.md").id, "markdown");
    assert_eq!(detect("Dockerfile.yml").id, "yaml");
    assert_eq!(detect("Dockerfile.dev").id, "dockerfile");
    assert_eq!(detect(".env.local").id, "dotenv");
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
