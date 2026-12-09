//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use crate::lang::Language;

/// `html` 的元数据。
pub(in crate::lang) static HTML: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `http` 的元数据。
pub(in crate::lang) static HTTP: Language = Language {
    id: "http",
    name: "HTTP",
    extensions: &["http", "rest"],
    limn: Some(limn::lang::http),
    line_comments: &["#", "//"],
    indent_after: &['{', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `ignore` 的元数据。
pub(in crate::lang) static IGNORE: Language = Language {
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
    ],
    limn: Some(limn::lang::gitignore),
    line_comments: &["#"],
    ..crate::lang::DEFAULT
};

/// `ini` 的元数据。
pub(in crate::lang) static INI: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `jai` 的元数据。
pub(in crate::lang) static JAI: Language = Language {
    id: "jai",
    name: "Jai",
    extensions: &["jai"],
    limn: Some(limn::lang::jai),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `java` 的元数据。
pub(in crate::lang) static JAVA: Language = Language {
    id: "java",
    name: "Java",
    extensions: &["java"],
    limn: Some(limn::lang::java),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `javascript` 的元数据。
pub(in crate::lang) static JAVASCRIPT: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `jinja` 的元数据。
pub(in crate::lang) static JINJA: Language = Language {
    id: "jinja",
    name: "Jinja",
    extensions: &["j2", "jinja", "jinja2"],
    limn: Some(limn::lang::jinja),
    block_comments: &[("{#", "#}"), ("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `json` 的元数据。
pub(in crate::lang) static JSON: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `julia` 的元数据。
pub(in crate::lang) static JULIA: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `justfile` 的元数据。
pub(in crate::lang) static JUSTFILE: Language = Language {
    id: "justfile",
    name: "Justfile",
    extensions: &["just"],
    file_names: &["justfile", "Justfile", ".justfile"],
    limn: Some(limn::lang::just),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `kotlin` 的元数据。
pub(in crate::lang) static KOTLIN: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `latex` 的元数据。
pub(in crate::lang) static LATEX: Language = Language {
    id: "latex",
    name: "LaTeX",
    extensions: &["tex", "ltx", "sty", "cls", "dtx"],
    limn: Some(limn::lang::tex),
    line_comments: &["%"],
    surround: &['$'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `less` 的元数据。
pub(in crate::lang) static LESS: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `liquid` 的元数据。
pub(in crate::lang) static LIQUID: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `log` 的元数据。
pub(in crate::lang) static LOG: Language = Language {
    id: "log",
    name: "Log",
    extensions: &["log"],
    limn: Some(limn::lang::log),
    ..crate::lang::DEFAULT
};

/// `lua` 的元数据。
pub(in crate::lang) static LUA: Language = Language {
    id: "lua",
    name: "Lua",
    extensions: &["lua", "luau", "rockspec"],
    interpreters: &["lua", "luajit"],
    limn: Some(limn::lang::lua),
    line_comments: &["--"],
    single_quote_string: true,
    long_brackets: Some("--"),
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `makefile` 的元数据。
pub(in crate::lang) static MAKEFILE: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `markdown` 的元数据。
pub(in crate::lang) static MARKDOWN: Language = Language {
    id: "markdown",
    name: "Markdown",
    extensions: &["md", "markdown", "mdown", "mkd", "mkdn"],
    limn: Some(limn::lang::md),
    block_comments: &[("<!--", "-->")],
    cjk_pairs: true,
    surround: &['*', '_', '~', '$'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `matlab` 的元数据。
pub(in crate::lang) static MATLAB: Language = Language {
    id: "matlab",
    name: "MATLAB",
    limn: Some(limn::lang::matlab),
    line_comments: &["%"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `mdx` 的元数据。
pub(in crate::lang) static MDX: Language = Language {
    id: "mdx",
    name: "MDX",
    extensions: &["mdx"],
    limn: Some(limn::lang::mdx),
    block_comments: &[("{/*", "*/}")],
    cjk_pairs: true,
    surround: &['*', '_', '~', '$'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `mermaid` 的元数据。
pub(in crate::lang) static MERMAID: Language = Language {
    id: "mermaid",
    name: "Mermaid",
    extensions: &["mmd", "mermaid"],
    limn: Some(limn::lang::mermaid),
    line_comments: &["%%"],
    ..crate::lang::DEFAULT
};

/// `nginx` 的元数据。
pub(in crate::lang) static NGINX: Language = Language {
    id: "nginx",
    name: "Nginx",
    extensions: &["nginx"],
    file_names: &["nginx.conf"],
    limn: Some(limn::lang::nginx),
    line_comments: &["#"],
    single_quote_string: true,
    indent_after: &['{'],
    ..crate::lang::DEFAULT
};

/// `nix` 的元数据。
pub(in crate::lang) static NIX: Language = Language {
    id: "nix",
    name: "Nix",
    extensions: &["nix"],
    limn: Some(limn::lang::nix),
    line_comments: &["#"],
    block_comments: &[("/*", "*/")],
    name_chars: &['\'', '-'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `nunjucks` 的元数据。
pub(in crate::lang) static NUNJUCKS: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `nushell` 的元数据。
pub(in crate::lang) static NUSHELL: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `objective-c` 的元数据。
pub(in crate::lang) static OBJECTIVE_C: Language = Language {
    id: "objective-c",
    name: "Objective-C",
    extensions: &["m"],
    limn: Some(limn::lang::objc),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `objective-cpp` 的元数据。
pub(in crate::lang) static OBJECTIVE_CPP: Language = Language {
    id: "objective-cpp",
    name: "Objective-C++",
    extensions: &["mm"],
    limn: Some(limn::lang::objcpp),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    string_prefixes: &["L", "u", "u8", "R", "LR", "uR", "u8R"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `ocaml` 的元数据。
pub(in crate::lang) static OCAML: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `perl` 的元数据。
pub(in crate::lang) static PERL: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `php` 的元数据。
pub(in crate::lang) static PHP: Language = Language {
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
    ..crate::lang::DEFAULT
};

/// `powershell` 的元数据。
pub(in crate::lang) static POWERSHELL: Language = Language {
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
    ..crate::lang::DEFAULT
};
