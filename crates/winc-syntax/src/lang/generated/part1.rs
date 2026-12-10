//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use crate::lang::Language;

/// `arkts` 的元数据。
pub(in crate::lang) static ARKTS: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `assembly` 的元数据。
pub(in crate::lang) static ASSEMBLY: Language = Language {
    id: "assembly",
    name: "Assembly",
    extensions: &["asm", "s", "nasm"],
    limn: Some(limn::lang::asm),
    line_comments: &[";", "#"],
    single_quote_string: true,
    ..crate::lang::DEFAULT
};

/// `astro` 的元数据。
pub(in crate::lang) static ASTRO: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `batch` 的元数据。
pub(in crate::lang) static BATCH: Language = Language {
    id: "batch",
    name: "Batch",
    extensions: &["bat", "cmd"],
    limn: Some(limn::lang::bat),
    ignore_case: true,
    line_comments: &["::", "REM ", "rem ", "Rem ", "@REM ", "@rem "],
    ..crate::lang::DEFAULT
};

/// `c` 的元数据。
pub(in crate::lang) static C: Language = Language {
    id: "c",
    name: "C",
    extensions: &["c", "h"],
    limn: Some(limn::lang::c),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `cangjie` 的元数据。
pub(in crate::lang) static CANGJIE: Language = Language {
    id: "cangjie",
    name: "Cangjie",
    extensions: &["cj"],
    limn: Some(limn::lang::cangjie),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    single_quote_string: true,
    triple_quotes: true,
    string_prefixes: &["r", "b"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `clojure` 的元数据。
pub(in crate::lang) static CLOJURE: Language = Language {
    id: "clojure",
    name: "Clojure",
    extensions: &["clj", "cljs", "cljc", "edn", "bb"],
    interpreters: &["clojure", "bb"],
    limn: Some(limn::lang::clojure),
    line_comments: &[";"],
    name_chars: &['-', '*', '!', '?', '<', '>', '=', '+'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `cmake` 的元数据。
pub(in crate::lang) static CMAKE: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `codeowners` 的元数据。
pub(in crate::lang) static CODEOWNERS: Language = Language {
    id: "codeowners",
    name: "CODEOWNERS",
    file_names: &["CODEOWNERS"],
    limn: Some(limn::lang::codeowners),
    line_comments: &["#"],
    ..crate::lang::DEFAULT
};

/// `common-lisp` 的元数据。
pub(in crate::lang) static COMMON_LISP: Language = Language {
    id: "common-lisp",
    name: "Common Lisp",
    extensions: &["lisp", "lsp", "cl", "asd"],
    limn: Some(limn::lang::lisp),
    line_comments: &[";"],
    block_comments: &[("#|", "|#")],
    nested_comments: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `cpp` 的元数据。
pub(in crate::lang) static CPP: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `csharp` 的元数据。
pub(in crate::lang) static CSHARP: Language = Language {
    id: "csharp",
    name: "C#",
    extensions: &["cs", "csx"],
    limn: Some(limn::lang::cs),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `css` 的元数据。
pub(in crate::lang) static CSS: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `csv` 的元数据。
pub(in crate::lang) static CSV: Language = Language {
    id: "csv",
    name: "CSV",
    extensions: &["csv"],
    limn: Some(limn::lang::plain),
    ..crate::lang::DEFAULT
};

/// `d` 的元数据。
pub(in crate::lang) static D: Language = Language {
    id: "d",
    name: "D",
    extensions: &["d", "di"],
    interpreters: &["rdmd"],
    line_comments: &["//"],
    block_comments: &[("/*", "*/"), ("/+", "+/")],
    nested_comments: true,
    backtick_string: true,
    string_prefixes: &["r", "x", "q"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `dart` 的元数据。
pub(in crate::lang) static DART: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `device-tree` 的元数据。
pub(in crate::lang) static DEVICE_TREE: Language = Language {
    id: "device-tree",
    name: "Device Tree",
    extensions: &["dts", "dtsi"],
    limn: Some(limn::lang::dts),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    name_chars: &[',', '-', '+', '.', '#', '?'],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `diff` 的元数据。
pub(in crate::lang) static DIFF: Language = Language {
    id: "diff",
    name: "Diff",
    extensions: &["diff", "patch"],
    limn: Some(limn::lang::diff),
    ..crate::lang::DEFAULT
};

/// `dockerfile` 的元数据。
pub(in crate::lang) static DOCKERFILE: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `dotenv` 的元数据。
pub(in crate::lang) static DOTENV: Language = Language {
    id: "dotenv",
    name: "Dotenv",
    extensions: &["env"],
    name_prefixes: &[".env."],
    limn: Some(limn::lang::dotenv),
    line_comments: &["#"],
    single_quote_string: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `elixir` 的元数据。
pub(in crate::lang) static ELIXIR: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `erlang` 的元数据。
pub(in crate::lang) static ERLANG: Language = Language {
    id: "erlang",
    name: "Erlang",
    extensions: &["erl", "hrl", "escript"],
    file_names: &["rebar.config", "rebar.lock"],
    interpreters: &["escript"],
    limn: Some(limn::lang::erlang),
    line_comments: &["%"],
    single_quote_string: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `fish` 的元数据。
pub(in crate::lang) static FISH: Language = Language {
    id: "fish",
    name: "Fish",
    extensions: &["fish"],
    interpreters: &["fish"],
    limn: Some(limn::lang::fish),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{'],
    ..crate::lang::DEFAULT
};

/// `fsharp` 的元数据。
pub(in crate::lang) static FSHARP: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `gdscript` 的元数据。
pub(in crate::lang) static GDSCRIPT: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `gitattributes` 的元数据。
pub(in crate::lang) static GITATTRIBUTES: Language = Language {
    id: "gitattributes",
    name: "Git Attributes",
    file_names: &[".gitattributes"],
    limn: Some(limn::lang::gitattributes),
    line_comments: &["#"],
    ..crate::lang::DEFAULT
};

/// `glsl` 的元数据。
pub(in crate::lang) static GLSL: Language = Language {
    id: "glsl",
    name: "GLSL",
    extensions: &["glsl", "vert", "frag", "geom", "tesc", "tese", "comp"],
    limn: Some(limn::lang::glsl),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `go` 的元数据。
pub(in crate::lang) static GO: Language = Language {
    id: "go",
    name: "Go",
    extensions: &["go"],
    limn: Some(limn::lang::go),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    backtick_string: true,
    indent_after: &['{', '(', '['],
    indent_unit: "\t",
    ..crate::lang::DEFAULT
};

/// `graphql` 的元数据。
pub(in crate::lang) static GRAPHQL: Language = Language {
    id: "graphql",
    name: "GraphQL",
    extensions: &["graphql", "gql", "graphqls"],
    limn: Some(limn::lang::graphql),
    capitalized_types: true,
    line_comments: &["#"],
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `groovy` 的元数据。
pub(in crate::lang) static GROOVY: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `haskell` 的元数据。
pub(in crate::lang) static HASKELL: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `hcl` 的元数据。
pub(in crate::lang) static HCL: Language = Language {
    id: "hcl",
    name: "HCL",
    extensions: &["tf", "tfvars", "hcl", "nomad", "tftest"],
    file_names: &[".terraformrc", "terraform.rc"],
    limn: Some(limn::lang::hcl),
    line_comments: &["#", "//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};
