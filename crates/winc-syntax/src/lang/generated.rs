//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use super::Language;

/// `arkts` 的元数据。
pub(super) static ARKTS: Language = Language {
    id: "arkts",
    name: "ArkTS",
    extensions: &["ets"],
    limn: Some(limn::lang::arkts),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `astro` 的元数据。
pub(super) static ASTRO: Language = Language {
    id: "astro",
    name: "Astro",
    extensions: &["astro"],
    limn: Some(limn::lang::astro),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    first_line: true,
    ..super::DEFAULT
};

/// `batch` 的元数据。
pub(super) static BATCH: Language = Language {
    id: "batch",
    name: "Batch",
    extensions: &["bat", "cmd"],
    limn: Some(limn::lang::bat),
    ignore_case: true,
    line_comments: &["::", "REM ", "rem ", "Rem ", "@REM ", "@rem "],
    ..super::DEFAULT
};

/// `c` 的元数据。
pub(super) static C: Language = Language {
    id: "c",
    name: "C",
    extensions: &["c", "h"],
    limn: Some(limn::lang::c),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `clojure` 的元数据。
pub(super) static CLOJURE: Language = Language {
    id: "clojure",
    name: "Clojure",
    extensions: &["clj", "cljs", "cljc", "edn", "bb"],
    interpreters: &["clojure", "bb"],
    limn: Some(limn::lang::clojure),
    line_comments: &[";"],
    name_chars: &['-', '*', '!', '?', '<', '>', '=', '+'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `cmake` 的元数据。
pub(super) static CMAKE: Language = Language {
    id: "cmake",
    name: "CMake",
    extensions: &["cmake"],
    file_names: &["CMakeLists.txt", "CMakeCache.txt"],
    limn: Some(limn::lang::cmake),
    ignore_case: true,
    line_comments: &["#"],
    long_brackets: Some("#"),
    indent_after: &['('],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `common-lisp` 的元数据。
pub(super) static COMMON_LISP: Language = Language {
    id: "common-lisp",
    name: "Common Lisp",
    extensions: &["lisp", "lsp", "cl", "asd"],
    limn: Some(limn::lang::lisp),
    line_comments: &[";"],
    block_comments: &[("#|", "|#")],
    nested_comments: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `cpp` 的元数据。
pub(super) static CPP: Language = Language {
    id: "cpp",
    name: "C++",
    extensions: &[
        "cpp", "cc", "cxx", "c++", "hpp", "hh", "hxx", "h++", "inl", "ipp", "tpp", "ixx", "cppm",
        "cu", "cuh", "ino",
    ],
    limn: Some(limn::lang::cpp),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8", "R", "LR", "uR", "u8R"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `csharp` 的元数据。
pub(super) static CSHARP: Language = Language {
    id: "csharp",
    name: "C#",
    extensions: &["cs", "csx"],
    limn: Some(limn::lang::cs),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `css` 的元数据。
pub(super) static CSS: Language = Language {
    id: "css",
    name: "CSS",
    extensions: &["css"],
    limn: Some(limn::lang::css),
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `csv` 的元数据。
pub(super) static CSV: Language = Language {
    id: "csv",
    name: "CSV",
    extensions: &["csv"],
    limn: Some(limn::lang::plain),
    ..super::DEFAULT
};

/// `dart` 的元数据。
pub(super) static DART: Language = Language {
    id: "dart",
    name: "Dart",
    extensions: &["dart"],
    interpreters: &["dart"],
    limn: Some(limn::lang::dart),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    single_quote_string: true,
    triple_quotes: true,
    string_prefixes: &["r"],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `device-tree` 的元数据。
pub(super) static DEVICE_TREE: Language = Language {
    id: "device-tree",
    name: "Device Tree",
    extensions: &["dts", "dtsi"],
    limn: Some(limn::lang::dts),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    name_chars: &[',', '-', '+', '.', '#', '?'],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `diff` 的元数据。
pub(super) static DIFF: Language = Language {
    id: "diff",
    name: "Diff",
    extensions: &["diff", "patch"],
    limn: Some(limn::lang::diff),
    ..super::DEFAULT
};

/// `dockerfile` 的元数据。
pub(super) static DOCKERFILE: Language = Language {
    id: "dockerfile",
    name: "Dockerfile",
    extensions: &["dockerfile"],
    file_names: &["Dockerfile", "Containerfile"],
    name_prefixes: &["Dockerfile.", "Containerfile."],
    limn: Some(limn::lang::docker),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{'],
    ..super::DEFAULT
};

/// `dotenv` 的元数据。
pub(super) static DOTENV: Language = Language {
    id: "dotenv",
    name: "Dotenv",
    extensions: &["env"],
    file_names: &[
        "Cargo.lock",
        "Pipfile",
        "poetry.lock",
        "uv.lock",
        "pdm.lock",
    ],
    name_prefixes: &[".env."],
    limn: Some(limn::lang::dotenv),
    line_comments: &["#"],
    single_quote_string: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `elixir` 的元数据。
pub(super) static ELIXIR: Language = Language {
    id: "elixir",
    name: "Elixir",
    extensions: &["ex", "exs"],
    file_names: &["mix.lock"],
    interpreters: &["elixir"],
    limn: Some(limn::lang::elixir),
    capitalized_types: true,
    line_comments: &["#"],
    single_quote_string: true,
    triple_quotes: true,
    name_suffixes: &['?', '!'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `erlang` 的元数据。
pub(super) static ERLANG: Language = Language {
    id: "erlang",
    name: "Erlang",
    extensions: &["erl", "hrl", "escript"],
    file_names: &["rebar.config", "rebar.lock"],
    interpreters: &["escript"],
    limn: Some(limn::lang::erlang),
    line_comments: &["%"],
    single_quote_string: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `fish` 的元数据。
pub(super) static FISH: Language = Language {
    id: "fish",
    name: "Fish",
    extensions: &["fish"],
    interpreters: &["fish"],
    limn: Some(limn::lang::fish),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{'],
    ..super::DEFAULT
};

/// `fsharp` 的元数据。
pub(super) static FSHARP: Language = Language {
    id: "fsharp",
    name: "F#",
    extensions: &["fs", "fsi", "fsx"],
    limn: Some(limn::lang::fsharp),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("(*", "*)")],
    nested_comments: true,
    triple_quotes: true,
    name_chars: &['\''],
    ..super::DEFAULT
};

/// `gdscript` 的元数据。
pub(super) static GDSCRIPT: Language = Language {
    id: "gdscript",
    name: "GDScript",
    extensions: &["gd"],
    limn: Some(limn::lang::gdscript),
    capitalized_types: true,
    line_comments: &["#"],
    single_quote_string: true,
    triple_quotes: true,
    indent_after: &[':', '{', '(', '['],
    indent_unit: "\t",
    ..super::DEFAULT
};

/// `go` 的元数据。
pub(super) static GO: Language = Language {
    id: "go",
    name: "Go",
    extensions: &["go"],
    limn: Some(limn::lang::go),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    backtick_string: true,
    indent_after: &['{', '(', '['],
    indent_unit: "\t",
    ..super::DEFAULT
};

/// `graphql` 的元数据。
pub(super) static GRAPHQL: Language = Language {
    id: "graphql",
    name: "GraphQL",
    extensions: &["graphql", "gql", "graphqls"],
    limn: Some(limn::lang::graphql),
    capitalized_types: true,
    line_comments: &["#"],
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `groovy` 的元数据。
pub(super) static GROOVY: Language = Language {
    id: "groovy",
    name: "Groovy",
    extensions: &["groovy", "gradle"],
    file_names: &["Jenkinsfile"],
    name_prefixes: &["Jenkinsfile."],
    interpreters: &["groovy"],
    limn: Some(limn::lang::groovy),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `haskell` 的元数据。
pub(super) static HASKELL: Language = Language {
    id: "haskell",
    name: "Haskell",
    extensions: &["hs", "hs-boot", "hsc"],
    interpreters: &["runhaskell", "runghc"],
    limn: Some(limn::lang::haskell),
    capitalized_types: true,
    line_comments: &["--"],
    block_comments: &[("{-", "-}")],
    nested_comments: true,
    name_chars: &['\''],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `hcl` 的元数据。
pub(super) static HCL: Language = Language {
    id: "hcl",
    name: "HCL",
    extensions: &["tf", "tfvars", "hcl", "nomad", "tftest"],
    file_names: &[".terraformrc", "terraform.rc"],
    limn: Some(limn::lang::hcl),
    line_comments: &["#", "//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `html` 的元数据。
pub(super) static HTML: Language = Language {
    id: "html",
    name: "HTML",
    extensions: &["html", "htm", "xhtml"],
    limn: Some(limn::lang::html),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `http` 的元数据。
pub(super) static HTTP: Language = Language {
    id: "http",
    name: "HTTP",
    extensions: &["http", "rest"],
    limn: Some(limn::lang::http),
    line_comments: &["#", "//"],
    indent_after: &['{', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `ignore` 的元数据。
pub(super) static IGNORE: Language = Language {
    id: "ignore",
    name: "Ignore",
    file_names: &[
        ".gitignore",
        ".dockerignore",
        ".npmignore",
        ".prettierignore",
        ".eslintignore",
        ".stylelintignore",
        ".hgignore",
        ".containerignore",
        ".gitattributes",
        "CODEOWNERS",
    ],
    line_comments: &["#"],
    ..super::DEFAULT
};

/// `ini` 的元数据。
pub(super) static INI: Language = Language {
    id: "ini",
    name: "INI",
    extensions: &[
        "ini", "cfg", "conf", "desktop", "service", "inf", "tscn", "tres",
    ],
    file_names: &[
        ".editorconfig",
        ".gitconfig",
        ".gitmodules",
        ".npmrc",
        ".pylintrc",
        ".flake8",
        ".coveragerc",
        "project.godot",
    ],
    limn: Some(limn::lang::ini),
    line_comments: &["#", ";"],
    single_quote_string: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `jai` 的元数据。
pub(super) static JAI: Language = Language {
    id: "jai",
    name: "Jai",
    extensions: &["jai"],
    limn: Some(limn::lang::jai),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `java` 的元数据。
pub(super) static JAVA: Language = Language {
    id: "java",
    name: "Java",
    extensions: &["java"],
    limn: Some(limn::lang::java),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `javascript` 的元数据。
pub(super) static JAVASCRIPT: Language = Language {
    id: "javascript",
    name: "JavaScript",
    extensions: &["js", "mjs", "cjs", "jsx"],
    interpreters: &["node", "nodejs", "deno", "bun"],
    limn: Some(limn::lang::jsx),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `json` 的元数据。
pub(super) static JSON: Language = Language {
    id: "json",
    name: "JSON",
    extensions: &[
        "json",
        "jsonc",
        "json5",
        "jsonl",
        "ndjson",
        "geojson",
        "webmanifest",
        "code-workspace",
        "winc-project",
        "sublime-project",
    ],
    file_names: &[
        ".babelrc",
        ".eslintrc",
        ".prettierrc",
        ".jshintrc",
        ".swcrc",
        "composer.lock",
        "flake.lock",
    ],
    limn: Some(limn::lang::json),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `julia` 的元数据。
pub(super) static JULIA: Language = Language {
    id: "julia",
    name: "Julia",
    extensions: &["jl"],
    interpreters: &["julia"],
    limn: Some(limn::lang::julia),
    capitalized_types: true,
    line_comments: &["#"],
    block_comments: &[("#=", "=#")],
    nested_comments: true,
    triple_quotes: true,
    string_prefixes: &["r", "b", "raw"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `kotlin` 的元数据。
pub(super) static KOTLIN: Language = Language {
    id: "kotlin",
    name: "Kotlin",
    extensions: &["kt", "kts"],
    interpreters: &["kotlin", "kscript"],
    limn: Some(limn::lang::kt),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `latex` 的元数据。
pub(super) static LATEX: Language = Language {
    id: "latex",
    name: "LaTeX",
    extensions: &["tex", "ltx", "sty", "cls", "dtx"],
    limn: Some(limn::lang::tex),
    line_comments: &["%"],
    surround: &['$'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `less` 的元数据。
pub(super) static LESS: Language = Language {
    id: "less",
    name: "Less",
    extensions: &["less"],
    limn: Some(limn::lang::scss),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-', '@'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `liquid` 的元数据。
pub(super) static LIQUID: Language = Language {
    id: "liquid",
    name: "Liquid",
    extensions: &["liquid"],
    limn: Some(limn::lang::liquid),
    block_comments: &[("{% comment %}", "{% endcomment %}"), ("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `log` 的元数据。
pub(super) static LOG: Language = Language {
    id: "log",
    name: "Log",
    extensions: &["log"],
    limn: Some(limn::lang::log),
    ..super::DEFAULT
};

/// `lua` 的元数据。
pub(super) static LUA: Language = Language {
    id: "lua",
    name: "Lua",
    extensions: &["lua", "luau", "rockspec"],
    interpreters: &["lua", "luajit"],
    limn: Some(limn::lang::lua),
    line_comments: &["--"],
    single_quote_string: true,
    long_brackets: Some("--"),
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `makefile` 的元数据。
pub(super) static MAKEFILE: Language = Language {
    id: "makefile",
    name: "Makefile",
    extensions: &["mk", "mak"],
    file_names: &["Makefile", "makefile", "GNUmakefile", "OCamlMakefile"],
    name_prefixes: &["Makefile."],
    interpreters: &["make"],
    limn: Some(limn::lang::make),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['-'],
    indent_after: &['{'],
    indent_unit: "\t",
    ..super::DEFAULT
};

/// `markdown` 的元数据。
pub(super) static MARKDOWN: Language = Language {
    id: "markdown",
    name: "Markdown",
    extensions: &["md", "markdown", "mdown", "mkd", "mkdn"],
    limn: Some(limn::lang::md),
    block_comments: &[("<!--", "-->")],
    cjk_pairs: true,
    surround: &['*', '_', '~', '$'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `matlab` 的元数据。
pub(super) static MATLAB: Language = Language {
    id: "matlab",
    name: "MATLAB",
    limn: Some(limn::lang::matlab),
    line_comments: &["%"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `mermaid` 的元数据。
pub(super) static MERMAID: Language = Language {
    id: "mermaid",
    name: "Mermaid",
    extensions: &["mmd", "mermaid"],
    limn: Some(limn::lang::mermaid),
    line_comments: &["%%"],
    ..super::DEFAULT
};

/// `nix` 的元数据。
pub(super) static NIX: Language = Language {
    id: "nix",
    name: "Nix",
    extensions: &["nix"],
    limn: Some(limn::lang::nix),
    line_comments: &["#"],
    block_comments: &[("/*", "*/")],
    name_chars: &['\'', '-'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `nunjucks` 的元数据。
pub(super) static NUNJUCKS: Language = Language {
    id: "nunjucks",
    name: "Nunjucks",
    extensions: &["njk", "nunjucks"],
    limn: Some(limn::lang::nunjucks),
    block_comments: &[("{#", "#}"), ("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `nushell` 的元数据。
pub(super) static NUSHELL: Language = Language {
    id: "nushell",
    name: "Nushell",
    extensions: &["nu"],
    interpreters: &["nu"],
    limn: Some(limn::lang::nu),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['-'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `objective-c` 的元数据。
pub(super) static OBJECTIVE_C: Language = Language {
    id: "objective-c",
    name: "Objective-C",
    extensions: &["m"],
    limn: Some(limn::lang::objc),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `objective-cpp` 的元数据。
pub(super) static OBJECTIVE_CPP: Language = Language {
    id: "objective-cpp",
    name: "Objective-C++",
    extensions: &["mm"],
    limn: Some(limn::lang::objcpp),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8", "R", "LR", "uR", "u8R"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `ocaml` 的元数据。
pub(super) static OCAML: Language = Language {
    id: "ocaml",
    name: "OCaml",
    extensions: &["ml", "mli", "mll", "mly"],
    interpreters: &["ocaml"],
    limn: Some(limn::lang::ocaml),
    capitalized_types: true,
    block_comments: &[("(*", "*)")],
    nested_comments: true,
    name_chars: &['\''],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `perl` 的元数据。
pub(super) static PERL: Language = Language {
    id: "perl",
    name: "Perl",
    extensions: &["pl", "pm", "t", "psgi", "pod"],
    file_names: &["latexmkrc", ".latexmkrc", "LatexMk"],
    interpreters: &["perl"],
    limn: Some(limn::lang::perl),
    line_comments: &["#"],
    block_comments: &[
        ("=pod", "=cut"),
        ("=head", "=cut"),
        ("=over", "=cut"),
        ("=item", "=cut"),
        ("=begin", "=cut"),
        ("=for", "=cut"),
        ("=encoding", "=cut"),
    ],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `php` 的元数据。
pub(super) static PHP: Language = Language {
    id: "php",
    name: "PHP",
    extensions: &["php", "phtml", "php3", "php4", "php5", "php8", "phps"],
    interpreters: &["php"],
    limn: Some(limn::lang::php),
    capitalized_types: true,
    ignore_case: true,
    line_comments: &["//", "#"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    name_sigils: &['$'],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `powershell` 的元数据。
pub(super) static POWERSHELL: Language = Language {
    id: "powershell",
    name: "PowerShell",
    extensions: &["ps1", "psm1", "psd1"],
    interpreters: &["pwsh", "powershell"],
    limn: Some(limn::lang::powershell),
    ignore_case: true,
    line_comments: &["#"],
    block_comments: &[("<#", "#>")],
    single_quote_string: true,
    name_chars: &['-'],
    name_sigils: &['$'],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `properties` 的元数据。
pub(super) static PROPERTIES: Language = Language {
    id: "properties",
    name: "Properties",
    extensions: &["properties"],
    file_names: &[
        "Cargo.lock",
        "Pipfile",
        "poetry.lock",
        "uv.lock",
        "pdm.lock",
    ],
    limn: Some(limn::lang::ini),
    line_comments: &["#", "!"],
    single_quote_string: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `protobuf` 的元数据。
pub(super) static PROTOBUF: Language = Language {
    id: "protobuf",
    name: "Protocol Buffers",
    extensions: &["proto"],
    limn: Some(limn::lang::proto),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `python` 的元数据。
pub(super) static PYTHON: Language = Language {
    id: "python",
    name: "Python",
    extensions: &["py", "pyi", "pyw", "bzl", "star"],
    file_names: &[
        "SConstruct",
        "SConscript",
        "BUILD",
        "BUILD.bazel",
        "WORKSPACE",
        "WORKSPACE.bazel",
        "MODULE.bazel",
        "BUCK",
    ],
    interpreters: &["python", "pypy"],
    limn: Some(limn::lang::py),
    capitalized_types: true,
    line_comments: &["#"],
    single_quote_string: true,
    triple_quotes: true,
    string_prefixes: &["f", "b", "u", "r", "t", "rb", "br", "fr", "rf", "tr", "rt"],
    indent_after: &[':', '(', '[', '{'],
    ..super::DEFAULT
};

/// `r` 的元数据。
pub(super) static R: Language = Language {
    id: "r",
    name: "R",
    extensions: &["r", "rprofile"],
    file_names: &[".Rprofile"],
    interpreters: &["Rscript"],
    limn: Some(limn::lang::r),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `ruby` 的元数据。
pub(super) static RUBY: Language = Language {
    id: "ruby",
    name: "Ruby",
    extensions: &["rb", "rake", "gemspec", "rbi", "podspec", "jbuilder"],
    file_names: &[
        "config.ru",
        "Gemfile",
        "Rakefile",
        "Podfile",
        "Vagrantfile",
        "Brewfile",
        "Fastfile",
        "Appfile",
        "Guardfile",
        "Capfile",
        "Dangerfile",
        "Steepfile",
    ],
    interpreters: &["ruby", "jruby"],
    limn: Some(limn::lang::rb),
    capitalized_types: true,
    line_comments: &["#"],
    block_comments: &[("=begin", "=end")],
    single_quote_string: true,
    backtick_string: true,
    name_sigils: &['@', '$'],
    name_suffixes: &['?', '!'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `rust` 的元数据。
pub(super) static RUST: Language = Language {
    id: "rust",
    name: "Rust",
    extensions: &["rs"],
    limn: Some(limn::lang::rs),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    string_prefixes: &["b", "r", "br", "c", "cr"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `sass` 的元数据。
pub(super) static SASS: Language = Language {
    id: "sass",
    name: "Sass",
    extensions: &["sass"],
    limn: Some(limn::lang::sass),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-', '$'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `scala` 的元数据。
pub(super) static SCALA: Language = Language {
    id: "scala",
    name: "Scala",
    extensions: &["scala", "sc"],
    interpreters: &["scala"],
    limn: Some(limn::lang::scala),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    triple_quotes: true,
    string_prefixes: &["s", "f", "raw"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `scss` 的元数据。
pub(super) static SCSS: Language = Language {
    id: "scss",
    name: "SCSS",
    extensions: &["scss"],
    limn: Some(limn::lang::scss),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-', '$'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `shell` 的元数据。
pub(super) static SHELL: Language = Language {
    id: "shell",
    name: "Shell",
    extensions: &["sh", "bash", "zsh", "ksh", "ash"],
    file_names: &[
        ".bashrc",
        ".bash_profile",
        ".bash_aliases",
        ".bash_logout",
        ".zshrc",
        ".zprofile",
        ".zshenv",
        ".zlogin",
        ".zlogout",
        ".profile",
        ".envrc",
        "PKGBUILD",
        "APKBUILD",
    ],
    interpreters: &["sh", "bash", "zsh", "ksh", "dash", "ash", "mksh"],
    limn: Some(limn::lang::bash),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{'],
    ..super::DEFAULT
};

/// `sql` 的元数据。
pub(super) static SQL: Language = Language {
    id: "sql",
    name: "SQL",
    extensions: &["sql"],
    limn: Some(limn::lang::sql),
    ignore_case: true,
    line_comments: &["--"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    string_prefixes: &["N", "E", "X", "B"],
    indent_after: &['('],
    ..super::DEFAULT
};

/// `svelte` 的元数据。
pub(super) static SVELTE: Language = Language {
    id: "svelte",
    name: "Svelte",
    extensions: &["svelte"],
    limn: Some(limn::lang::svelte),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `svg` 的元数据。
pub(super) static SVG: Language = Language {
    id: "svg",
    name: "SVG",
    extensions: &["svg"],
    limn: Some(limn::lang::svg),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `swift` 的元数据。
pub(super) static SWIFT: Language = Language {
    id: "swift",
    name: "Swift",
    extensions: &["swift"],
    interpreters: &["swift"],
    limn: Some(limn::lang::swift),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `toml` 的元数据。
pub(super) static TOML: Language = Language {
    id: "toml",
    name: "TOML",
    extensions: &["toml"],
    file_names: &[
        "Cargo.lock",
        "Pipfile",
        "poetry.lock",
        "uv.lock",
        "pdm.lock",
    ],
    limn: Some(limn::lang::toml),
    line_comments: &["#"],
    single_quote_string: true,
    triple_quotes: true,
    indent_after: &['[', '{'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `tsv` 的元数据。
pub(super) static TSV: Language = Language {
    id: "tsv",
    name: "TSV",
    extensions: &["tsv", "tab"],
    limn: Some(limn::lang::plain),
    ..super::DEFAULT
};

/// `tsx` 的元数据。
pub(super) static TSX: Language = Language {
    id: "tsx",
    name: "TSX",
    extensions: &["tsx"],
    limn: Some(limn::lang::tsx),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `typescript` 的元数据。
pub(super) static TYPESCRIPT: Language = Language {
    id: "typescript",
    name: "TypeScript",
    extensions: &["ts", "mts", "cts"],
    interpreters: &["ts-node", "tsx"],
    limn: Some(limn::lang::ts),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `typst` 的元数据。
pub(super) static TYPST: Language = Language {
    id: "typst",
    name: "Typst",
    extensions: &["typ"],
    limn: Some(limn::lang::typst),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `verilog` 的元数据。
pub(super) static VERILOG: Language = Language {
    id: "verilog",
    name: "Verilog",
    extensions: &["v", "vh", "sv", "svh"],
    limn: Some(limn::lang::verilog),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// `vue` 的元数据。
pub(super) static VUE: Language = Language {
    id: "vue",
    name: "Vue",
    extensions: &["vue"],
    limn: Some(limn::lang::vue),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `wxml` 的元数据。
pub(super) static WXML: Language = Language {
    id: "wxml",
    name: "WXML",
    extensions: &["wxml"],
    limn: Some(limn::lang::wxml),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `wxs` 的元数据。
pub(super) static WXS: Language = Language {
    id: "wxs",
    name: "WXS",
    extensions: &["wxs"],
    limn: Some(limn::lang::js),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `wxss` 的元数据。
pub(super) static WXSS: Language = Language {
    id: "wxss",
    name: "WXSS",
    extensions: &["wxss"],
    limn: Some(limn::lang::css),
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `xml` 的元数据。
pub(super) static XML: Language = Language {
    id: "xml",
    name: "XML",
    extensions: &[
        "xml",
        "plist",
        "xsd",
        "xsl",
        "xslt",
        "xaml",
        "axaml",
        "csproj",
        "fsproj",
        "vbproj",
        "vcxproj",
        "props",
        "targets",
        "nuspec",
        "resx",
        "storyboard",
        "xib",
        "xcscheme",
        "wsdl",
        "rss",
        "atom",
        "kml",
    ],
    limn: Some(limn::lang::xml),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `yaml` 的元数据。
pub(super) static YAML: Language = Language {
    id: "yaml",
    name: "YAML",
    extensions: &["yaml", "yml"],
    file_names: &["yarn.lock", ".clang-format", ".clang-tidy", ".yamllint"],
    limn: Some(limn::lang::yaml),
    line_comments: &["#"],
    single_quote_string: true,
    indent_after: &[':'],
    indent_unit: "  ",
    ..super::DEFAULT
};

/// `zig` 的元数据。
pub(super) static ZIG: Language = Language {
    id: "zig",
    name: "Zig",
    extensions: &["zig", "zon"],
    limn: Some(limn::lang::zig),
    capitalized_types: true,
    line_comments: &["//"],
    indent_after: &['{', '(', '['],
    ..super::DEFAULT
};

/// 全部语言（不含纯文本），顺序决定识别时的先后与列表中的顺序。
pub(super) static LANGUAGES: &[&Language] = &[
    &PYTHON,
    &RUST,
    &TYPESCRIPT,
    &JAVASCRIPT,
    &ARKTS,
    &WXS,
    &GO,
    &C,
    &CPP,
    &OBJECTIVE_C,
    &OBJECTIVE_CPP,
    &JAVA,
    &KOTLIN,
    &SWIFT,
    &SCALA,
    &GROOVY,
    &CSHARP,
    &PHP,
    &RUBY,
    &LUA,
    &PERL,
    &R,
    &DART,
    &ZIG,
    &JAI,
    &HASKELL,
    &ELIXIR,
    &ERLANG,
    &JULIA,
    &MATLAB,
    &CLOJURE,
    &OCAML,
    &FSHARP,
    &SHELL,
    &FISH,
    &POWERSHELL,
    &BATCH,
    &DOCKERFILE,
    &MAKEFILE,
    &CMAKE,
    &HCL,
    &PROTOBUF,
    &GRAPHQL,
    &NIX,
    &TOML,
    &YAML,
    &INI,
    &PROPERTIES,
    &DOTENV,
    &IGNORE,
    &JSON,
    &HTTP,
    &HTML,
    &XML,
    &SVG,
    &VUE,
    &SVELTE,
    &ASTRO,
    &LIQUID,
    &NUNJUCKS,
    &WXML,
    &CSS,
    &SCSS,
    &SASS,
    &LESS,
    &WXSS,
    &SQL,
    &MARKDOWN,
    &LATEX,
    &DIFF,
    &LOG,
    &CSV,
    &TSV,
    &COMMON_LISP,
    &TSX,
    &TYPST,
    &DEVICE_TREE,
    &GDSCRIPT,
    &MERMAID,
    &NUSHELL,
    &VERILOG,
];
